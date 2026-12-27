//! Slower or faster speech, live.
//!
//! Time cannot really be stretched while it passes. Slow speech falls behind and catches up by
//! leaving out the pauses. Fast speech waits for the start of a phrase to pile up, and plays it
//! at once. The pieces are joined where the waves look alike (WSOLA), so the pitch stays.

use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::dot;

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "tempo",
    name: "Speed",
    about: "Makes you talk slower or faster. You end up to a few seconds late, and catch up when you pause.",
    group: "Movement",
    params: &[
        ParamSpec::new("speed", "Speed", (0.5, 2.0), 0.7, 0.05, "x").log(),
        ParamSpec::new("wait", "Longest delay", (0.5, LONGEST_S), 3.0, 0.1, "s"),
    ],
};

const LONGEST_S: f32 = 4.0;
/// Delay while there is nothing to make up for. The start of a phrase is noticed within it.
const NEAREST_S: f32 = 0.025;
/// How often to look whether the playback is where it should be.
const LOOK_S: f32 = 0.020;
const FADE_S: f32 = 0.008;
/// Length of the pieces that are compared, and how far around the ideal place.
const LIKENESS_S: f32 = 0.012;
const SEARCH_S: f32 = 0.0075;
/// The first search only sees every so many samples.
const COARSE: usize = 4;
/// Loudness is measured in steps of this length.
const FRAME_S: f32 = 0.005;
const FRAMES: usize = 2048;
/// A pause lasts at least this long before the rest of it is left out.
const REST_S: f32 = 0.11;
/// Quiet kept in front of a word, for soft beginnings.
const LEAD_S: f32 = 0.04;
/// Silence that ends a phrase.
const PHRASE_END_S: f32 = 0.2;
/// Fast speech waits just enough to finish a phrase of this length together with the speaker.
const PHRASE_S: f32 = 3.0;
const SHORTEST_WAIT_S: f32 = 0.25;
/// A consonant is never repeated or left out, unless it was put off this many times in a row.
const PATIENCE: usize = 3;

struct Tempo {
    sample_rate: f32,
    input: Vec<f32>,
    /// Samples received so far.
    now: i64,
    loudness: Loudness,
    speed: f32,
    longest: f32,

    /// The sample to be played next.
    head: i64,
    /// Where a piece that is still fading out goes on, and for how long.
    leaving: i64,
    fade_left: usize,
    /// Where the playback would be at exactly the right speed.
    ideal: f64,
    until_look: usize,
    /// How long the playback has been in a pause.
    rested: usize,
    put_off: usize,
    /// While fast speech waits: where it goes on.
    held: Option<i64>,
    gain: f32,

    template: Vec<f32>,
    region: Vec<f32>,
    coarse_template: Vec<f32>,
    coarse_region: Vec<f32>,
    size: Sizes,
}

/// The constants above, in samples.
struct Sizes {
    nearest: i64,
    look: usize,
    fade: usize,
    likeness: usize,
    search: usize,
    rest: usize,
    lead: i64,
    phrase_end: i64,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    let rate = context.sample_rate;
    let samples = |seconds: f32| (seconds * rate).round() as usize;
    // Both levels of the search work on whole groups of eight.
    let likeness = samples(LIKENESS_S).next_multiple_of(8 * COARSE);
    let search = samples(SEARCH_S).next_multiple_of(COARSE);
    let region = likeness + 2 * search;
    Box::new(Tempo {
        sample_rate: rate,
        input: vec![0.0; samples(LONGEST_S + 0.5).next_power_of_two()],
        now: 0,
        loudness: Loudness::new(samples(FRAME_S)),
        speed: 1.0,
        longest: 0.0,
        head: 0,
        leaving: 0,
        fade_left: 0,
        ideal: 0.0,
        until_look: 0,
        rested: 0,
        put_off: 0,
        held: None,
        gain: 1.0,
        template: vec![0.0; likeness],
        region: vec![0.0; region],
        coarse_template: vec![0.0; likeness / COARSE],
        coarse_region: vec![0.0; region / COARSE],
        size: Sizes {
            nearest: samples(NEAREST_S) as i64,
            look: samples(LOOK_S),
            fade: samples(FADE_S),
            likeness,
            search,
            rest: samples(REST_S),
            lead: samples(LEAD_S) as i64,
            phrase_end: samples(PHRASE_END_S) as i64,
        },
    })
}

impl Effect for Tempo {
    fn configure(&mut self, params: &[f32]) {
        let &[speed, wait] = params else { return };
        self.speed = speed;
        self.longest = wait * self.sample_rate;
    }

    fn process(&mut self, block: &mut [f32]) {
        let mask = self.input.len() - 1;
        let step = 1.0 / self.size.fade as f32;
        for x in block {
            self.input[self.now as usize & mask] = *x;
            self.now += 1;
            self.loudness.push(*x);
            if self.until_look == 0 {
                self.until_look = self.look();
            }
            self.until_look -= 1;
            *x = self.play() * self.gain;
            let open = if self.held.is_some() { -step } else { step };
            self.gain = (self.gain + open).clamp(0.0, 1.0);
        }
    }

    fn reset(&mut self) {
        // What is left in `input` is never read again, because playback starts at its new zero.
        self.now = 0;
        self.loudness.reset();
        self.go_to(-self.size.nearest);
        self.fade_left = 0;
        self.until_look = 0;
        self.rested = 0;
        self.put_off = 0;
        self.held = None;
        self.gain = 1.0;
    }

    fn latency(&self) -> usize {
        self.size.nearest as usize
    }
}

impl Tempo {
    fn at(&self, position: i64) -> f32 {
        if (0..self.now).contains(&position) {
            self.input[position as usize & (self.input.len() - 1)]
        } else {
            0.0
        }
    }

    fn play(&mut self) -> f32 {
        let mut y = self.at(self.head);
        self.head += 1;
        if self.fade_left > 0 {
            let old = self.fade_left as f32 / self.size.fade as f32;
            y += (self.at(self.leaving) - y) * old;
            self.leaving += 1;
            self.fade_left -= 1;
        }
        y
    }

    /// Goes on from `position` with a crossfade.
    fn go_to(&mut self, position: i64) {
        self.splice(position);
        self.ideal = position as f64;
    }

    fn splice(&mut self, position: i64) {
        self.leaving = self.head;
        self.fade_left = self.size.fade;
        self.head = position;
        self.put_off = 0;
    }

    fn lag(&self) -> i64 {
        self.now - self.head
    }

    fn is_fast(&self) -> bool {
        self.speed > 1.01
    }

    /// How much fast speech piles up before it plays.
    fn wanted_wait(&self) -> f32 {
        let wait = PHRASE_S * (1.0 - 1.0 / self.speed);
        (wait.max(SHORTEST_WAIT_S) * self.sample_rate).min(self.longest)
    }

    fn phrase_ended(&self) -> bool {
        self.loudness.quiet_for() >= self.size.phrase_end
    }

    fn hold(&mut self) {
        self.held = Some(self.head);
    }

    /// Decides what comes next, and returns after how many samples to look again.
    fn look(&mut self) -> usize {
        if let Some(position) = self.held {
            let waited = (self.now - position) as f32;
            if !self.is_fast() || waited >= self.wanted_wait() || self.phrase_ended() {
                self.held = None;
                self.go_to(position);
                self.fade_left = 0;
                self.gain = 0.0;
            }
            return self.size.look;
        }
        if self.loudness.is_quiet(self.head) {
            // Fast speech has to be stopped before its first sound is out.
            let next = if self.is_fast() { self.size.look / 4 } else { self.size.look };
            self.pause(next);
            next
        } else {
            self.rested = 0;
            self.talk();
            self.size.look
        }
    }

    fn pause(&mut self, length: usize) {
        self.rested += length;
        self.ideal = self.head as f64;
        let next_word = self.loudness.next_sound(self.head);
        if self.is_fast() && next_word.is_some() && !self.phrase_ended() {
            let nearly_through = 0.35 * self.wanted_wait();
            if (self.lag() as f32) < nearly_through {
                return self.hold();
            }
        }
        if self.rested < self.size.rest {
            return;
        }
        let live = self.now - self.size.nearest;
        let target = next_word.map_or(live, |word| (word - self.size.lead).min(live));
        if target > self.head + self.size.look as i64 {
            self.go_to(target);
        }
    }

    fn talk(&mut self) {
        self.ideal += f64::from(self.pace()) * self.size.look as f64;
        // What has not been said yet cannot be played.
        let newest = self.now - (self.size.likeness + self.size.search) as i64;
        if self.is_fast() && self.ideal > newest as f64 {
            return self.hold();
        }
        let ideal = (self.ideal as i64).min(newest);
        if (ideal - self.head).unsigned_abs() as usize <= self.size.search {
            return;
        }
        let (from, to) = (ideal.min(self.head), ideal.max(self.head));
        let to = to + self.size.fade as i64;
        if self.put_off < PATIENCE && self.loudness.has_attack(from, to) {
            self.put_off += 1;
            return;
        }
        let position = self.find_alike(ideal);
        self.splice(position);
    }

    /// The speed for the next moment. Slow speech gets back to normal near the longest delay.
    fn pace(&self) -> f32 {
        if self.speed >= 1.0 {
            return self.speed;
        }
        let room = (self.longest - self.lag() as f32) / (0.25 * self.longest);
        1.0 + (self.speed - 1.0) * room.clamp(0.0, 1.0)
    }

    /// The place around `ideal` where the wave goes on most like it does now.
    fn find_alike(&mut self, ideal: i64) -> i64 {
        let first = ideal - self.size.search as i64;
        for i in 0..self.template.len() {
            self.template[i] = self.at(self.head + i as i64);
        }
        for i in 0..self.region.len() {
            self.region[i] = self.at(first + i as i64);
        }
        thin_out(&self.template, &mut self.coarse_template);
        thin_out(&self.region, &mut self.coarse_region);
        let last = 2 * self.size.search / COARSE;
        let rough = COARSE * most_alike(&self.coarse_template, &self.coarse_region, 0, last);
        let (from, to) = (rough.saturating_sub(COARSE), rough + COARSE);
        let best = most_alike(&self.template, &self.region, from, to.min(2 * self.size.search));
        first + best as i64
    }
}

fn thin_out(from: &[f32], to: &mut [f32]) {
    for (group, y) in from.as_chunks::<COARSE>().0.iter().zip(to) {
        *y = group.iter().sum();
    }
}

/// The offset into `region`, from `first` to `last`, with the best normalized correlation.
fn most_alike(template: &[f32], region: &[f32], first: usize, last: usize) -> usize {
    let mut best = (f32::NEG_INFINITY, first);
    for offset in first..=last {
        let candidate = &region[offset..offset + template.len()];
        let likeness = dot(template, candidate) / (dot(candidate, candidate) + 1e-9).sqrt();
        if likeness > best.0 {
            best = (likeness, offset);
        }
    }
    best.1
}

#[derive(Clone, Copy, Default)]
struct Frame {
    level: f32,
    loud: bool,
    attack: bool,
}

/// Knows where in the recent input somebody spoke.
struct Loudness {
    length: usize,
    frames: Vec<Frame>,
    /// Frames measured so far.
    count: i64,
    sum: f32,
    filled: usize,
    /// Level of the background noise.
    floor: f32,
    quiet_frames: i64,
}

impl Loudness {
    const FLOOR: f32 = 0.001;

    fn new(length: usize) -> Self {
        Self {
            length,
            frames: vec![Frame::default(); FRAMES],
            count: 0,
            sum: 0.0,
            filled: 0,
            floor: Self::FLOOR,
            quiet_frames: 0,
        }
    }

    fn reset(&mut self) {
        self.count = 0;
        self.sum = 0.0;
        self.filled = 0;
        self.floor = Self::FLOOR;
        self.quiet_frames = 0;
    }

    fn push(&mut self, x: f32) {
        self.sum += x * x;
        self.filled += 1;
        if self.filled < self.length {
            return;
        }
        let level = (self.sum / self.length as f32).sqrt();
        (self.sum, self.filled) = (0.0, 0);
        // Falls at once and rises by 3 dB per second, so words hardly lift it.
        self.floor = if level < self.floor {
            self.floor + (level - self.floor) * 0.3
        } else {
            (self.floor * 1.0018 + 1e-8).min(0.01)
        };
        let loud = level > (3.0 * self.floor).max(0.0012);
        let before = self.frame(self.count - 1).level.max(self.frame(self.count - 2).level);
        self.quiet_frames = if loud { 0 } else { self.quiet_frames + 1 };
        self.frames[self.count as usize % FRAMES] =
            Frame { level, loud, attack: loud && level > 3.0 * before };
        self.count += 1;
    }

    fn frame(&self, index: i64) -> Frame {
        if (0..self.count).contains(&index) {
            self.frames[index as usize % FRAMES]
        } else {
            Frame::default()
        }
    }

    fn frame_at(&self, position: i64) -> i64 {
        position.div_euclid(self.length as i64)
    }

    fn is_quiet(&self, position: i64) -> bool {
        !self.frame(self.frame_at(position)).loud
    }

    /// How long it has been quiet up to now.
    fn quiet_for(&self) -> i64 {
        self.quiet_frames * self.length as i64
    }

    fn next_sound(&self, from: i64) -> Option<i64> {
        let next = (self.frame_at(from)..self.count).find(|&index| self.frame(index).loud)?;
        Some(next * self.length as i64)
    }

    fn has_attack(&self, from: i64, to: i64) -> bool {
        (self.frame_at(from)..=self.frame_at(to)).any(|index| self.frame(index).attack)
    }
}
