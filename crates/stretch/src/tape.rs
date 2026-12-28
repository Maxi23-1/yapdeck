//! The last moments of what went in, from which grains are cut at any place and speed.

use std::f64::consts::PI;

/// Zero crossings of the sinc on each side.
const REACH: usize = 16;
/// Places between two samples for which it is worked out. Those between them are blended.
const PLACES: usize = 64;

pub struct Tape {
    /// One for each channel. Everything is there twice, so that any piece is in one piece.
    channels: Vec<Vec<f32>>,
    size: usize,
    /// Frames that went in.
    pub fed: i64,
}

impl Tape {
    pub fn new(channels: usize, least: usize) -> Self {
        let size = least.next_power_of_two();
        Self {
            channels: vec![vec![0.0; 2 * size]; channels],
            size,
            fed: 0,
        }
    }

    pub fn clear(&mut self) {
        self.channels
            .iter_mut()
            .for_each(|samples| samples.fill(0.0));
        self.fed = 0;
    }

    pub fn push(&mut self, input: &[f32]) {
        let count = self.channels.len();
        for (channel, samples) in self.channels.iter_mut().enumerate() {
            let (first, second) = samples.split_at_mut(self.size);
            let mut at = self.fed as usize % self.size;
            for x in input.iter().skip(channel).step_by(count) {
                first[at] = *x;
                second[at] = *x;
                at = (at + 1) % self.size;
            }
        }
        self.fed += (input.len() / count) as i64;
    }

    pub fn piece(&self, channel: usize, from: i64, length: usize) -> &[f32] {
        let at = from.rem_euclid(self.size as i64) as usize;
        &self.channels[channel][at..at + length]
    }
}

/// Reads faster or slower, for another pitch.
pub struct Reader {
    ratio: f64,
    /// Samples on each side that count.
    half: usize,
    /// Rows of `2 * half` weights, one for each place.
    table: Vec<f32>,
    weights: Vec<f32>,
}

impl Reader {
    /// Highest ratio, and one over the lowest.
    pub const MOST: f64 = 2.0;
    /// Samples on each side at that ratio.
    pub const REACH: usize = REACH * Self::MOST as usize;

    pub fn new() -> Self {
        let widest = 2 * Self::REACH;
        Self {
            ratio: 1.0,
            half: REACH,
            table: vec![0.0; (PLACES + 1) * widest],
            weights: vec![0.0; widest],
        }
    }

    pub fn ratio(&self) -> f64 {
        self.ratio
    }

    pub fn set_ratio(&mut self, ratio: f64) {
        let ratio = ratio.clamp(1.0 / Self::MOST, Self::MOST);
        if ratio == self.ratio {
            return;
        }
        self.ratio = ratio;
        // What would be too high for the result is left out.
        let squeeze = ratio.max(1.0);
        self.half = (REACH as f64 * squeeze).ceil() as usize;
        let cut = 0.94 / squeeze;
        for (place, row) in self
            .table
            .chunks_mut(2 * self.half)
            .take(PLACES + 1)
            .enumerate()
        {
            let past = place as f64 / PLACES as f64;
            let mut sum = 0.0;
            for (n, weight) in row.iter_mut().enumerate() {
                let x = n as f64 - (self.half - 1) as f64 - past;
                let sinc = if x == 0.0 {
                    1.0
                } else {
                    (PI * cut * x).sin() / (PI * cut * x)
                };
                let turn = PI * x / self.half as f64;
                let window = 0.42 + 0.5 * turn.cos() + 0.08 * (2.0 * turn).cos();
                *weight = (sinc * window) as f32;
                sum += *weight;
            }
            row.iter_mut().for_each(|weight| *weight /= sum);
        }
    }

    /// Fills a grain for each channel, `grains` one after the other, around `middle`. They lie
    /// `back` frames of the result earlier.
    pub fn cut(
        &mut self,
        tape: &Tape,
        middle: i64,
        back: usize,
        window: &[f32],
        grains: &mut [f32],
    ) {
        let length = window.len();
        let first = -((length / 2 + back) as i64);
        if self.ratio == 1.0 {
            for (channel, grain) in grains.chunks_mut(length).enumerate() {
                let piece = tape.piece(channel, middle + first, length);
                for ((slot, x), w) in grain.iter_mut().zip(piece).zip(window) {
                    *slot = x * w;
                }
            }
            return;
        }
        let taps = 2 * self.half;
        for (n, w) in window.iter().enumerate() {
            let at = (first + n as i64) as f64 * self.ratio;
            let whole = at.floor();
            let place = (at - whole) * PLACES as f64;
            let row = place as usize;
            let blend = (place - row as f64) as f32;
            let (a, b) = self.table[row * taps..(row + 2) * taps].split_at(taps);
            for ((weight, a), b) in self.weights.iter_mut().zip(a).zip(b) {
                *weight = (a + (b - a) * blend) * w;
            }
            let from = middle + whole as i64 - (self.half as i64 - 1);
            for (channel, grain) in grains.chunks_mut(length).enumerate() {
                grain[n] = dot(tape.piece(channel, from, taps), &self.weights[..taps]);
            }
        }
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    // Eight sums at once, which the compiler does in one go.
    let ((a, a_rest), (b, b_rest)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    let mut sums = [0.0f32; 8];
    for (a, b) in a.iter().zip(b) {
        for ((sum, a), b) in sums.iter_mut().zip(a).zip(b) {
            *sum += a * b;
        }
    }
    let rest: f32 = a_rest.iter().zip(b_rest).map(|(a, b)| a * b).sum();
    sums.iter().sum::<f32>() + rest
}
