//! Decoded audio on disk, and the overview that waveforms are drawn from.

use crate::{frames, Frame, RATE};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};
use yapdeck_dsp::{render_clip, ClipEdit};
use yapdeck_engine::Decoder;

/// Frames behind one step of the overview.
pub const PEAK_FRAMES: usize = 256;
const FRAME_BYTES: usize = 8;

/// 32-bit stereo at 48 kHz without a header. Read from any place, by any thread.
pub struct Pcm {
    file: File,
    frames: i64,
}

impl Pcm {
    fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let frames = file.metadata()?.len() as i64 / FRAME_BYTES as i64;
        Ok(Self { file, frames })
    }

    pub fn frames(&self) -> i64 {
        self.frames
    }

    pub fn duration(&self) -> f64 {
        self.frames as f64 / RATE
    }

    /// Fills `out` with what starts at frame `from`. Before the start and after the end is silence.
    pub fn read(&self, from: i64, out: &mut [Frame]) {
        out.fill([0.0; 2]);
        let first = from.max(0);
        let last = (from + out.len() as i64).min(self.frames);
        if last <= first {
            return;
        }
        let out = &mut out[(first - from) as usize..(last - from) as usize];
        let mut bytes = [0u8; 512 * FRAME_BYTES];
        let mut at = first as u64 * FRAME_BYTES as u64;
        for part in out.chunks_mut(512) {
            let bytes = &mut bytes[..part.len() * FRAME_BYTES];
            if read_at(&self.file, bytes, at).is_err() {
                return;
            }
            at += bytes.len() as u64;
            for (frame, bytes) in part.iter_mut().zip(bytes.as_chunks::<FRAME_BYTES>().0) {
                let [a, b, c, d, e, f, g, h] = *bytes;
                *frame = [
                    f32::from_le_bytes([a, b, c, d]),
                    f32::from_le_bytes([e, f, g, h]),
                ];
            }
        }
    }

    /// Lowest and highest sample in each of `count` equal parts, as pairs of 16-bit numbers. For
    /// looking closer than the overview allows.
    pub fn detail(&self, from: f64, to: f64, count: usize) -> Vec<i16> {
        /// More than fits between two steps of the overview on any screen.
        const MOST: usize = 4 * 1024 * 1024;
        let first = frames(from);
        let length = (frames(to) - first).clamp(1, MOST as i64) as usize;
        let mut audio = vec![[0.0; 2]; length];
        self.read(first, &mut audio);
        let whole = |value: f32| (value.clamp(-1.0, 1.0) * 32767.0) as i16;
        (0..count)
            .flat_map(|part| {
                let start = part * length / count;
                let end = ((part + 1) * length / count).max(start + 1).min(length);
                let part = audio[start.min(length - 1)..end].iter().flatten();
                let (low, high) = part.fold((f32::MAX, f32::MIN), |(low, high), &sample| {
                    (low.min(sample), high.max(sample))
                });
                [whole(low), whole(high)]
            })
            .collect()
    }
}

#[cfg(unix)]
fn read_at(file: &File, bytes: &mut [u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, bytes, at)
}

#[cfg(windows)]
fn read_at(file: &File, mut bytes: &mut [u8], mut at: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !bytes.is_empty() {
        let count = file.seek_read(bytes, at)?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        bytes = &mut bytes[count..];
        at += count as u64;
    }
    Ok(())
}

/// Sums audio up in steps of [`PEAK_FRAMES`]: lowest, highest and average level, a byte each.
#[derive(Default)]
struct Overview {
    bytes: Vec<u8>,
    low: f32,
    high: f32,
    energy: f32,
    count: usize,
}

impl Overview {
    fn push(&mut self, [left, right]: Frame) {
        self.low = self.low.min(left).min(right);
        self.high = self.high.max(left).max(right);
        self.energy += (left * left + right * right) / 2.0;
        self.count += 1;
        if self.count == PEAK_FRAMES {
            self.close();
        }
    }

    fn close(&mut self) {
        if self.count == 0 {
            return;
        }
        let signed = |value: f32| (value.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8;
        let average = (self.energy / self.count as f32).sqrt().min(1.0);
        let level = (average * 255.0).round() as u8;
        self.bytes
            .extend([signed(self.low), signed(self.high), level]);
        (self.low, self.high, self.energy, self.count) = (0.0, 0.0, 0.0, 0);
    }
}

/// Writes a recording. It gets its name only once it is complete.
pub struct Writer {
    file: BufWriter<File>,
    overview: Overview,
    unfinished: PathBuf,
    path: PathBuf,
}

impl Writer {
    fn new(path: PathBuf) -> io::Result<Self> {
        let unfinished = path.with_extension("part");
        Ok(Self {
            file: BufWriter::with_capacity(1 << 16, File::create(&unfinished)?),
            overview: Overview::default(),
            unfinished,
            path,
        })
    }

    pub fn push(&mut self, audio: &[Frame]) -> io::Result<()> {
        for frame in audio {
            let frame = frame.map(|sample| if sample.is_finite() { sample } else { 0.0 });
            self.overview.push(frame);
            self.file.write_all(&frame[0].to_le_bytes())?;
            self.file.write_all(&frame[1].to_le_bytes())?;
        }
        Ok(())
    }

    fn finish(mut self) -> io::Result<()> {
        self.overview.close();
        self.file.flush()?;
        drop(self.file);
        fs::write(self.path.with_extension("peaks"), &self.overview.bytes)?;
        fs::rename(self.unfinished, self.path)
    }
}

/// The decoded audio of a project, in a folder that can be thrown away at any time.
pub struct Store {
    folder: PathBuf,
    open: Mutex<HashMap<String, Arc<Pcm>>>,
}

impl Store {
    pub fn new(folder: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&folder)?;
        Ok(Self {
            folder,
            open: Mutex::default(),
        })
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.pcm"))
    }

    /// `None` until it has been decoded.
    pub fn get(&self, name: &str) -> Option<Arc<Pcm>> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(pcm) = open.get(name) {
            return Some(pcm.clone());
        }
        let pcm = Arc::new(Pcm::open(&self.path(name)).ok()?);
        open.insert(name.to_owned(), pcm.clone());
        Some(pcm)
    }

    /// Three bytes for every [`PEAK_FRAMES`]: lowest, highest (both signed) and average level.
    pub fn overview(&self, name: &str) -> io::Result<Vec<u8>> {
        fs::read(self.path(name).with_extension("peaks"))
    }

    /// Stores what `fill` writes. If it fails, nothing is left behind.
    pub fn write(
        &self,
        name: &str,
        fill: impl FnOnce(&mut Writer) -> io::Result<()>,
    ) -> io::Result<Arc<Pcm>> {
        let mut writer = Writer::new(self.path(name))?;
        let unfinished = writer.unfinished.clone();
        let result = fill(&mut writer).and_then(|()| writer.finish());
        if let Err(error) = result {
            let _ = fs::remove_file(unfinished);
            return Err(error);
        }
        self.get(name).ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    /// Decodes an audio file, or only its first `longest` seconds.
    pub fn decode(&self, name: &str, file: &Path, longest: f64) -> io::Result<Arc<Pcm>> {
        let unreadable = |error| io::Error::new(io::ErrorKind::InvalidData, format!("{error}"));
        let mut decoder = Decoder::open(file).map_err(unreadable)?;
        self.write(name, |writer| {
            let mut samples = Vec::new();
            let mut left = frames(longest) as usize;
            let mut any = false;
            while left > 0 && decoder.next(&mut samples).map_err(unreadable)? {
                let audio = samples.as_chunks::<2>().0;
                let audio = &audio[..audio.len().min(left)];
                writer.push(audio)?;
                left -= audio.len();
                any |= !audio.is_empty();
                samples.clear();
            }
            if any {
                Ok(())
            } else {
                Err(io::Error::new(io::ErrorKind::InvalidData, "no audio"))
            }
        })
    }

    /// Deletes the oldest recordings until the rest takes up at most `most` bytes. Those that `keep`
    /// wants stay in any case.
    pub fn prune(&self, most: u64, keep: impl Fn(&str) -> bool) {
        let mut files = Vec::new();
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let path = file.path();
            let is_pcm = path.extension().is_some_and(|extension| extension == "pcm");
            if let (true, Ok(about)) = (is_pcm, file.metadata()) {
                files.push((about.modified().ok(), about.len(), path));
            }
        }
        files.sort();
        let mut size: u64 = files.iter().map(|(_, size, _)| size).sum();
        for (_, length, path) in files {
            if size <= most {
                return;
            }
            let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default();
            if keep(name) {
                continue;
            }
            self.open.lock().unwrap_or_else(PoisonError::into_inner).remove(name);
            if fs::remove_file(&path).is_ok() {
                let _ = fs::remove_file(path.with_extension("peaks"));
                size -= length;
            }
        }
    }

    /// Name of `media` at another speed or pitch.
    pub fn variant(media: &str, speed: f64, pitch: f64) -> String {
        if speed == 1.0 && pitch == 0.0 {
            media.to_owned()
        } else {
            format!("{media}-s{:.0}-p{:.0}", speed * 1e4, pitch * 1e2)
        }
    }

    /// Makes `media` at another speed or pitch, if it is not there yet. Takes about a second for
    /// each minute of audio.
    pub fn make_variant(&self, media: &str, speed: f64, pitch: f64) -> io::Result<()> {
        /// Seconds worked on at once, which keeps memory in check.
        const PIECE: f64 = 45.0;
        /// Extra audio on either side of a piece, so that its edges are settled.
        const MARGIN: f64 = 0.5;
        const JOINT: usize = 1920;

        let name = Self::variant(media, speed, pitch);
        if name == media || self.get(&name).is_some() {
            return Ok(());
        }
        let source = self
            .get(media)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let edit = ClipEdit {
            speed: speed as f32,
            pitch: pitch as f32,
            ..ClipEdit::default()
        };
        let written = self.write(&name, |writer| {
            let pieces = (source.duration() / PIECE).ceil().max(1.0) as usize;
            // The end of one piece, still to be blended with the start of the next.
            let mut last: Vec<Frame> = Vec::new();
            for piece in 0..pieces {
                let is_last = piece + 1 == pieces;
                let start = piece as f64 * PIECE;
                let end = if is_last {
                    source.duration()
                } else {
                    start + PIECE
                };
                let lead = if piece == 0 { 0.0 } else { MARGIN };
                let trail = if is_last { 0.0 } else { MARGIN };
                let mut audio = vec![[0.0; 2]; frames(end + trail - start + lead) as usize];
                source.read(frames(start - lead), &mut audio);
                let audio = render_clip(audio.as_flattened(), 2, RATE as f32, &edit);
                let audio = audio.as_chunks::<2>().0;

                let from = (frames(lead / speed) as usize).min(audio.len());
                let length = (frames(end / speed) - frames(start / speed)) as usize;
                let body = &audio[from..];
                let blend = last.len().min(body.len());
                let joint: Vec<Frame> = (0..blend)
                    .map(|i| {
                        let t = i as f32 / blend as f32;
                        let mix = |c: usize| last[i][c] * (1.0 - t) + body[i][c] * t;
                        [mix(0), mix(1)]
                    })
                    .collect();
                writer.push(&joint)?;
                let length = if is_last {
                    body.len()
                } else {
                    length.min(body.len())
                };
                writer.push(&body[blend.min(length)..length])?;
                let extra = (length + JOINT).min(body.len());
                last = body[length..extra].to_vec();
            }
            Ok(())
        });
        written.map(drop)
    }
}

/// Copies `file` to `to` without using up space twice where the disk allows that. The contents of
/// files in the library never change, so sharing them is safe.
pub fn link_or_copy(file: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(file, to).or_else(|_| fs::copy(file, to).map(drop))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub struct Folder(pub PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let name = format!("yapdeck-studio-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reads_any_stretch() {
        let folder = Folder::new("read");
        let store = Store::new(folder.0.clone()).unwrap();
        let ramp: Vec<Frame> = (0..2000).map(|i| [i as f32 / 2000.0, -0.5]).collect();
        let pcm = store.write("a", |writer| writer.push(&ramp)).unwrap();
        assert_eq!(pcm.frames(), 2000);
        let mut out = [[9.0; 2]; 4];
        pcm.read(-2, &mut out);
        assert_eq!(out, [[0.0; 2], [0.0; 2], ramp[0], ramp[1]]);
        pcm.read(1998, &mut out);
        assert_eq!(out, [ramp[1998], ramp[1999], [0.0; 2], [0.0; 2]]);
        let mut long = vec![[0.0; 2]; 1500];
        pcm.read(100, &mut long);
        assert_eq!(long, ramp[100..1600]);

        let overview = store.overview("a").unwrap();
        assert_eq!(overview.len(), 2000usize.div_ceil(PEAK_FRAMES) * 3);
        assert_eq!(overview[0] as i8, -64);
        let detail = pcm.detail(0.0, 2000.0 / RATE, 2);
        assert_eq!(detail.len(), 4);
        assert!((detail[1] as f32 / 32767.0 - 0.4995).abs() < 1e-3);
    }

    #[test]
    fn failures_leave_nothing_behind() {
        let folder = Folder::new("fail");
        let store = Store::new(folder.0.clone()).unwrap();
        assert!(store
            .write("a", |_| Err(io::ErrorKind::Other.into()))
            .is_err());
        assert!(store.get("a").is_none());
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
    }

    #[test]
    fn long_recordings_are_stretched_without_gaps() {
        let folder = Folder::new("stretch");
        let store = Store::new(folder.0.clone()).unwrap();
        let tone = |i: usize| (i as f32 * 220.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.5;
        store
            .write("a", |writer| {
                for second in 0..50 {
                    let audio: Vec<Frame> = (0..48_000)
                        .map(|i| [tone(second * 48_000 + i); 2])
                        .collect();
                    writer.push(&audio)?;
                }
                Ok(())
            })
            .unwrap();
        store.make_variant("a", 2.0, 0.0).unwrap();
        let pcm = store.get(&Store::variant("a", 2.0, 0.0)).unwrap();
        assert!((pcm.duration() - 25.0).abs() < 0.05, "{}", pcm.duration());
        // Around the joint at 22.5 s the level holds.
        let mut audio = vec![[0.0; 2]; 480];
        for step in 0..40 {
            pcm.read(frames(22.3) + step * 480, &mut audio);
            let rms = (audio.iter().map(|f| f[0] * f[0]).sum::<f32>() / 480.0).sqrt();
            assert!((0.2..0.45).contains(&rms), "{rms} at {step}");
        }
    }
}
