//! What a song consists of: voice, drums, bass and the rest, as one small file next to it.
//!
//! The first three are kept with 16 bits. The rest is the song without them, worked out while it is
//! read, so all four together are the song down to the last bit of it.

use crate::{
    media::{read_at, Pcm},
    Frame,
};
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
    sync::Arc,
};

/// Voice, drums, bass and the rest.
pub const PARTS: usize = 4;
const KEPT: usize = PARTS - 1;
const BYTES: usize = KEPT * 4;
/// Parts can be louder than the song they are from.
const FULL: f32 = 2.0;

pub struct PartsWriter {
    file: BufWriter<File>,
}

impl PartsWriter {
    pub(crate) fn new(path: &Path) -> io::Result<Self> {
        let file = BufWriter::with_capacity(1 << 18, File::create(path)?);
        Ok(Self { file })
    }

    /// Pieces of the same length. The last one, the rest, is not needed.
    pub fn push(&mut self, parts: [&[Frame]; PARTS]) -> io::Result<()> {
        for at in 0..parts[0].len() {
            let mut bytes = [0; BYTES];
            for (part, bytes) in parts.iter().zip(bytes.as_chunks_mut::<4>().0) {
                let [left, right] = part[at]
                    .map(|sample| ((sample / FULL).clamp(-1.0, 1.0) * 32767.0).round() as i16);
                let ([a, b], [c, d]) = (left.to_le_bytes(), right.to_le_bytes());
                *bytes = [a, b, c, d];
            }
            self.file.write_all(&bytes)?;
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// One of the parts of a song.
pub(crate) struct Part {
    pub song: Arc<Pcm>,
    pub part: usize,
}

/// `None` if the file does not belong to the song.
pub(crate) fn open(path: &Path, song: &Arc<Pcm>) -> Option<[Arc<Pcm>; PARTS]> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() != song.frames() as u64 * BYTES as u64 {
        return None;
    }
    let mut files = Vec::with_capacity(PARTS);
    for part in 0..PARTS {
        let song = song.clone();
        let frames = song.frames();
        files.push(Arc::new(Pcm::part(
            file.try_clone().ok()?,
            frames,
            Part { song, part },
        )));
    }
    files.try_into().ok()
}

impl Part {
    /// Everything that is asked for is there.
    pub(crate) fn read(&self, file: &File, from: i64, out: &mut [Frame]) {
        let is_rest = self.part == KEPT;
        if is_rest {
            self.song.read(from, out);
        }
        let mut bytes = [0u8; 512 * BYTES];
        let mut at = from as u64 * BYTES as u64;
        for piece in out.chunks_mut(512) {
            let bytes = &mut bytes[..piece.len() * BYTES];
            if read_at(file, bytes, at).is_err() {
                return;
            }
            at += bytes.len() as u64;
            for (frame, bytes) in piece.iter_mut().zip(bytes.as_chunks::<BYTES>().0) {
                let parts = bytes.as_chunks::<4>().0;
                let value = |part: usize| {
                    let [a, b, c, d] = parts[part];
                    [[a, b], [c, d]]
                        .map(|sample| i16::from_le_bytes(sample) as f32 * (FULL / 32767.0))
                };
                if !is_rest {
                    *frame = value(self.part);
                    continue;
                }
                for part in 0..KEPT {
                    let [left, right] = value(part);
                    frame[0] -= left;
                    frame[1] -= right;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{media::tests::Folder, Frame, Store};
    use std::fs;

    #[test]
    fn parts_add_up_to_the_song() {
        let folder = Folder::new("parts");
        let store = Store::new(folder.0.clone()).unwrap();
        let wave = |step: f32, loud: f32| -> Vec<Frame> {
            (0..3000)
                .map(|i| {
                    [
                        (i as f32 * step).sin() * loud,
                        (i as f32 * step).cos() * loud,
                    ]
                })
                .collect()
        };
        let parts = [
            wave(0.1, 1.3),
            wave(0.23, 0.4),
            wave(0.01, 0.6),
            wave(0.05, 0.2),
        ];
        let song: Vec<Frame> = (0..3000)
            .map(|i| {
                parts.iter().fold([0.0; 2], |sum, part| {
                    [sum[0] + part[i][0], sum[1] + part[i][1]]
                })
            })
            .collect();
        let pcm = store.write("song", |writer| writer.push(&song)).unwrap();
        assert!(store.parts("song").is_none());
        let kept = store
            .write_parts("song", |writer| {
                writer
                    .push([0, 1, 2, 3].map(|part| &parts[part][..]))
                    .map(|()| true)
            })
            .unwrap()
            .unwrap();
        let mut sum = vec![[0.0f32; 2]; 1500];
        for (part, wave) in kept.iter().zip(&parts) {
            assert_eq!(part.frames(), 3000);
            let mut audio = vec![[0.0; 2]; 1500];
            part.read(700, &mut audio);
            for (n, frame) in audio.iter().enumerate() {
                for side in 0..2 {
                    assert!((frame[side] - wave[700 + n][side]).abs() < 2e-4);
                    sum[n][side] += frame[side];
                }
            }
        }
        let mut whole = vec![[0.0; 2]; 1500];
        pcm.read(700, &mut whole);
        for (a, b) in sum.iter().zip(&whole) {
            assert!((a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
        }
        // Past both ends is silence.
        let mut audio = vec![[1.0; 2]; 20];
        kept[3].read(-10, &mut audio);
        assert!(audio[..10].iter().all(|frame| *frame == [0.0; 2]) && audio[12] != [0.0; 2]);
        // One that was cancelled leaves nothing behind.
        assert!(store.write_parts("other", |_| Ok(false)).unwrap().is_none());
        assert!(!fs::exists(folder.0.join("other.split")).unwrap());
    }
}
