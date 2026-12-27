//! Windowed-sinc sample rate conversion with a ratio that can change while running.

use std::f64::consts::PI;

const TAPS: usize = 32;
const PHASES: usize = 256;
/// Sums kept side by side: added up in order, the compiler could not use vector instructions.
const LANES: usize = 8;

/// `C` interleaved channels. Feed it with [`Self::push`] and read with [`Self::pop`].
pub struct Resampler<const C: usize> {
    /// `PHASES + 1` rows of `TAPS`, so neighbouring rows can be interpolated without wrapping.
    kernel: Box<[f32]>,
    /// The last `TAPS` frames, stored twice so any window is contiguous.
    history: [[f32; C]; TAPS * 2],
    write: usize,
    /// Input frames per output frame.
    step: f64,
    /// Position of the next output frame, in input frames after the newest window.
    phase: f64,
}

impl<const C: usize> Resampler<C> {
    pub fn new(from: f64, to: f64) -> Self {
        let step = from / to;
        Self {
            kernel: kernel((1.0 / step).min(1.0) * 0.94),
            history: [[0.0; C]; TAPS * 2],
            write: 0,
            step,
            phase: 1.0,
        }
    }

    /// Nudges the ratio, for following a clock that runs slightly fast or slow.
    pub fn set_step(&mut self, step: f64) {
        self.step = step;
    }

    /// True while more input is needed before the next output frame.
    pub fn hungry(&self) -> bool {
        self.phase >= 1.0
    }

    pub fn push(&mut self, frame: [f32; C]) {
        self.history[self.write] = frame;
        self.history[self.write + TAPS] = frame;
        self.write = (self.write + 1) % TAPS;
        self.phase -= 1.0;
    }

    pub fn pop(&mut self) -> [f32; C] {
        let position = self.phase * PHASES as f64;
        let row = (position as usize).min(PHASES - 1);
        let blend = (position - row as f64) as f32;
        let low = self.kernel[row * TAPS..][..TAPS].as_chunks::<LANES>().0;
        let high = self.kernel[(row + 1) * TAPS..][..TAPS]
            .as_chunks::<LANES>()
            .0;
        let window = self.history[self.write..][..TAPS].as_chunks::<LANES>().0;
        let mut sums = [[0.0; C]; LANES];
        for ((frames, low), high) in window.iter().zip(low).zip(high) {
            for lane in 0..LANES {
                let weight = low[lane] + (high[lane] - low[lane]) * blend;
                for channel in 0..C {
                    sums[lane][channel] += frames[lane][channel] * weight;
                }
            }
        }
        let out = std::array::from_fn(|channel| sums.iter().map(|sum| sum[channel]).sum());
        self.phase += self.step;
        out
    }
}

/// Converts a whole interleaved block, appending to `out`.
pub fn convert<const C: usize>(resampler: &mut Resampler<C>, input: &[f32], out: &mut Vec<f32>) {
    out.reserve((input.len() as f64 / resampler.step) as usize + 2 * C);
    for frame in input.as_chunks::<C>().0 {
        resampler.push(std::array::from_fn(|channel| frame[channel]));
        while !resampler.hungry() {
            out.extend_from_slice(&resampler.pop());
        }
    }
}

fn kernel(cutoff: f64) -> Box<[f32]> {
    let centre = TAPS as f64 / 2.0;
    let mut table = Vec::with_capacity((PHASES + 1) * TAPS);
    for phase in 0..=PHASES {
        let offset = phase as f64 / PHASES as f64;
        let row: Vec<f64> = (0..TAPS)
            .map(|tap| {
                let x = tap as f64 + 1.0 - centre - offset;
                let sinc = if x.abs() < 1e-9 {
                    cutoff
                } else {
                    (PI * x * cutoff).sin() / (PI * x)
                };
                let w = (x / centre).clamp(-1.0, 1.0);
                let window = 0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos();
                sinc * window
            })
            .collect();
        let total: f64 = row.iter().sum();
        table.extend(row.iter().map(|weight| (weight / total) as f32));
    }
    table.into_boxed_slice()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: f64, hz: f64, seconds: f64) -> Vec<f32> {
        (0..(rate * seconds) as usize)
            .map(|n| (n as f64 * hz / rate * 2.0 * PI).sin() as f32)
            .collect()
    }

    /// Everything that is not the expected sine, relative to it, in dB.
    fn residue(signal: &[f32], rate: f64, hz: f64) -> f64 {
        let body = &signal[signal.len() / 4..signal.len() * 3 / 4];
        let (mut s, mut c) = (0.0, 0.0);
        for (n, x) in body.iter().enumerate() {
            let angle = n as f64 * hz / rate * 2.0 * PI;
            s += *x as f64 * angle.sin();
            c += *x as f64 * angle.cos();
        }
        let scale = 2.0 / body.len() as f64;
        let (s, c) = (s * scale, c * scale);
        let error: f64 = body
            .iter()
            .enumerate()
            .map(|(n, x)| {
                let angle = n as f64 * hz / rate * 2.0 * PI;
                (*x as f64 - s * angle.sin() - c * angle.cos()).powi(2)
            })
            .sum();
        10.0 * (error * scale / (s * s + c * c)).log10()
    }

    #[test]
    fn keeps_a_tone_clean() {
        for (from, to) in [(44100.0, 48000.0), (48000.0, 16000.0), (22050.0, 48000.0)] {
            let input = tone(from, 1000.0, 1.0);
            let mut out = Vec::new();
            convert(&mut Resampler::<1>::new(from, to), &input, &mut out);
            assert!((out.len() as f64 - to).abs() < 4.0, "{} frames", out.len());
            let noise = residue(&out, to, 1000.0);
            assert!(noise < -70.0, "{from} to {to}: {noise:.1} dB");
        }
    }
}
