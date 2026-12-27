//! Turns a project into an audio file.

use crate::{Frame, Live, Mixer, Pcm, Region};
use mp3lame_encoder::{
    max_required_buffer_size, Bitrate, Builder, Encoder, FlushNoGap, InterleavedPcm, Quality,
};
use std::{
    fs::File,
    io::{self, BufWriter, Seek, SeekFrom, Write},
    path::Path,
    sync::Arc,
};
use yapdeck_engine::{Decoder, RATE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// 16 bit. Every program reads it.
    Wav,
    /// 192 kbit/s, about an eighth of the size.
    Mp3,
}

impl Format {
    pub fn of(path: &Path) -> Self {
        let is_mp3 = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
        if is_mp3 {
            Format::Mp3
        } else {
            Format::Wav
        }
    }
}

/// Runs through the project and hands over block after block.
pub fn render(
    live: Arc<Live>,
    region: Option<Region>,
    mut each: impl FnMut(&[Frame]) -> io::Result<()>,
) -> io::Result<()> {
    let from = region.map_or(0.0, |region| region.from);
    let mut mixer = Mixer::new(live, from, region);
    while let Some(block) = mixer.advance() {
        each(block)?;
    }
    Ok(())
}

/// Writes the project, or a stretch of it, to `path`.
pub fn export(
    live: Arc<Live>,
    region: Option<Region>,
    path: &Path,
    format: Format,
) -> io::Result<()> {
    let mut file = AudioFile::create(path, format)?;
    render(live, region, |block| file.push(block))?;
    file.finish()
}

/// An audio file that is written bit by bit.
pub struct AudioFile {
    file: BufWriter<File>,
    /// Without one it is a WAV file.
    encoder: Option<Encoder>,
    bytes: u32,
    buffer: Vec<u8>,
}

impl AudioFile {
    pub fn create(path: &Path, format: Format) -> io::Result<Self> {
        let mut file = BufWriter::new(File::create(path)?);
        let encoder = match format {
            Format::Mp3 => Some(encoder()?),
            Format::Wav => {
                file.write_all(&header(0))?;
                None
            }
        };
        Ok(Self {
            file,
            encoder,
            bytes: 0,
            buffer: Vec::new(),
        })
    }

    pub fn push(&mut self, audio: &[Frame]) -> io::Result<()> {
        self.buffer.clear();
        match &mut self.encoder {
            Some(encoder) => {
                self.buffer.reserve(max_required_buffer_size(audio.len()));
                encoder
                    .encode_to_vec(InterleavedPcm(audio.as_flattened()), &mut self.buffer)
                    .map_err(io::Error::other)?;
            }
            None => {
                for sample in audio.as_flattened() {
                    let whole = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                    self.buffer.extend(whole.to_le_bytes());
                }
                self.bytes += self.buffer.len() as u32;
            }
        }
        self.file.write_all(&self.buffer)
    }

    pub fn finish(mut self) -> io::Result<()> {
        if let Some(encoder) = &mut self.encoder {
            self.buffer.clear();
            self.buffer.reserve(7200);
            encoder
                .flush_to_vec::<FlushNoGap>(&mut self.buffer)
                .map_err(io::Error::other)?;
            self.file.write_all(&self.buffer)?;
        } else {
            self.file.seek(SeekFrom::Start(0))?;
            self.file.write_all(&header(self.bytes))?;
        }
        self.file.flush()
    }
}

fn encoder() -> io::Result<Encoder> {
    let build = || {
        Builder::new()
            .ok_or(mp3lame_encoder::BuildError::NoMem)?
            .with_num_channels(2)?
            .with_sample_rate(RATE)?
            .with_brate(Bitrate::Kbps192)?
            .with_quality(Quality::NearBest)?
            .build()
    };
    build().map_err(io::Error::other)
}

fn header(bytes: u32) -> [u8; 44] {
    let mut header = [0; 44];
    let mut at = 0;
    let mut put = |part: &[u8]| {
        header[at..at + part.len()].copy_from_slice(part);
        at += part.len();
    };
    put(b"RIFF");
    put(&(36 + bytes).to_le_bytes());
    put(b"WAVEfmt ");
    put(&16u32.to_le_bytes());
    put(&1u16.to_le_bytes());
    put(&2u16.to_le_bytes());
    put(&RATE.to_le_bytes());
    put(&(RATE * 4).to_le_bytes());
    put(&4u16.to_le_bytes());
    put(&16u16.to_le_bytes());
    put(b"data");
    put(&bytes.to_le_bytes());
    header
}

/// Writes a recording from the store as a file that lasts.
pub fn save(pcm: &Pcm, path: &Path) -> io::Result<()> {
    let mut file = AudioFile::create(path, Format::of(path))?;
    let mut audio = vec![[0.0; 2]; 4096];
    let mut at = 0;
    while at < pcm.frames() {
        let count = (pcm.frames() - at).min(audio.len() as i64) as usize;
        pcm.read(at, &mut audio[..count]);
        file.push(&audio[..count])?;
        at += count as i64;
    }
    file.finish()
}

/// Writes any audio file again in another format.
pub fn convert(from: &Path, to: &Path) -> io::Result<()> {
    let unreadable = |error| io::Error::new(io::ErrorKind::InvalidData, format!("{error}"));
    let mut decoder = Decoder::open(from).map_err(unreadable)?;
    let mut file = AudioFile::create(to, Format::of(to))?;
    let mut samples = Vec::new();
    while decoder.next(&mut samples).map_err(unreadable)? {
        file.push(samples.as_chunks::<2>().0)?;
        samples.clear();
    }
    file.finish()
}
