//! What a mixer channel does to the sound: three bands that can be taken out completely, and one
//! knob that muffles or thins.

use crate::{Frame, RATE};
use std::f32::consts::{FRAC_1_SQRT_2, PI};

/// Where the bands meet, in hertz.
const LOW: f32 = 250.0;
const HIGH: f32 = 2500.0;

/// A state variable filter for both ears, which gives all its responses at once.
#[derive(Clone, Copy, Default)]
struct Svf {
    g: f32,
    k: f32,
    a: f32,
    z: [Frame; 2],
}

/// Low, band and high.
type Split = [f32; 3];

impl Svf {
    fn new(hertz: f32, q: f32) -> Self {
        let mut filter = Self::default();
        filter.set(hertz, q);
        filter
    }

    fn set(&mut self, hertz: f32, q: f32) {
        self.g = (PI * hertz.clamp(10.0, RATE * 0.45) / RATE).tan();
        self.k = 1.0 / q;
        self.a = 1.0 / (1.0 + self.g * (self.g + self.k));
    }

    fn step(&mut self, side: usize, x: f32) -> Split {
        let [z1, z2] = [self.z[0][side], self.z[1][side]];
        let high = (x - (self.g + self.k) * z1 - z2) * self.a;
        let band = self.g * high + z1;
        let low = self.g * band + z2;
        self.z[0][side] = self.g * high + band;
        self.z[1][side] = self.g * band + low;
        [low, band, high]
    }

    /// Both slopes of a crossover, and the sound turned in phase the way their sum is.
    fn turned(&mut self, side: usize, x: f32) -> f32 {
        let [low, band, high] = self.step(side, x);
        low - self.k * band + high
    }
}

/// Splits in two so steeply that either side can go without leaving a trace, and that both
/// together are flat again.
#[derive(Clone, Copy)]
struct Crossover {
    split: Svf,
    low: Svf,
    high: Svf,
}

impl Crossover {
    fn new(hertz: f32) -> Self {
        let filter = Svf::new(hertz, FRAC_1_SQRT_2);
        Self {
            split: filter,
            low: filter,
            high: filter,
        }
    }

    fn step(&mut self, side: usize, x: f32) -> (f32, f32) {
        let [low, _, high] = self.split.step(side, x);
        (self.low.step(side, low)[0], self.high.step(side, high)[2])
    }
}

/// Bass, mids and highs, each from nothing to twice as loud.
#[derive(Clone, Copy)]
pub struct Bands {
    lower: Crossover,
    upper: Crossover,
    /// Turns the bass the way the other two were turned by the second crossover.
    align: Svf,
}

impl Bands {
    pub fn new() -> Self {
        Self {
            lower: Crossover::new(LOW),
            upper: Crossover::new(HIGH),
            align: Svf::new(HIGH, FRAC_1_SQRT_2),
        }
    }

    pub fn process(&mut self, audio: &mut [Frame], from: [f32; 3], to: [f32; 3]) {
        let step = 1.0 / audio.len() as f32;
        for (n, frame) in audio.iter_mut().enumerate() {
            let t = n as f32 * step;
            let gain: [f32; 3] =
                std::array::from_fn(|band| from[band] + (to[band] - from[band]) * t);
            for (side, sample) in frame.iter_mut().enumerate() {
                let (low, rest) = self.lower.step(side, *sample);
                let (mid, high) = self.upper.step(side, rest);
                let low = self.align.turned(side, low);
                *sample = low * gain[0] + mid * gain[1] + high * gain[2];
            }
        }
    }
}

/// In the middle it does nothing. To the left the highs go, to the right the bass.
#[derive(Clone, Copy)]
pub struct Sweep {
    stages: [Svf; 2],
    /// Which end is in use, so that crossing the middle never mixes the two.
    is_high: bool,
    /// Share of the filtered sound, which moves slowly enough that nothing clicks.
    wet: f32,
}

/// Part of the way that still counts as the middle.
const REST: f32 = 0.02;
/// A hundredth of a second from nothing to everything.
const WET_STEP: f32 = 100.0 / RATE;

impl Sweep {
    pub fn new() -> Self {
        Self {
            stages: [Svf::new(1000.0, FRAC_1_SQRT_2); 2],
            is_high: false,
            wet: 0.0,
        }
    }

    pub fn process(&mut self, audio: &mut [Frame], from: f32, to: f32) {
        if self.wet == 0.0 && from.abs() <= REST / 2.0 && to.abs() <= REST / 2.0 {
            self.stages
                .iter_mut()
                .for_each(|stage| stage.z = Default::default());
            return;
        }
        // Finer while it moves, or the steps would be heard.
        let length = if from == to { 16 } else { 4 };
        let pieces = audio.len().div_ceil(length);
        for (n, piece) in audio.chunks_mut(length).enumerate() {
            let at = from + (to - from) * n as f32 / pieces as f32;
            let wants_high = if at.abs() < REST / 2.0 {
                self.is_high
            } else {
                at > 0.0
            };
            // The other end has to wait until this one is no longer heard.
            let is_high = if self.wet == 0.0 {
                wants_high
            } else {
                self.is_high
            };
            if is_high != self.is_high {
                self.is_high = is_high;
                self.stages
                    .iter_mut()
                    .for_each(|stage| stage.z = Default::default());
            }
            let at = if wants_high == is_high { at } else { 0.0 };
            let way = ((at.abs() - REST) / (1.0 - REST)).clamp(0.0, 1.0);
            let hertz = if is_high {
                20.0 * (8000.0f32 / 20.0).powf(way)
            } else {
                20_000.0 * (90.0f32 / 20_000.0).powf(way)
            };
            // The whistle around the edge is strongest half way.
            let edge = 0.6 + 1.1 * (way * PI).sin();
            self.stages[0].set(hertz, 0.62);
            self.stages[1].set(hertz, edge.max(0.6));
            // Comes in within the first bit of the way, so leaving the middle makes no bump.
            let wet = ((at.abs() - REST / 2.0) / (REST * 1.5)).clamp(0.0, 1.0);
            let pick = if is_high { 2 } else { 0 };
            for frame in piece {
                self.wet += (wet - self.wet).clamp(-WET_STEP, WET_STEP);
                for (side, sample) in frame.iter_mut().enumerate() {
                    let once = self.stages[0].step(side, *sample)[pick];
                    let twice = self.stages[1].step(side, once)[pick];
                    *sample += (twice - *sample) * self.wet;
                }
            }
        }
    }
}

/// Keeps the mix just below full scale. It looks a moment ahead, so that it can turn down in time
/// instead of cutting peaks off.
pub struct Ceiling {
    ahead: Vec<Frame>,
    at: usize,
    gain: f32,
    /// Lowest gain that any frame still on its way needs, and for how long.
    wanted: f32,
    held: usize,
}

impl Ceiling {
    const LOOK: usize = 96;
    const TOP: f32 = 0.95;

    pub fn new() -> Self {
        Self {
            ahead: vec![[0.0; 2]; Self::LOOK],
            at: 0,
            gain: 1.0,
            wanted: 1.0,
            held: 0,
        }
    }

    pub fn process(&mut self, audio: &mut [Frame]) {
        // Down within the time it looks ahead, up again in about a fifth of a second.
        let attack = 1.0 - (-5.0 / Self::LOOK as f32).exp();
        let release = 1.0 - (-1.0 / (0.07 * RATE)).exp();
        for frame in audio {
            let peak = frame[0].abs().max(frame[1].abs());
            let needed = if peak > Self::TOP {
                Self::TOP / peak
            } else {
                1.0
            };
            if needed <= self.wanted {
                self.wanted = needed;
                self.held = Self::LOOK * 6;
            } else if self.held > 0 {
                self.held -= 1;
            } else {
                self.wanted += (needed - self.wanted) * release;
            }
            let speed = if self.wanted < self.gain {
                attack
            } else {
                0.02
            };
            self.gain += (self.wanted - self.gain) * speed;
            let out = std::mem::replace(&mut self.ahead[self.at], *frame);
            self.at = (self.at + 1) % Self::LOOK;
            // Whatever the smoothing missed by a hair is rounded off.
            *frame = out.map(|sample| round_off(sample * self.gain));
        }
    }
}

fn round_off(x: f32) -> f32 {
    const KNEE: f32 = 0.93;
    let size = x.abs();
    if size <= KNEE {
        return x;
    }
    let over = (size - KNEE) / (1.0 - KNEE);
    (KNEE + (1.0 - KNEE) * over / (1.0 + over)).copysign(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hertz: f32, level: f32) -> Vec<Frame> {
        (0..48_000)
            .map(|n| [(n as f32 / RATE * hertz * 2.0 * PI).sin() * level; 2])
            .collect()
    }

    /// Level of the settled part, relative to a sine of 1.
    fn level(audio: &[Frame]) -> f32 {
        let part = &audio[24_000..];
        (part.iter().map(|f| f[0] * f[0]).sum::<f32>() / part.len() as f32 * 2.0).sqrt()
    }

    fn through(hertz: f32, gains: [f32; 3]) -> f32 {
        let mut audio = tone(hertz, 1.0);
        Bands::new().process(&mut audio, gains, gains);
        level(&audio)
    }

    #[test]
    fn untouched_bands_are_flat() {
        for hertz in [30.0, 120.0, 250.0, 400.0, 1000.0, 2500.0, 6000.0, 15_000.0] {
            let level = through(hertz, [1.0; 3]);
            assert!((level - 1.0).abs() < 0.02, "{level} at {hertz}");
        }
    }

    #[test]
    fn a_band_can_go_completely() {
        assert!(through(60.0, [0.0, 1.0, 1.0]) < 0.005);
        assert!(through(800.0, [1.0, 0.0, 1.0]) < 0.03);
        assert!(through(10_000.0, [1.0, 1.0, 0.0]) < 0.005);
        assert!(through(60.0, [2.0, 1.0, 1.0]) > 1.9);
    }

    #[test]
    fn the_knob_takes_highs_or_bass() {
        let through = |hertz, at| {
            let mut audio = tone(hertz, 1.0);
            Sweep::new().process(&mut audio, at, at);
            level(&audio)
        };
        assert_eq!(through(1000.0, 0.0), level(&tone(1000.0, 1.0)));
        assert!(through(8000.0, -0.7) < 0.02);
        assert!(through(60.0, -0.7) > 0.8);
        assert!(through(60.0, 0.6) < 0.05);
        assert!(through(8000.0, 0.6) > 0.8);
    }

    #[test]
    fn sweeping_across_the_middle_does_not_click() {
        let mut audio = tone(200.0, 0.5);
        let mut sweep = Sweep::new();
        let count = audio.len() / 128;
        let at = |n: usize| (n as f32 / count as f32 * 2.0 - 1.0) * 0.5;
        for (n, block) in audio.as_chunks_mut::<128>().0.iter_mut().enumerate() {
            sweep.process(block, at(n), at(n + 1));
        }
        let jump = audio.windows(2).map(|w| (w[1][0] - w[0][0]).abs());
        assert!(jump.fold(0.0, f32::max) < 0.05);
    }

    #[test]
    fn nothing_passes_the_ceiling() {
        let mut audio = tone(50.0, 3.0);
        for (n, frame) in audio.iter_mut().enumerate() {
            if n % 5000 < 40 {
                *frame = frame.map(|x| x + 2.0);
            }
        }
        let mut quiet = tone(440.0, 0.5);
        Ceiling::new().process(&mut audio);
        assert!(audio.iter().flatten().all(|x| x.abs() < 1.0));
        Ceiling::new().process(&mut quiet);
        assert!((level(&quiet) - 0.5).abs() < 1e-3);
    }
}
