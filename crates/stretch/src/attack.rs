//! Finds drum hits and other hard attacks in what goes in. Around them the sound is left alone.

use std::{collections::VecDeque, f32::consts::PI};

/// Attacks are looked for in steps of a millisecond, of which this many are remembered.
const STEPS: usize = 64;
/// Steps that are averaged.
const SMOOTH: usize = 4;
/// Steps before an attack it has to stand out from.
const BEFORE: std::ops::Range<usize> = 2..40;
/// Steps that have to follow until an attack is certain.
const AFTER: usize = 8;
/// Steps after an attack in which no other one is looked for.
const PAUSE: usize = 70;
const REMEMBERED: usize = 8;

/// The sound plays at its own speed from this long before an attack to this long after it, in
/// seconds. With speeds further from 1 than `FAR` the jump would be worse than a soft attack.
const EARLY: f64 = 0.006;
const LATE: f64 = 0.03;
pub const FAR: f64 = 0.28;

/// An attack that was not played yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attack {
    /// Frames from the middle of the grain, in the song.
    pub ahead: f64,
    /// Whether it begins with this grain.
    pub is_now: bool,
}

pub struct Attacks {
    rate: f32,
    step: usize,
    // A high-pass filter, because the attack of any drum is bright.
    b: [f32; 3],
    a: [f32; 2],
    memory: [f32; 2],
    sum: f32,
    count: usize,
    /// Power of the last steps, each of them with those after it.
    powers: [f32; STEPS],
    steps: usize,
    pause: usize,
    found: VecDeque<f64>,
}

impl Attacks {
    pub fn new(rate: f32) -> Self {
        let turn = 2.0 * PI * 2500.0 / rate;
        let alpha = turn.sin() / std::f32::consts::SQRT_2;
        let scale = 1.0 / (1.0 + alpha);
        let side = (1.0 + turn.cos()) / 2.0 * scale;
        Self {
            rate,
            step: ((rate / 1000.0) as usize).max(1),
            b: [side, -2.0 * side, side],
            a: [-2.0 * turn.cos() * scale, (1.0 - alpha) * scale],
            memory: [0.0; 2],
            sum: 0.0,
            count: 0,
            powers: [0.0; STEPS],
            steps: 0,
            pause: 0,
            found: VecDeque::with_capacity(REMEMBERED),
        }
    }

    pub fn clear(&mut self) {
        self.memory = [0.0; 2];
        self.sum = 0.0;
        self.count = 0;
        self.powers = [0.0; STEPS];
        self.steps = 0;
        self.pause = 0;
        self.found.clear();
    }

    pub fn push(&mut self, input: &[f32], channels: usize) {
        for frame in input.chunks_exact(channels) {
            let x = frame.iter().sum::<f32>() / channels as f32;
            let y = self.b[0] * x + self.memory[0];
            self.memory[0] = self.b[1] * x - self.a[0] * y + self.memory[1];
            self.memory[1] = self.b[2] * x - self.a[1] * y;
            self.sum += y * y + 0.02 * x * x;
            self.count += 1;
            if self.count == self.step {
                self.take_step();
            }
        }
        if !self.memory[0].is_finite() || !self.memory[1].is_finite() {
            self.memory = [0.0; 2];
        }
    }

    fn take_step(&mut self) {
        let power = std::mem::take(&mut self.sum);
        self.count = 0;
        let now = self.steps;
        self.steps += 1;
        self.powers[now % STEPS] = 0.0;
        for back in 0..SMOOTH.min(now + 1) {
            self.powers[(now - back) % STEPS] += power;
        }
        self.pause = self.pause.saturating_sub(1);
        if self.pause > 0 || now < SMOOTH + AFTER {
            return;
        }
        let at = now + 1 - SMOOTH - AFTER;
        // Before the start there was silence.
        let level = |step: Option<usize>| step.map_or(0.0, |step| self.powers[step % STEPS]) + 1e-7;
        let before =
            BEFORE.map(|back| level(at.checked_sub(back))).sum::<f32>() / BEFORE.len() as f32;
        let is_sudden = level(Some(at)) > 2.0 * level(at.checked_sub(SMOOTH));
        if is_sudden && level(Some(at + 3)) > 4.0 * before {
            let rise = |step: usize| level(Some(step)) - level(step.checked_sub(1));
            let steepest = (at.saturating_sub(1)..at + AFTER)
                .max_by(|a, b| rise(*a).total_cmp(&rise(*b)))
                .unwrap_or(at);
            if self.found.len() == REMEMBERED {
                self.found.pop_front();
            }
            self.found.push_back(((steepest + 1) * self.step) as f64);
            self.pause = PAUSE;
        }
    }

    /// Where to cut a grain that belongs at `middle` while the song plays at `speed`, and the attack
    /// that is in it or comes next. The next grain follows `hop` frames later.
    pub fn hold(&self, middle: f64, speed: f64, hop: f64) -> (f64, Option<Attack>) {
        if (speed - 1.0).abs() > FAR {
            return (middle, None);
        }
        let (early, late) = (
            EARLY * f64::from(self.rate) + hop,
            LATE * f64::from(self.rate),
        );
        let away = |time: &f64| (middle - time) / speed;
        let Some(time) = self.found.iter().find(|time| away(time) <= late) else {
            return (middle, None);
        };
        let away = away(time);
        let at = if away < -early { middle } else { time + away };
        let attack = Attack {
            ahead: time - at,
            is_now: away > -hop / 2.0,
        };
        (at, (away <= hop / 2.0).then_some(attack))
    }

    /// The furthest that [`Self::hold`] looks ahead of `middle`, in frames.
    pub fn reach(rate: f32) -> usize {
        (LATE * FAR * f64::from(rate)).ceil() as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_hits_in_a_steady_tone() {
        let mut attacks = Attacks::new(48_000.0);
        let hits = [9600usize, 24_000, 38_400];
        let sound: Vec<f32> = (0..48_000)
            .map(|n| {
                let tone = (n as f32 * 0.05).sin() * 0.2;
                let hit = hits
                    .iter()
                    .filter(|at| (**at..**at + 960).contains(&n))
                    .count();
                tone + hit as f32 * if n % 6 < 3 { 0.5 } else { -0.5 }
            })
            .collect();
        for piece in sound.chunks(128) {
            attacks.push(piece, 1);
        }
        let found: Vec<f64> = attacks
            .found
            .iter()
            .copied()
            .filter(|at| *at > 1000.0)
            .collect();
        assert_eq!(found.len(), 3, "{found:?}");
        for (found, hit) in found.iter().zip(hits) {
            assert!((found - hit as f64).abs() < 150.0, "{found} {hit}");
        }
        // Slower than it was, but the attack itself stays on its place.
        let now = Attack {
            ahead: 0.0,
            is_now: true,
        };
        assert_eq!(attacks.hold(found[1], 0.9, 768.0), (found[1], Some(now)));
        let (at, attack) = attacks.hold(found[1] + 900.0, 0.9, 768.0);
        assert!((at - found[1] - 1000.0).abs() < 1e-6 && attack.is_none());
        let (at, attack) = attacks.hold(found[1] - 900.0, 0.9, 768.0);
        assert!((at - found[1] + 1000.0).abs() < 1e-6);
        assert!(attack.is_some_and(|attack| (attack.ahead - 1000.0).abs() < 1e-6 && !attack.is_now));
        let last = found[2] + 9000.0;
        assert_eq!(attacks.hold(last, 0.9, 768.0), (last, None));
    }
}
