//! Reads any supported audio file as 48 kHz stereo.

use crate::{
    resample::{convert, Resampler},
    RATE,
};
use std::{fs::File, path::Path, sync::OnceLock};
use symphonia::core::{
    codecs::{
        audio::{AudioDecoder, AudioDecoderOptions},
        registry::CodecRegistry,
    },
    errors::Error,
    formats::{probe::Hint, FormatOptions, FormatReader, SeekMode, SeekTo, TrackType},
    io::MediaSourceStream,
    meta::MetadataOptions,
    units::Time,
};

pub type Result<T> = std::result::Result<T, Error>;

/// Shortest and longest number of bars worth drawing for one sound.
const PAD_BARS: usize = 96;

pub struct Decoder {
    format: Box<dyn FormatReader>,
    codec: Box<dyn AudioDecoder>,
    track: u32,
    /// Seconds, when the container says so.
    duration: Option<f32>,
    rate: u32,
    resampler: Option<Resampler<2>>,
    interleaved: Vec<f32>,
    stereo: Vec<f32>,
}

fn codecs() -> &'static CodecRegistry {
    static CODECS: OnceLock<CodecRegistry> = OnceLock::new();
    CODECS.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
        registry
    })
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self> {
        let stream = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(extension);
        }
        let format = symphonia::default::get_probe().probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(Error::Unsupported("no audio track"))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or(Error::Unsupported("no audio parameters"))?;
        let rate = params.sample_rate.unwrap_or(RATE);
        let duration = track
            .num_frames
            .map(|frames| frames as f32 / rate as f32)
            .filter(|seconds| *seconds > 0.0);
        let codec = codecs().make_audio_decoder(params, &AudioDecoderOptions::default())?;
        Ok(Self {
            track: track.id,
            codec,
            duration,
            rate: 0,
            resampler: None,
            interleaved: Vec::new(),
            stereo: Vec::new(),
            format,
        })
    }

    pub fn duration(&self) -> Option<f32> {
        self.duration
    }

    /// Appends the next chunk of interleaved stereo to `out`. False at the end of the file.
    pub fn next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(false)
                }
                Err(error) => return Err(error),
            };
            if packet.track_id != self.track {
                continue;
            }
            let decoded = match self.codec.decode(&packet) {
                Ok(decoded) => decoded,
                // One damaged packet should not end the sound.
                Err(Error::DecodeError(_)) => continue,
                Err(error) => return Err(error),
            };
            if decoded.frames() == 0 {
                continue;
            }
            let (rate, channels) = (
                decoded.spec().rate(),
                decoded.spec().channels().count().max(1),
            );
            decoded.copy_to_vec_interleaved(&mut self.interleaved);
            self.set_rate(rate);
            to_stereo(&self.interleaved, channels, &mut self.stereo);
            match &mut self.resampler {
                Some(resampler) => convert(resampler, &self.stereo, out),
                None => out.extend_from_slice(&self.stereo),
            }
            return Ok(true);
        }
    }

    pub fn seek(&mut self, seconds: f32) -> Result<()> {
        let time = Time::try_from_secs_f64(seconds.max(0.0) as f64).unwrap_or_default();
        self.format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: Some(self.track),
            },
        )?;
        self.codec.reset();
        Ok(())
    }

    fn set_rate(&mut self, rate: u32) {
        if rate != self.rate {
            self.rate = rate;
            self.resampler = (rate != RATE).then(|| Resampler::new(rate as f64, RATE as f64));
        }
    }
}

fn to_stereo(input: &[f32], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    match channels {
        1 => out.extend(input.iter().flat_map(|sample| [*sample, *sample])),
        2 => out.extend_from_slice(input),
        // Front left and right plus the centre, where films keep the dialogue.
        _ => out.extend(input.chunks_exact(channels).flat_map(|frame| {
            let centre = frame[2] * 0.7;
            [frame[0] + centre, frame[1] + centre]
        })),
    }
}

/// Decodes a whole file, up to `limit` seconds.
pub fn decode_all(path: &Path, limit: f32) -> Result<Vec<f32>> {
    let mut decoder = Decoder::open(path)?;
    let most = (limit * RATE as f32) as usize * 2;
    let mut samples = Vec::new();
    while samples.len() < most && decoder.next(&mut samples)? {}
    samples.truncate(most);
    if samples.is_empty() {
        return Err(Error::DecodeError("the file holds no audio"));
    }
    Ok(samples)
}

/// What the library stores about a sound once, so playback never has to measure anything.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub duration: f32,
    /// Integrated loudness in LUFS. Very short sounds fall back to their loudest moment.
    pub loudness: f32,
    /// Highest sample, linear.
    pub peak: f32,
    /// Bar heights for the pad, 0 to 255.
    pub bars: Vec<u8>,
}

pub fn analyse(samples: &[f32]) -> Analysis {
    let mut meter =
        ebur128::EbuR128::new(2, RATE, ebur128::Mode::I | ebur128::Mode::M).expect("valid format");
    let mut momentary = f64::NEG_INFINITY;
    for chunk in samples.chunks(RATE as usize / 5) {
        let _ = meter.add_frames_f32(chunk);
        momentary = momentary.max(meter.loudness_momentary().unwrap_or(f64::NEG_INFINITY));
    }
    let loudness = meter
        .loudness_global()
        .ok()
        .filter(|loudness| loudness.is_finite())
        .unwrap_or(momentary);
    let peak = samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
    Analysis {
        duration: samples.len() as f32 / 2.0 / RATE as f32,
        loudness: if loudness.is_finite() {
            loudness as f32
        } else {
            -70.0
        },
        peak,
        bars: bars(samples, PAD_BARS)
            .into_iter()
            .map(|bar| (bar / peak.max(1e-6) * 255.0) as u8)
            .collect(),
    }
}

/// Loudest sample in each of `count` equal stretches, or fewer for a very short sound.
pub fn bars(samples: &[f32], count: usize) -> Vec<f32> {
    let frames = samples.len() / 2;
    let count = count.min(frames.max(1));
    (0..count)
        .map(|bar| {
            let start = bar * frames / count * 2;
            let end = ((bar + 1) * frames / count * 2).max(start + 2);
            samples[start..end.min(samples.len())]
                .iter()
                .fold(0.0, |peak: f32, s| peak.max(s.abs()))
        })
        .collect()
}

/// 16-bit stereo WAV at 48 kHz.
pub fn write_wav(path: &Path, samples: &[f32]) -> std::io::Result<()> {
    use std::io::Write;
    let bytes = samples.len() as u32 * 2;
    let mut file = std::io::BufWriter::new(File::create(path)?);
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + bytes).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;
    file.write_all(&RATE.to_le_bytes())?;
    file.write_all(&(RATE * 4).to_le_bytes())?;
    file.write_all(&4u16.to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&bytes.to_le_bytes())?;
    for sample in samples {
        file.write_all(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
    }
    file.flush()
}
