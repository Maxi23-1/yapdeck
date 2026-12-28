//! Sample rate conversion between 48 kHz and the 44.1 kHz of the network. The filter is symmetric
//! and every frame is computed from its exact place, so nothing moves in time and a song can be
//! converted in pieces that fit together perfectly.

use crate::Frame;
use std::f64::consts::PI;

/// Frames of the input on each side of an output frame.
pub const REACH: i64 = 64;
const TAPS: usize = 2 * REACH as usize;
/// Nothing above this survives, and everything up to 19.8 kHz does.
const CUTOFF: f64 = 20_840.0;
/// Shape of the Kaiser window for 100 dB.
const BETA: f64 = 10.06;

pub struct Resampler {
    /// Output frame `n` is at `n * down / up` in the input.
    up: i64,
    down: i64,
    /// One row of weights for each of the `up` places between two input frames.
    kernel: Box<[f32]>,
}

impl Resampler {
    pub fn to_network() -> Self {
        Self::new(147, 160, CUTOFF * 2.0 / 48_000.0)
    }

    pub fn from_network() -> Self {
        Self::new(160, 147, CUTOFF * 2.0 / 44_100.0)
    }

    fn new(up: i64, down: i64, cutoff: f64) -> Self {
        let mut kernel = Vec::with_capacity(up as usize * TAPS);
        for place in 0..up {
            let row = (1..=TAPS as i64).map(|tap| {
                let x = (tap - REACH) as f64 - place as f64 / up as f64;
                let window = bessel(BETA * (1.0 - (x / REACH as f64).powi(2)).max(0.0).sqrt());
                sinc(x * cutoff) * window
            });
            let row: Vec<f64> = row.collect();
            let total: f64 = row.iter().sum();
            kernel.extend(row.iter().map(|weight| (weight / total) as f32));
        }
        Self {
            up,
            down,
            kernel: kernel.into(),
        }
    }

    /// First input frame that output frame `at` needs.
    pub fn first(&self, at: i64) -> i64 {
        (at * self.down).div_euclid(self.up) - REACH + 1
    }

    /// Input frame after the last one that output frame `at` needs.
    pub fn end(&self, at: i64) -> i64 {
        self.first(at) + TAPS as i64
    }

    /// How many output frames there are for so many input frames.
    pub fn frames(&self, input: i64) -> i64 {
        (input * self.up + self.down - 1) / self.down
    }

    /// Output frame after the last one that only needs input before `end`.
    pub fn ready(&self, end: i64) -> i64 {
        ((end - REACH) * self.up + self.down - 1).div_euclid(self.down)
    }

    /// Computes the output from frame `at` on. `input` starts at frame `from`, and there is silence
    /// around it.
    pub fn run(&self, input: &[Frame], from: i64, at: i64, output: &mut [Frame]) {
        for (n, out) in (at..).zip(output) {
            let place = (n * self.down).rem_euclid(self.up) as usize;
            let row = &self.kernel[place * TAPS..][..TAPS];
            let first = self.first(n) - from;
            *out = match usize::try_from(first)
                .ok()
                .and_then(|i| input.get(i..i + TAPS))
            {
                Some(window) => weigh(window, row),
                None => {
                    let frame = |i: i64| usize::try_from(i).ok().and_then(|i| input.get(i));
                    let window: [Frame; TAPS] =
                        std::array::from_fn(|i| *frame(first + i as i64).unwrap_or(&[0.0; 2]));
                    weigh(&window, row)
                }
            };
        }
    }
}

/// In lanes, which the compiler turns into vector instructions.
fn weigh(window: &[Frame], row: &[f32]) -> Frame {
    let mut lanes = [[0.0_f32; 2]; 4];
    for (frames, weights) in window.as_chunks::<4>().0.iter().zip(row.as_chunks::<4>().0) {
        for lane in 0..4 {
            lanes[lane][0] += frames[lane][0] * weights[lane];
            lanes[lane][1] += frames[lane][1] * weights[lane];
        }
    }
    let [a, b, c, d] = lanes;
    [a[0] + b[0] + c[0] + d[0], a[1] + b[1] + c[1] + d[1]]
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// The modified Bessel function of order zero.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..40 {
        term *= (x / 2.0 / k as f64).powi(2);
        sum += term;
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, rate: f64, from: i64, frames: usize) -> Vec<Frame> {
        let at = |n: i64| (n as f64 * hz / rate * 2.0 * PI).sin() as f32;
        (from..).take(frames).map(|n| [at(n), -at(n)]).collect()
    }

    /// The largest difference in dB.
    fn difference(a: &[Frame], b: &[Frame]) -> f32 {
        let differences = a.iter().flatten().zip(b.iter().flatten());
        let largest = differences.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        20.0 * largest.log10()
    }

    #[test]
    fn tones_keep_their_place() {
        for (resampler, from, to) in [
            (Resampler::to_network(), 48_000.0, 44_100.0),
            (Resampler::from_network(), 44_100.0, 48_000.0),
        ] {
            for hz in [50.0, 1_000.0, 10_000.0, 19_500.0] {
                let input = tone(hz, from, 0, 5_000);
                let mut output = vec![[0.0; 2]; 3_000];
                resampler.run(&input, 0, 500, &mut output);
                let error = difference(&output, &tone(hz, to, 500, 3_000));
                assert!(error < -90.0, "{hz} Hz from {from}: {error:.0} dB");
            }
        }
    }

    #[test]
    fn what_the_network_cannot_hear_does_not_fold_back() {
        let input = tone(23_000.0, 48_000.0, 0, 5_000);
        let mut output = vec![[0.0; 2]; 3_000];
        Resampler::to_network().run(&input, 0, 500, &mut output);
        assert!(difference(&output, &vec![[0.0; 2]; 3_000]) < -90.0);
    }

    #[test]
    fn pieces_fit_together() {
        let resampler = Resampler::from_network();
        let input = tone(3_000.0, 44_100.0, 0, 4_000);
        let mut whole = vec![[0.0; 2]; 4_200];
        resampler.run(&input, 0, -50, &mut whole);
        let mut pieces = vec![[0.0; 2]; 4_200];
        for (i, piece) in pieces.chunks_mut(577).enumerate() {
            let at = i as i64 * 577 - 50;
            let from = resampler.first(at).max(0);
            let end = resampler.end(at + piece.len() as i64 - 1).min(4_000);
            resampler.run(&input[from as usize..end as usize], from, at, piece);
        }
        assert_eq!(whole, pieces);
    }

    #[test]
    fn knows_what_is_ready() {
        for resampler in [Resampler::to_network(), Resampler::from_network()] {
            for end in [-200, 0, 63, 64, 65, 1_000, 44_100, 363_825] {
                let ready = resampler.ready(end);
                assert!(resampler.end(ready - 1) <= end && resampler.end(ready) > end);
            }
        }
        assert_eq!(Resampler::to_network().frames(48_000), 44_100);
        assert_eq!(Resampler::to_network().frames(1), 1);
        assert_eq!(Resampler::from_network().frames(44_100), 48_000);
    }
}
