//! Brings the sum of all lanes to its loudness, without a single peak above the limit.

use crate::{study::db, Frame, RATE};
use std::f32::consts::{FRAC_1_SQRT_2, PI};
use yapdeck_dsp::{Filter, Shape};

/// Levels are kept for every thousandth of a second.
const STEP: usize = 48;
/// Highest that the finished mix may reach between its samples, in decibels. An MP3 of it may go
/// up to a decibel higher.
const CEILING: f32 = -2.2;
/// Steps in which the limiter turns down before a peak.
const AHEAD: usize = 5;

/// Rounds off what is close to the ceiling or above it, the way tape does. Short peaks of drums can
/// go without anybody missing them, and all the rest can be louder.
fn soft(x: f32, ceiling: f32) -> f32 {
    let (from, most) = (0.72 * ceiling, 1.2 * ceiling);
    let size = x.abs();
    if size <= from {
        return x;
    }
    let room = most - from;
    (from + room * ((size - from) / room).tanh()).copysign(x)
}

/// Finds what a signal reaches between its samples (BS.1770, annex 2, with a longer filter).
pub struct TruePeak {
    table: [[f32; 16]; 3],
    past: [[f32; 16]; 2],
    at: usize,
}

impl TruePeak {
    pub fn new() -> Self {
        let table = [0.25f32, 0.5, 0.75].map(|off| {
            std::array::from_fn(|tap| {
                let x = tap as f32 - 7.0 - off;
                let t = x / 8.0;
                (PI * x).sin() / (PI * x) * (0.5 + 0.5 * (PI * t).cos())
            })
        });
        Self {
            table,
            past: [[0.0; 16]; 2],
            at: 0,
        }
    }

    /// The highest value around the sound of 8 frames ago.
    #[inline]
    pub fn next(&mut self, frame: Frame) -> f32 {
        self.at = (self.at + 1) % 16;
        let mut most = 0.0f32;
        for (past, x) in self.past.iter_mut().zip(frame) {
            past[self.at] = x;
            most = most.max(x.abs());
            // Only near a high sample can there be something higher.
            let near = past.iter().fold(0.0f32, |most, x| most.max(x.abs()));
            if near < 0.05 {
                continue;
            }
            for row in &self.table {
                let sum: f32 = (0..16)
                    .map(|tap| row[tap] * past[(self.at + 1 + tap) % 16])
                    .sum();
                most = most.max(sum.abs());
            }
        }
        most
    }
}

/// What happens to the sum before its level is set: the lowest rumble goes, and what is loud is
/// held together a little.
pub struct Glue {
    cut: [[Filter; 2]; 2],
    level: f32,
    gain: f32,
}

impl Glue {
    pub fn new() -> Self {
        let cut = |q| Filter::new(Shape::HighPass, RATE, 25.0, q, 0.0);
        let [a, b] = Filter::BUTTERWORTH_4;
        Self {
            cut: [[cut(a), cut(b)]; 2],
            level: 0.0,
            gain: 1.0,
        }
    }

    pub fn process(&mut self, audio: &mut [Frame]) {
        /// Decibels, for both sides added.
        const EDGE: f32 = -14.0;
        let come = 1.0 - (-1.0 / (0.03 * RATE)).exp();
        let go = 1.0 - (-1.0 / (0.2 * RATE)).exp();
        for piece in audio.chunks_mut(32) {
            for frame in piece.iter_mut() {
                for (x, cut) in frame.iter_mut().zip(&mut self.cut) {
                    let once = cut[0].next(*x);
                    *x = cut[1].next(once);
                }
                let power = frame[0] * frame[0] + frame[1] * frame[1];
                self.level += (power - self.level) * if power > self.level { come } else { go };
            }
            let down = ((db(self.level) - EDGE).max(0.0) / 3.0).min(3.0);
            let to = 10f32.powf(-down / 20.0);
            let step = (to - self.gain) / piece.len() as f32;
            for frame in piece {
                self.gain += step;
                *frame = frame.map(|x| x * self.gain);
            }
        }
    }
}

/// Loudness and peaks of a sum, from which the last gain is worked out.
pub struct Meter {
    ears: [[Filter; 2]; 2],
    truth: TruePeak,
    count: usize,
    power: f32,
    peak: f32,
    steps: Vec<(f32, f32)>,
}

impl Meter {
    pub fn new() -> Self {
        let ear = [
            Filter::new(Shape::HighShelf, RATE, 1500.0, FRAC_1_SQRT_2, 4.0),
            Filter::new(Shape::HighPass, RATE, 38.0, 0.5, 0.0),
        ];
        Self {
            ears: [ear, ear],
            truth: TruePeak::new(),
            count: 0,
            power: 0.0,
            peak: 0.0,
            steps: Vec::new(),
        }
    }

    pub fn push(&mut self, audio: &[Frame]) {
        for frame in audio {
            for (x, ear) in frame.iter().zip(&mut self.ears) {
                let once = ear[0].next(*x);
                let heard = ear[1].next(once);
                self.power += heard * heard;
            }
            self.peak = self.peak.max(self.truth.next(*frame));
            self.count += 1;
            if self.count == STEP {
                self.steps.push((self.power / STEP as f32, self.peak));
                (self.count, self.power, self.peak) = (0, 0.0, 0.0);
            }
        }
    }

    /// How loud a stretch of seconds is, in decibels.
    pub fn between(&self, from: f64, to: f64) -> f32 {
        let step = |time: f64| (time * f64::from(RATE) / STEP as f64) as usize;
        let end = step(to).min(self.steps.len());
        let part = &self.steps[step(from).min(end)..end];
        db(part.iter().map(|step| step.0).sum::<f32>() / part.len().max(1) as f32)
    }

    /// Goes on as if everything had been turned up or down by `gain`, which gets a time in seconds.
    /// Returns what it was in every step.
    pub fn shape(&mut self, gain: impl Fn(f64) -> f32) -> Vec<f32> {
        let gains = (0..self.steps.len()).map(|n| gain((n * STEP) as f64 / f64::from(RATE)));
        let gains: Vec<f32> = gains.collect();
        for ((power, peak), gain) in self.steps.iter_mut().zip(&gains) {
            *power *= gain * gain;
            *peak *= gain;
        }
        gains
    }

    /// Integrated loudness and highest peak, in LUFS and dBTP.
    pub fn result(&self) -> (f32, f32) {
        let power: Vec<f32> = self.steps.iter().map(|step| step.0).collect();
        let peak = self
            .steps
            .iter()
            .fold(0.0f32, |peak, step| peak.max(step.1));
        (loudness(&power), db(peak * peak))
    }

    /// The gain that brings the mix to about `wanted` LUFS.
    pub fn level(&self, wanted: f32) -> f32 {
        let ceiling = 10f32.powf(CEILING / 20.0);
        let count = self.steps.len().max(1) as f32;
        // Rather a little quieter than flat: only so much of it may go beyond the ceiling.
        let over = |gain: f32, by: f32| {
            let most = ceiling * 10f32.powf(by / 20.0) / gain;
            self.steps.iter().filter(|step| step.1 > most).count() as f32 / count
        };
        let mut gain = wanted - self.result().0;
        for _ in 0..24 {
            let times = 10f32.powf(gain / 20.0);
            if over(times, 1.5) <= 0.2 && over(times, 5.0) <= 0.02 {
                break;
            }
            gain -= 0.4;
        }
        10f32.powf(gain / 20.0)
    }

    /// The gains that keep what was heard below the ceiling.
    pub fn limiter(&self) -> Limiter {
        let limit = self.limit(10f32.powf(CEILING / 20.0));
        let lowest = limit.iter().copied().fold(1.0f32, f32::min);
        Limiter {
            limit,
            most: -20.0 * lowest.log10(),
        }
    }

    fn limit(&self, ceiling: f32) -> Vec<f32> {
        let count = self.steps.len();
        // The peak of a step is known a few samples late, so the one after counts too.
        let peak = |at: usize| self.steps.get(at).map_or(0.0, |step| step.1);
        let back = 1.0 - (-(STEP as f32) / (0.08 * RATE)).exp();
        let mut held = 1.0f32;
        let needed: Vec<f32> = (0..count)
            .map(|at| {
                let peak = peak(at).max(peak(at + 1));
                let wanted = if peak > ceiling { ceiling / peak } else { 1.0 };
                held = if wanted < held {
                    wanted
                } else {
                    held + (wanted - held) * back
                };
                held
            })
            .collect();
        let lowest: Vec<f32> = (0..count)
            .map(|at| {
                let near = &needed[at.saturating_sub(1)..(at + AHEAD + 2).min(count)];
                near.iter().copied().fold(1.0, f32::min)
            })
            .collect();
        (0..count)
            .map(|at| {
                let near = &lowest[at.saturating_sub(AHEAD)..=at];
                near.iter().sum::<f32>() / near.len() as f32
            })
            .collect()
    }
}

/// Turns everything up, and rounds off what would go beyond the ceiling. `gains` are those that the
/// meter was shaped with.
pub fn drive(audio: &mut [Frame], gain: f32, gains: &[f32]) {
    let ceiling = 10f32.powf(CEILING / 20.0);
    moved(audio, 0, gains, |x, by| soft(x * gain * by, ceiling));
}

/// Changes every sample by a curve that has a value for each step.
fn moved(audio: &mut [Frame], from: usize, curve: &[f32], change: impl Fn(f32, f32) -> f32) {
    for (n, frame) in audio.iter_mut().enumerate() {
        let at = from + n;
        let (step, t) = (at / STEP, (at % STEP) as f32 / STEP as f32);
        let a = curve.get(step).copied().unwrap_or(1.0);
        let b = curve.get(step + 1).copied().unwrap_or(a);
        let by = a + (b - a) * t;
        *frame = frame.map(|x| change(x, by));
    }
}

pub struct Limiter {
    limit: Vec<f32>,
    /// Decibels that the loudest peak is turned down by.
    pub most: f32,
}

impl Limiter {
    pub fn apply(&self, audio: &mut [Frame], from: usize) {
        moved(audio, from, &self.limit, |x, by| x * by);
    }
}

/// Integrated loudness (BS.1770) from the power in every step.
fn loudness(power: &[f32]) -> f32 {
    let tenths: Vec<f64> = power
        .chunks(100)
        .map(|part| part.iter().map(|x| f64::from(*x)).sum::<f64>() / part.len() as f64)
        .collect();
    let blocks: Vec<f64> = tenths
        .windows(4)
        .map(|part| part.iter().sum::<f64>() / 4.0)
        .collect();
    let mean = |floor: f64| {
        let loud = blocks.iter().filter(|power| **power > floor);
        loud.clone().sum::<f64>() / loud.count().max(1) as f64
    };
    let floor = 10f64.powf((-70.0 + 0.691) / 10.0);
    let level = mean((mean(floor) * 0.1).max(floor));
    (10.0 * level.max(1e-9).log10() - 0.691) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_gets_past_the_limit() {
        let mut audio: Vec<Frame> = (0..480_000)
            .map(|n| {
                let t = n as f32 / RATE;
                let hit = if n % 24_000 < 300 { 0.9 } else { 0.1 };
                [(t * 9000.3 * PI).sin() * hit, (t * 300.0 * PI).sin() * hit]
            })
            .collect();
        let mut meter = Meter::new();
        meter.push(&audio);
        drive(&mut audio, meter.level(-10.0), &[]);
        let mut driven = Meter::new();
        driven.push(&audio);
        let limiter = driven.limiter();
        limiter.apply(&mut audio, 0);
        let mut after = Meter::new();
        after.push(&audio);
        let (loud, peak) = after.result();
        assert!(peak <= -2.0, "{peak} dBTP");
        assert!(
            limiter.most > 0.3 && loud > -18.0,
            "{} {loud}",
            limiter.most
        );
    }

    #[test]
    fn loudness_is_that_of_the_standard() {
        // A sine of 997 Hz at -20 dBFS in both ears is -20 LUFS.
        let audio: Vec<Frame> = (0..480_000)
            .map(|n| [(n as f32 / RATE * 997.0 * 2.0 * PI).sin() * 0.1; 2])
            .collect();
        let mut meter = Meter::new();
        meter.push(&audio);
        let (loud, peak) = meter.result();
        assert!((loud + 20.0).abs() < 0.15, "{loud}");
        assert!((peak + 20.0).abs() < 0.1, "{peak}");
    }
}
