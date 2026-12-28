//! Takes a whole song through the network, 11 seconds at a time, and joins the results.

use crate::{
    network::Model,
    resample::Resampler,
    spectra::{Spectra, INPUT, OUTPUT, SIZE, VOICES},
    Error, Frame, PARTS,
};
use std::io;

/// From one piece to the next. They overlap by a quarter and are cross-faded there.
const STRIDE: usize = SIZE / 4 * 3;
/// Average level that the network gets. It does best from 0.3 to 0.6 and fails on quiet sounds.
const LEVEL: f32 = 0.4;
/// Below this there is nothing to separate: -120 dB.
const SILENCE: f32 = 1e-6;
/// Energy of all the voices together, compared to the song. Outside of this the graphics card
/// failed, even on songs that the network does not understand at all.
const PLAUSIBLE: std::ops::Range<f32> = 1e-3..16.0;

pub fn split(
    model: &mut impl Model,
    frames: i64,
    read: impl Fn(i64, &mut [Frame]),
    mut write: impl FnMut([&[Frame]; PARTS]) -> io::Result<()>,
    mut progress: impl FnMut(f32) -> bool,
) -> Result<bool, Error> {
    let to_network = Resampler::to_network();
    let from_network = Resampler::from_network();
    let mut spectra = Spectra::new();
    let mut input = vec![0.0; INPUT];
    let mut output = vec![0.0; OUTPUT];
    let mut song = Vec::new();
    let mut piece = vec![[0.0; 2]; SIZE];
    let mut voice = vec![[0.0; 2]; SIZE];
    // The voices at 44.1 kHz from `joined_from` on. Their end still waits for the next piece.
    let mut joined: [Vec<Frame>; VOICES] = Default::default();
    let mut joined_from = 0;
    let mut parts: [Vec<Frame>; PARTS] = Default::default();
    let mut written = 0;

    let length = to_network.frames(frames.max(0)) as usize;
    let pieces = 1 + length.saturating_sub(SIZE).div_ceil(STRIDE);
    for index in 0..pieces {
        if !progress(index as f32 / pieces as f32) {
            return Ok(false);
        }
        let (first, last) = (index == 0, index + 1 == pieces);
        let at = (index * STRIDE) as i64;
        let from = to_network.first(at).min(written);
        let end = to_network.end(at + SIZE as i64 - 1);
        song.clear();
        song.resize((end - from) as usize, [0.0; 2]);
        let (start, stop) = (from.max(0), end.min(frames));
        if start < stop {
            read(
                start,
                &mut song[(start - from) as usize..(stop - from) as usize],
            );
        }

        to_network.run(&song, from, at, &mut piece);
        let gain = LEVEL / level(&piece).max(SILENCE);
        let heard = gain < LEVEL / SILENCE;
        if heard {
            piece.iter_mut().flatten().for_each(|x| *x *= gain);
            spectra.analyse(&piece, &mut input);
            listen(model, &mut input, &mut output)?;
        }
        for (i, joined) in joined.iter_mut().enumerate() {
            let offset = (at - joined_from) as usize;
            joined.resize(offset + SIZE, [0.0; 2]);
            if heard {
                spectra.compose(&output, i, &mut voice);
                for (n, (sum, frame)) in joined[offset..].iter_mut().zip(&voice).enumerate() {
                    let fade = fade(n, first, last) / gain;
                    sum[0] += frame[0] * fade;
                    sum[1] += frame[1] * fade;
                }
            }
        }

        let until = if last {
            frames
        } else {
            from_network.ready(at + STRIDE as i64)
        };
        let count = (until - written).max(0) as usize;
        for (part, joined) in parts.iter_mut().zip(&joined) {
            part.resize(count, [0.0; 2]);
            from_network.run(joined, joined_from, written, part);
        }
        let [voice, drums, bass, rest] = &mut parts;
        rest.clear();
        rest.extend((0..count).map(|n| {
            let song = song[(written - from) as usize + n];
            [0, 1].map(|side| song[side] - (voice[n][side] + drums[n][side] + bass[n][side]))
        }));
        write([voice, drums, bass, rest]).map_err(Error::Write)?;

        written = until;
        let done = from_network.first(written).max(joined_from) - joined_from;
        for joined in &mut joined {
            joined.drain(..(done as usize).min(joined.len()));
        }
        joined_from += done;
    }
    progress(1.0);
    Ok(true)
}

/// Runs the network, and once more on the processor if the graphics card fails.
fn listen(model: &mut impl Model, input: &mut [f32], output: &mut [f32]) -> Result<(), Error> {
    let result = model.run(input, output);
    if result.is_ok() && plausible(input, output) {
        return Ok(());
    }
    if model.leave_gpu()? {
        model.run(input, output)?;
    } else {
        result?;
    }
    if output.iter().all(|x| x.is_finite()) {
        Ok(())
    } else {
        Err(Error::Network("the network gave no numbers".into()))
    }
}

fn plausible(input: &[f32], output: &[f32]) -> bool {
    let energy = |values: &[f32]| values.iter().map(|x| x * x).sum::<f32>();
    let (drums, others) = output.split_at(INPUT);
    let (bass, others) = others.split_at(INPUT);
    let (other, voice) = others.split_at(INPUT);
    let voices = drums.iter().zip(bass).zip(other).zip(voice);
    let together: f32 = voices.map(|(((a, b), c), d)| (a + b + c + d).powi(2)).sum();
    PLAUSIBLE.contains(&(together / energy(input)))
}

fn level(song: &[Frame]) -> f32 {
    let energy: f64 = song.iter().flatten().map(|x| (*x as f64).powi(2)).sum();
    (energy / (2 * song.len()) as f64).sqrt() as f32
}

/// How much a piece counts at one of its frames. With what its neighbours count there it gives 1.
fn fade(at: usize, first: bool, last: bool) -> f32 {
    let weight = |at: usize| (at + 1).min(SIZE - at) as f32;
    let neighbour = if at < SIZE - STRIDE && !first {
        weight(at + STRIDE)
    } else if at >= STRIDE && !last {
        weight(at - STRIDE)
    } else {
        0.0
    };
    weight(at) / (weight(at) + neighbour)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Says that a fixed share of what it hears is drums, bass, other and voice.
    #[derive(Default)]
    struct Shares {
        gpu: bool,
        runs: usize,
        /// The graphics card gives this many times too much from the second run on.
        broken: Option<f32>,
    }

    const SHARES: [f32; 4] = [0.4, 0.3, 0.2, 0.1];

    impl Model for Shares {
        fn run(&mut self, input: &mut [f32], output: &mut [f32]) -> Result<(), Error> {
            self.runs += 1;
            let wrong = self.broken.filter(|_| self.gpu && self.runs > 1);
            for (voice, share) in output.as_chunks_mut::<INPUT>().0.iter_mut().zip(SHARES) {
                let share = share * wrong.unwrap_or(1.0);
                for (out, value) in voice.iter_mut().zip(&*input) {
                    *out = value * share;
                }
            }
            Ok(())
        }

        fn leave_gpu(&mut self) -> Result<bool, Error> {
            Ok(std::mem::take(&mut self.gpu))
        }
    }

    fn song(frames: usize) -> Vec<Frame> {
        let wave = |n: usize, hz: f32| {
            (n as f64 * hz as f64 / 48_000.0 * std::f64::consts::TAU).sin() as f32
        };
        let at = |n: usize| [wave(n, 330.0) * 0.4, wave(n, 5_000.0) * 0.3];
        (0..frames).map(at).collect()
    }

    fn run(model: &mut Shares, song: &[Frame]) -> [Vec<Frame>; PARTS] {
        let mut parts: [Vec<Frame>; PARTS] = Default::default();
        let read = |from: i64, buffer: &mut [Frame]| {
            buffer.copy_from_slice(&song[from as usize..][..buffer.len()]);
        };
        let write = |pieces: [&[Frame]; PARTS]| {
            for (part, piece) in parts.iter_mut().zip(pieces) {
                assert_eq!(piece.len(), pieces[0].len());
                part.extend_from_slice(piece);
            }
            Ok(())
        };
        assert!(split(model, song.len() as i64, read, write, |_| true).unwrap());
        parts
    }

    /// The parts give the song, and each is the share that the model gave it.
    fn assert_parts(song: &[Frame], parts: &[Vec<Frame>; PARTS]) {
        for part in parts {
            assert_eq!(part.len(), song.len());
        }
        for (n, frame) in song.iter().enumerate() {
            for side in 0..2 {
                let sum: f32 = parts.iter().map(|part| part[n][side]).sum();
                assert!((sum - frame[side]).abs() < 2e-7, "frame {n}: {sum}");
            }
        }
        // A song that begins or ends abruptly has frequencies there that the network cannot hear.
        for (part, share) in parts.iter().zip([SHARES[3], SHARES[0], SHARES[1]]) {
            for n in 100..song.len().saturating_sub(100) {
                for side in 0..2 {
                    let error = part[n][side] - song[n][side] * share;
                    assert!(error.abs() < 1e-3, "frame {n}: {error}");
                }
            }
        }
    }

    #[test]
    fn pieces_join_without_a_seam() {
        let song = song(48_000 * 21);
        let mut model = Shares::default();
        assert_parts(&song, &run(&mut model, &song));
        assert_eq!(model.runs, 3);
    }

    #[test]
    fn songs_can_have_any_length() {
        // Around the 528,000 frames that fit in one piece, and hardly anything.
        for frames in [0, 1, 7, 1_000, 527_999, 528_000, 528_001] {
            let song = song(frames);
            assert_parts(&song, &run(&mut Shares::default(), &song));
        }
    }

    #[test]
    fn silence_stays_silent() {
        let mut model = Shares::default();
        let parts = run(&mut model, &vec![[0.0; 2]; 48_000 * 12]);
        assert!(parts.iter().flatten().flatten().all(|x| *x == 0.0));
        assert_eq!(model.runs, 0);
    }

    #[test]
    fn leaves_a_graphics_card_that_fails() {
        let song = song(48_000 * 15);
        for broken in [f32::NAN, 60.0, 0.0] {
            let mut model = Shares {
                gpu: true,
                broken: Some(broken),
                ..Default::default()
            };
            assert_parts(&song, &run(&mut model, &song));
            assert!(!model.gpu);
            assert_eq!(model.runs, 3);
        }
    }

    #[test]
    fn can_be_cancelled_and_passes_errors_on() {
        let song = song(48_000 * 15);
        let read = |from: i64, buffer: &mut [Frame]| {
            buffer.copy_from_slice(&song[from as usize..][..buffer.len()]);
        };
        let seen = RefCell::new(Vec::new());
        let progress = |done: f32| {
            seen.borrow_mut().push(done);
            done < 0.5
        };
        let frames = song.len() as i64;
        let mut model = Shares::default();
        assert!(!split(&mut model, frames, read, |_| Ok(()), progress).unwrap());
        assert_eq!(*seen.borrow(), [0.0, 0.5]);

        let full = |_: [&[Frame]; PARTS]| Err(io::ErrorKind::StorageFull.into());
        let result = split(&mut model, frames, read, full, |_| true);
        assert!(matches!(result, Err(Error::Write(_))));
    }

    #[test]
    fn neighbours_add_up_to_one() {
        for at in 0..SIZE - STRIDE {
            let sum = fade(at, false, true) + fade(at + STRIDE, true, false);
            assert!((sum - 1.0).abs() < 1e-6);
        }
        assert_eq!(fade(0, true, true), 1.0);
        assert_eq!(fade(SIZE - 1, false, true), 1.0);
    }
}
