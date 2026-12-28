//! Another speed for sound that is still being played by somebody else.
//!
//! What is slower falls behind, so every now and then a piece is left out. What is faster runs out,
//! so every now and then a piece is heard again. Both happen where the music repeats itself, which
//! is hardly ever noticed.

use crate::{Pitch, Shape, Stretch};

type Frame = [f32; 2];

/// Seconds that are remembered.
const MEMORY: f64 = 21.0;
/// Slow sound falls this far behind before a piece is left out.
const FURTHEST: f64 = 12.0;
/// The shortest and the longest piece that is left out or repeated.
const PIECE: [f64; 2] = [2.0, 9.0];
/// What was heard this long before is compared.
const COMPARED: f64 = 3.0;
/// Steps of the comparison in a second.
const STEPS: f64 = 100.0;
/// Seconds in which one place becomes another.
const FADE: f64 = 0.03;
/// Frames that are made at once.
const PORTION: usize = 256;

/// Makes stereo faster, slower, higher or lower while it comes in.
pub struct Pace {
    rate: f64,
    stretch: Stretch,
    speed: f64,
    pitch: Pitch,
    ring: Vec<Frame>,
    /// Loudness of each step, in a ring as long as the other one.
    steps: Vec<f32>,
    /// Frames that came in.
    now: i64,
    /// The next frame that is taken from the ring, while it is on.
    head: Option<i64>,
    /// Share of a frame that is still to be taken.
    rest: f64,
    /// The end of what was heard before a jump.
    tail: Vec<Frame>,
    tail_at: usize,
    /// Frames until it takes over from the sound as it comes in.
    entering: usize,
    input: Vec<Frame>,
}

impl Pace {
    /// Gets all its memory now.
    pub fn new(rate: f32) -> Self {
        let stretch = Stretch::new(2, Shape::live(rate));
        let rate = f64::from(rate);
        let length = ((MEMORY * rate) as usize).next_power_of_two();
        let most = stretch.past(2.0) + stretch.lead(2.0);
        let fade = (FADE * rate) as usize;
        Self {
            rate,
            stretch,
            speed: 1.0,
            pitch: Pitch::default(),
            ring: vec![[0.0; 2]; length],
            steps: vec![0.0; (length as f64 / rate * STEPS) as usize],
            now: 0,
            head: None,
            rest: 0.0,
            tail: vec![[0.0; 2]; fade],
            tail_at: fade,
            entering: 0,
            input: vec![[0.0; 2]; most.max(4 * PORTION)],
        }
    }

    /// Speed from 0.5 to 2, where 1 is as it comes in.
    pub fn set(&mut self, speed: f32, pitch: Pitch) {
        let speed = if speed.is_finite() { speed } else { 1.0 };
        self.speed = f64::from(speed.clamp(0.5, 2.0));
        self.pitch = pitch;
        self.stretch.set_pitch(pitch);
    }

    /// Whether everything comes out as it goes in.
    pub fn is_off(&self) -> bool {
        self.head.is_none() && self.tail_at >= self.tail.len() && !self.is_wanted()
    }

    fn is_wanted(&self) -> bool {
        (self.speed - 1.0).abs() > 0.004 || self.pitch.semitones != 0.0
    }

    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let lefts = left.chunks_mut(PORTION);
        for (left, right) in lefts.zip(right.chunks_mut(PORTION)) {
            self.portion(left, right);
        }
    }

    fn portion(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.iter().zip(&*right) {
            self.remember([*left, *right]);
        }
        let mut made = [[0.0; 2]; PORTION];
        let made = &mut made[..left.len()];
        match (self.is_wanted(), self.head) {
            // At the very beginning there is not enough to start with.
            (true, None) if self.now < self.input.len() as i64 => {}
            (true, None) => {
                let ahead = self.stretch.lead(self.speed) as i64;
                self.start(self.now - ahead - 2 * PORTION as i64);
                self.entering = self.tail.len();
            }
            (false, Some(_)) => {
                self.keep_tail();
                self.head = None;
                self.entering = 0;
            }
            _ => self.mind_the_distance(),
        }
        if self.head.is_some() {
            self.take(made);
        }
        let fade = self.tail.len() as f32;
        for ((out_left, out_right), made) in left.iter_mut().zip(right).zip(made) {
            let live = [*out_left, *out_right];
            let mut frame = if self.head.is_some() { *made } else { live };
            if self.entering > 0 {
                let old = self.entering as f32 / fade;
                frame = mixed(live, frame, old);
                self.entering -= 1;
            }
            if let Some(tail) = self.tail.get(self.tail_at) {
                frame = mixed(*tail, frame, 1.0 - self.tail_at as f32 / fade);
                self.tail_at += 1;
            }
            [*out_left, *out_right] = frame;
        }
    }

    fn remember(&mut self, frame: Frame) {
        let frame = frame.map(|x| if x.is_finite() { x } else { 0.0 });
        let mask = self.ring.len() - 1;
        self.ring[self.now as usize & mask] = frame;
        let step = self.step_of(self.now);
        let is_new = self.now == 0 || self.step_of(self.now - 1) != step;
        let count = self.steps.len() as i64;
        let slot = &mut self.steps[step.rem_euclid(count) as usize];
        if is_new {
            *slot = 0.0;
        }
        *slot += frame[0].abs() + frame[1].abs();
        self.now += 1;
    }

    fn step_of(&self, frame: i64) -> i64 {
        (frame as f64 / self.rate * STEPS).floor() as i64
    }

    fn at(&self, frame: i64) -> Frame {
        let oldest = self.now - self.ring.len() as i64;
        if (oldest.max(0)..self.now).contains(&frame) {
            self.ring[frame as usize & (self.ring.len() - 1)]
        } else {
            [0.0; 2]
        }
    }

    /// Goes on at `place`, of which enough has to be there.
    fn start(&mut self, place: i64) {
        let (past, lead) = (self.stretch.past(self.speed), self.stretch.lead(self.speed));
        for at in 0..past + lead {
            self.input[at] = self.at(place - past as i64 + at as i64);
        }
        let input = self.input[..past + lead].as_flattened();
        self.stretch.start(input, self.speed);
        self.head = Some(place + lead as i64);
        self.rest = 0.0;
    }

    fn take(&mut self, out: &mut [Frame]) {
        let Some(head) = self.head else { return };
        let wanted = out.len() as f64 * self.speed + self.rest;
        let count = (wanted as usize).min(self.input.len());
        self.rest = wanted - count as f64;
        for at in 0..count {
            self.input[at] = self.at(head + at as i64);
        }
        let input = self.input[..count].as_flattened();
        self.stretch.process(input, out.as_flattened_mut());
        self.head = Some(head + count as i64);
    }

    /// Makes what would be heard next, to fade it out.
    fn keep_tail(&mut self) {
        let mut tail = std::mem::take(&mut self.tail);
        for portion in tail.chunks_mut(PORTION) {
            self.take(portion);
        }
        self.tail = tail;
        self.tail_at = 0;
    }

    /// Jumps once it is too far behind, or has caught up.
    fn mind_the_distance(&mut self) {
        let Some(head) = self.head else { return };
        let rate = self.rate;
        let frames = |seconds: f64| (seconds * rate) as i64;
        // Frames of the tail and of the next portion have to be there as well.
        let needed = (2.0 * (self.tail.len() + 2 * PORTION) as f64) as i64;
        let left = self.now - head;
        if self.speed > 1.0 && left < needed {
            let known = head.min(frames(MEMORY - COMPARED - 1.0)) - frames(COMPARED);
            let most = frames(PIECE[1]).min(known);
            if most < frames(PIECE[0]) {
                // Nothing to repeat yet. A short wait is all that helps.
                self.keep_tail();
                self.start(head - self.stretch.lead(self.speed) as i64 - frames(0.4));
                return;
            }
            let jump = self.alike(head, -most, -frames(PIECE[0]));
            self.jump(jump);
        } else if self.speed <= 1.0 && left > frames(FURTHEST) {
            let most = left - needed;
            let jump = self.alike(head, frames(PIECE[0]), most.min(frames(PIECE[1])));
            self.jump(jump);
        } else if self.speed == 1.0 && left > needed + frames(0.5) {
            // Back to where the sound is now.
            self.jump(left - 2 * PORTION as i64);
        }
    }

    fn jump(&mut self, by: i64) {
        let Some(head) = self.head else { return };
        let place = head - self.stretch.lead(self.speed) as i64 + by;
        self.keep_tail();
        self.start(place);
    }

    /// The jump, from `least` to `most`, after which it goes on as if nothing had happened.
    fn alike(&self, head: i64, least: i64, most: i64) -> i64 {
        let step = self.rate / STEPS;
        let place = head - self.stretch.lead(self.speed) as i64;
        let count = (COMPARED * STEPS) as i64;
        let here = self.step_of(place);
        let slots = self.steps.len() as i64;
        let level = |step: i64| self.steps[step.rem_euclid(slots) as usize];
        // Where it gets louder says more than how loud it is.
        let rise = |step: i64| (level(step) - level(step - 1)).max(0.0);
        let score = |jump: i64| {
            let (mut both, mut one, mut other) = (0.0, 1e-6, 1e-6);
            for back in 0..count {
                let (a, b) = (rise(here - back), rise(here + jump - back));
                both += a * b;
                one += a * a;
                other += b * b;
            }
            both / f32::sqrt(one * other)
        };
        let (from, to) = (least as f64 / step, most as f64 / step);
        let longest = from.abs().max(to.abs()) as f32;
        let mut best = (f32::MIN, from.ceil() as i64);
        for jump in from.ceil() as i64..=to.floor() as i64 {
            // Longer pieces are rarer.
            let worth = score(jump) + 0.08 * jump.unsigned_abs() as f32 / longest;
            if worth > best.0 {
                best = (worth, jump);
            }
        }
        let rough = (best.1 as f64 * step) as i64;
        self.refined(place, rough, step as i64).clamp(least, most)
    }

    /// The jump close to `rough` after which the waves fit together.
    fn refined(&self, place: i64, rough: i64, reach: i64) -> i64 {
        const EVERY: usize = 3;
        let length = 2048;
        let mono = |frame: i64| {
            let [left, right] = self.at(frame);
            left + right
        };
        let mut best = (f32::MIN, rough);
        for jump in (rough - reach..=rough + reach).step_by(EVERY) {
            let (mut both, mut other) = (0.0, 1e-6);
            for back in (0..length).step_by(EVERY) {
                let (a, b) = (mono(place - back), mono(place + jump - back));
                both += a * b;
                other += b * b;
            }
            let score = both / f32::sqrt(other);
            if score > best.0 {
                best = (score, jump);
            }
        }
        best.1
    }
}

fn mixed(old: Frame, new: Frame, share: f32) -> Frame {
    [0, 1].map(|side| new[side] + (old[side] - new[side]) * share)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Drums at 120 BPM, louder on the first of four, with a note underneath.
    fn music(seconds: f64) -> Vec<Frame> {
        let beat = f64::from(RATE) * 0.5;
        (0..(seconds * f64::from(RATE)) as usize)
            .map(|at| {
                let since = (at as f64 % beat) as f32 / RATE;
                let first = ((at as f64 / beat) as usize).is_multiple_of(4);
                let hit = (-since * 40.0).exp() * (since * 900.0).sin();
                let note = (at as f32 * std::f32::consts::TAU * 220.0 / RATE).sin();
                [hit * if first { 0.7 } else { 0.35 } + 0.1 * note; 2]
            })
            .collect()
    }

    fn run(pace: &mut Pace, input: &[Frame]) -> Vec<Frame> {
        let mut out = Vec::new();
        for packet in input.chunks(480) {
            let mut left: Vec<f32> = packet.iter().map(|frame| frame[0]).collect();
            let mut right: Vec<f32> = packet.iter().map(|frame| frame[1]).collect();
            pace.process(&mut left, &mut right);
            out.extend(left.into_iter().zip(right).map(|(l, r)| [l, r]));
        }
        out
    }

    /// Frames at which something is hit.
    fn hits(audio: &[Frame]) -> Vec<usize> {
        let level: Vec<f32> = audio
            .chunks(240)
            .map(|part| part.iter().map(|frame| frame[0].abs()).fold(0.0, f32::max))
            .collect();
        let mut hits: Vec<usize> = Vec::new();
        for at in 1..level.len() {
            let is_new = hits.last().is_none_or(|last| at - last > 24);
            if level[at] > 0.22 && level[at] > level[at - 1] * 1.5 && is_new {
                hits.push(at);
            }
        }
        hits.iter().map(|at| at * 240).collect()
    }

    #[test]
    fn nothing_changes_while_it_is_off() {
        let input = music(2.0);
        let mut pace = Pace::new(RATE);
        assert_eq!(run(&mut pace, &input), input);
        assert!(pace.is_off());
    }

    /// Whatever is left out or repeated, the beat goes on.
    #[test]
    fn the_beat_goes_on_through_every_jump() {
        for speed in [0.75, 1.25] {
            let mut pace = Pace::new(RATE);
            pace.set(speed, Pitch::default());
            let out = run(&mut pace, &music(75.0));
            let hits = hits(&out[(12.0 * RATE) as usize..]);
            let beat = 0.5 * RATE / speed;
            let gaps: Vec<f32> = hits
                .windows(2)
                .map(|pair| (pair[1] - pair[0]) as f32 / beat)
                .collect();
            let odd = gaps.iter().filter(|gap| (**gap - 1.0).abs() > 0.06).count();
            assert!(
                odd <= 2,
                "{speed}: {odd} of {} beats are off: {gaps:?}",
                gaps.len()
            );
            assert!(
                (gaps.len() as f32) > 60.0 * RATE / beat,
                "{speed}: {}",
                gaps.len()
            );
        }
    }

    #[test]
    fn it_neither_clicks_nor_falls_silent() {
        let input: Vec<Frame> = (0..(40.0 * RATE) as usize)
            .map(|at| [0.5 * (at as f32 * std::f32::consts::TAU * 200.0 / RATE).sin(); 2])
            .collect();
        let mut pace = Pace::new(RATE);
        let mut out = Vec::new();
        for (part, speed) in input
            .chunks((8.0 * RATE) as usize)
            .zip([1.0, 0.6, 1.5, 0.8, 1.0])
        {
            pace.set(speed, Pitch::default());
            out.extend(run(&mut pace, part));
        }
        let steepest = out
            .windows(2)
            .map(|two| (two[1][0] - two[0][0]).abs())
            .fold(0.0, f32::max);
        assert!(steepest < 0.05, "{steepest}");
        for (at, part) in out.chunks(2400).enumerate().skip(1) {
            let level = part.iter().map(|frame| frame[0].abs()).fold(0.0, f32::max);
            assert!(level > 0.2, "silent at {} s", at as f32 * 0.05);
        }
        assert!(pace.is_off());
        let same = out.iter().zip(&input).rev().take(4800).all(|(a, b)| a == b);
        assert!(same, "it is not back to normal");
    }

    #[test]
    fn a_new_pitch_does_not_fall_behind() {
        let mut pace = Pace::new(RATE);
        let up = Pitch {
            semitones: 12.0,
            keep_formants: false,
        };
        pace.set(1.0, up);
        let input: Vec<Frame> = (0..(20.0 * RATE) as usize)
            .map(|at| [0.5 * (at as f32 * std::f32::consts::TAU * 200.0 / RATE).sin(); 2])
            .collect();
        let out = run(&mut pace, &input);
        let last = &out[out.len() - RATE as usize..];
        let turns = last
            .windows(2)
            .filter(|two| two[0][0] <= 0.0 && two[1][0] > 0.0)
            .count();
        assert!((398..=402).contains(&turns), "{turns}");
        assert!(pace.now - pace.head.unwrap() < 4800);
    }
}
