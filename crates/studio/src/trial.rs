//! Plays a recording with an edit that is still being made. Nothing is rendered beforehand, so every
//! change is heard while it plays, however long the recording is.

use crate::{
    media::Pcm,
    mixer::{Effects, Guard},
    Frame, RATE,
};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU64, Ordering::*},
        Arc, Mutex, PoisonError,
    },
};
use yapdeck_dsp::{tail_seconds, ClipEdit, EffectConfig, Filter, Shape as Pass};
use yapdeck_engine::Stream;
use yapdeck_stretch::{Pitch, Shape as Grain, Stretch};

const BLOCK: usize = 512;
/// Blends the old edit into the new one where it cannot simply go on.
const BLEND: usize = 960;
/// Changes are heard this much later.
const AHEAD: f32 = 0.12;
/// Effects hear this many frames from before the place where they come in, so that a room is not
/// empty at first.
const WARM: usize = 14_400;
/// Takes the click out of the place where it starts over.
const EDGE: f64 = 96.0;
const SILENCE: f32 = 4e-4;
/// Longest echo after the end, in seconds.
const LONGEST_TAIL: f32 = 12.0;
/// The stretcher goes this far on its own, in semitones. Beyond that it is read faster or slower.
const OCTAVE: f32 = 12.0;
/// Blocks whose place is remembered. More than are ever made ahead of time.
const REMEMBERED: usize = 256;

/// The edit as it is right now, shared between the window and whoever plays it.
pub struct Trial {
    pcm: Arc<Pcm>,
    /// And whether it starts over at the end.
    edit: Mutex<(ClipEdit, bool)>,
    changes: AtomicU64,
}

impl Trial {
    pub fn new(pcm: Arc<Pcm>, edit: ClipEdit, looped: bool) -> Self {
        Self {
            pcm,
            edit: Mutex::new((edit, looped)),
            changes: AtomicU64::new(1),
        }
    }

    pub fn change(&self, edit: ClipEdit, looped: bool) {
        *self.edit.lock().unwrap_or_else(PoisonError::into_inner) = (edit, looped);
        self.changes.fetch_add(1, Release);
    }

    fn edit(&self) -> (ClipEdit, bool) {
        let edit = self.edit.lock();
        edit.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Everything about an edit except for its effects. Moments are frames of the recording, counted in
/// the direction in which it is played: backwards they are negative.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    from: f64,
    to: f64,
    back: bool,
    looped: bool,
    speed: f64,
    semitones: f32,
    /// Frames of the result.
    fades: [f64; 2],
}

impl Shape {
    fn new(edit: &ClipEdit, looped: bool, length: i64) -> Self {
        let length = length as f64;
        let moment = |seconds: f32| (f64::from(seconds.max(0.0)) * RATE).round().min(length);
        let fine = |value: f32, usual: f32| if value.is_finite() { value } else { usual };
        let from = moment(fine(edit.start, 0.0));
        let to = edit.end.map_or(length, |end| moment(fine(end, 0.0)));
        let to = to.max(from);
        let (from, to) = if edit.reverse {
            (-to, -from)
        } else {
            (from, to)
        };
        let fade = |seconds: f32| f64::from(fine(seconds, 0.0).max(0.0)) * RATE;
        Self {
            from,
            to,
            back: edit.reverse,
            // Less than this would only be a buzz.
            looped: looped && to - from > 0.05 * RATE,
            speed: f64::from(fine(edit.speed, 1.0).clamp(0.1, 10.0)),
            semitones: fine(edit.pitch, 0.0).clamp(-36.0, 36.0),
            fades: [fade(edit.fade_in), fade(edit.fade_out)],
        }
    }

    /// Whether the recording is played as it is.
    fn is_plain(&self) -> bool {
        (self.speed - 1.0).abs() < 1e-3 && self.semitones.abs() < 1e-3
    }

    /// What the stretcher does of the pitch, and how fast it is read for the rest.
    fn pitch(&self) -> (f32, f64) {
        let own = self.semitones.clamp(-OCTAVE, OCTAVE);
        (own, 2f64.powf(f64::from(self.semitones - own) / 12.0))
    }

    /// The same moment, before it went around.
    fn inside(&self, at: f64) -> f64 {
        if self.looped && at >= self.to {
            self.from + (at - self.from) % (self.to - self.from)
        } else {
            at
        }
    }

    /// Seconds of the recording.
    fn seconds(&self, at: f64) -> f64 {
        let at = self.inside(at).clamp(self.from, self.to);
        (if self.back { -at } else { at }) / RATE
    }

    /// The other way round.
    fn moment(&self, seconds: f64) -> f64 {
        let at = (seconds * RATE).round();
        let at = if self.back { -at } else { at };
        if at < self.from || at >= self.to {
            self.from
        } else {
            at
        }
    }

    fn level(&self, at: f64) -> f32 {
        let at = self.inside(at);
        let (inside, left) = ((at - self.from) / self.speed, (self.to - at) / self.speed);
        if inside < 0.0 || left <= 0.0 {
            return 0.0;
        }
        let part = |frames: f64, fade: f64| {
            let t = if fade >= 1.0 {
                (frames / fade).min(1.0) as f32
            } else {
                1.0
            };
            t * t * (3.0 - 2.0 * t)
        };
        let level = part(inside, self.fades[0]) * part(left, self.fades[1]);
        if self.looped {
            level * (inside.min(left) / EDGE).min(1.0) as f32
        } else {
            level
        }
    }

    /// Reads what is played from a moment on. Outside of the edit is silence.
    fn read(&self, pcm: &Pcm, at: i64, mut out: &mut [Frame]) {
        let (from, to) = (self.from as i64, self.to as i64);
        let mut at = at;
        while !out.is_empty() {
            let place = self.inside(at as f64) as i64;
            let room = if at < from {
                from - at
            } else if place < to {
                to - place
            } else {
                i64::MAX
            };
            let count = (out.len() as i64).min(room);
            let (part, rest) = out.split_at_mut(count as usize);
            if at < from || place >= to {
                part.fill([0.0; 2]);
            } else if self.back {
                pcm.read(-place - count, part);
                part.reverse();
            } else {
                pcm.read(place, part);
            }
            at += count;
            out = rest;
        }
    }
}

/// Whether the same chain can go on with other settings.
fn is_same_chain(old: &[EffectConfig], new: &[EffectConfig]) -> bool {
    let same = |(old, new): (&EffectConfig, &EffectConfig)| {
        old.kind == new.kind
            && old.enabled == new.enabled
            && old.params.keys().eq(new.params.keys())
    };
    old.len() == new.len() && old.iter().zip(new).all(same)
}

/// The recording with one edit, from one place on.
struct Voice {
    pcm: Arc<Pcm>,
    shape: Shape,
    stretch: Option<Box<Stretch>>,
    /// Speeds that were asked for but are not heard yet, and for how many frames.
    coming: VecDeque<(usize, f64)>,
    /// What the stretcher gets next, and the part of a frame that it is owed.
    fed: f64,
    owed: f64,
    /// What goes into the effects next.
    at: f64,
    effects: Effects,
    tail: f64,
    input: Vec<Frame>,
    scratch: Vec<Frame>,
}

impl Voice {
    fn new(pcm: Arc<Pcm>, shape: Shape, effects: &[EffectConfig], at: f64) -> Self {
        let effects = Effects::new(effects);
        let is_used = effects.is_used();
        let mut voice = Self {
            pcm,
            shape,
            stretch: None,
            coming: VecDeque::new(),
            fed: 0.0,
            owed: 0.0,
            at,
            tail: 0.0,
            effects,
            input: Vec::new(),
            scratch: Vec::new(),
        };
        voice.measure();
        let warm = if is_used && at > shape.from {
            let before = ((at - shape.from) / shape.speed) as usize;
            before.min(WARM)
        } else {
            0
        };
        voice.begin((at - warm as f64 * shape.speed).max(shape.from));
        let mut left = warm + voice.effects.latency;
        let mut lost = Vec::new();
        while left > 0 && is_used {
            let count = left.min(BLOCK);
            voice.render(count, &mut lost, None);
            left -= count;
        }
        voice
    }

    fn measure(&mut self) {
        let tail = tail_seconds(&self.effects.config).min(LONGEST_TAIL);
        self.tail = if self.effects.is_used() {
            f64::from(tail) * RATE
        } else {
            0.0
        };
    }

    fn begin(&mut self, at: f64) {
        self.at = at.round();
        if self.shape.is_plain() {
            return;
        }
        let mut stretch = Box::new(Stretch::new(2, Grain::live(RATE as f32)));
        let (semitones, step) = self.shape.pitch();
        stretch.set_pitch(Pitch {
            semitones,
            keep_formants: false,
        });
        let speed = self.shape.speed / step;
        let (past, lead) = (stretch.past(speed), stretch.lead(speed));
        self.fed = self.at - past as f64 * step;
        self.fetch(past + lead, step);
        stretch.start(self.input.as_flattened(), speed);
        self.coming.clear();
        self.coming
            .push_back((stretch.latency().1, self.shape.speed));
        self.owed = 0.0;
        self.stretch = Some(stretch);
    }

    /// Leaves the next frames for the stretcher in `input`.
    fn fetch(&mut self, count: usize, step: f64) {
        self.input.resize(count, [0.0; 2]);
        let first = self.fed.floor();
        if step == 1.0 && first == self.fed {
            self.shape.read(&self.pcm, first as i64, &mut self.input);
        } else {
            let whole = (count as f64 * step).ceil() as usize + 5;
            self.scratch.resize(whole, [0.0; 2]);
            self.shape
                .read(&self.pcm, first as i64 - 2, &mut self.scratch);
            let scratch = &self.scratch;
            let value = |x: f64, side: usize| {
                let n = x.floor() as usize;
                let t = (x - n as f64) as f32;
                let [a, b, c, d] = [0, 1, 2, 3].map(|k| scratch[(n + k).min(whole - 1)][side]);
                let (p, q, r) = (
                    c - a,
                    2.0 * a - 5.0 * b + 4.0 * c - d,
                    3.0 * (b - c) + d - a,
                );
                b + 0.5 * t * (p + t * (q + t * r))
            };
            // Read faster, two places are taken together, which softens what would be too high.
            let half = if step > 1.0 { step / 4.0 } else { 0.0 };
            for (n, frame) in self.input.iter_mut().enumerate() {
                let x = self.fed - first + 1.0 + n as f64 * step;
                *frame = [0, 1].map(|side| {
                    if half > 0.0 {
                        (value(x - half, side) + value(x + half, side)) / 2.0
                    } else {
                        value(x, side)
                    }
                });
            }
        }
        self.fed += count as f64 * step;
    }

    /// The moment that is heard next.
    fn heard(&self) -> f64 {
        self.at - self.effects.latency as f64 * self.shape.speed
    }

    /// Leaves the next `count` frames in `out`.
    fn render(&mut self, count: usize, out: &mut Vec<Frame>, evener: Option<&mut Evener>) {
        out.resize(count, [0.0; 2]);
        let begins = self.at;
        if let Some(mut stretch) = self.stretch.take() {
            let step = self.shape.pitch().1;
            let wanted = count as f64 * self.shape.speed / step + self.owed;
            self.owed = wanted.fract();
            self.fetch(wanted as usize, step);
            stretch.process(self.input.as_flattened(), out.as_flattened_mut());
            self.stretch = Some(stretch);
            self.coming.push_back((count, self.shape.speed));
            let mut left = count;
            while let Some((frames, speed)) = self.coming.front_mut() {
                let part = left.min(*frames);
                self.at += part as f64 * *speed;
                *frames -= part;
                left -= part;
                if *frames > 0 {
                    break;
                }
                self.coming.pop_front();
            }
        } else {
            self.shape.read(&self.pcm, begins as i64, out);
            self.at += count as f64;
        }
        let way = (self.at - begins) / count as f64;
        for (n, frame) in out.iter_mut().enumerate() {
            let level = self.shape.level(begins + n as f64 * way);
            *frame = frame.map(|sample| sample * level);
        }
        if let Some(evener) = evener {
            evener.before(out);
            self.effects.process(out);
            evener.after(out);
        } else {
            self.effects.process(out);
        }
    }

    /// Goes on with another edit. False if that takes another voice.
    fn adopt(&mut self, shape: Shape, effects: &[EffectConfig]) -> bool {
        let is_other = shape.back != self.shape.back
            || shape.is_plain() != self.shape.is_plain()
            || !is_same_chain(&self.effects.config, effects);
        if is_other {
            return false;
        }
        let at = self.shape.inside(self.at);
        let lag = self.effects.latency as f64 * shape.speed;
        let is_out = at < shape.from - lag || (at >= shape.to && self.at < self.shape.to);
        if is_out || (shape.looped && at >= shape.to) {
            return false;
        }
        self.fed -= self.at - at;
        self.at = at;
        self.shape = shape;
        let semitones = shape.pitch().0;
        if let Some(stretch) = &mut self.stretch {
            stretch.set_pitch(Pitch {
                semitones,
                keep_formants: false,
            });
        }
        self.effects.adopt(effects);
        self.measure();
        true
    }

    /// Frames since the end, if it is over.
    fn after(&self) -> Option<f64> {
        let after = (self.heard() - self.shape.to) / self.shape.speed;
        (after >= 0.0 && !self.shape.looped).then_some(after)
    }
}

/// Saving an edit makes it as loud as other sounds are, so it is tried like that too: whatever the
/// effects do to the level is made up for.
struct Evener {
    /// The bass counts less than it does on paper.
    ears: [Filter; 2],
    before: f32,
    after: f32,
    /// What was heard lately, before and after the effects, and for how many frames.
    sums: [f32; 2],
    heard: f32,
    gain: f32,
}

impl Evener {
    /// Frames that count.
    const MEMORY: f32 = 3.0 * RATE as f32;
    /// Frames until it is trusted.
    const LEAST: f32 = 0.06 * RATE as f32;
    /// Frames in which most of a change is made.
    const PACE: f32 = 0.12 * RATE as f32;

    fn new() -> Self {
        Self {
            ears: [Filter::new(Pass::HighPass, RATE as f32, 110.0, 0.7, 0.0); 2],
            before: 0.0,
            after: 0.0,
            sums: [0.0; 2],
            heard: 0.0,
            gain: 1.0,
        }
    }

    fn power(&mut self, ear: usize, audio: &[Frame]) -> f32 {
        let ear = &mut self.ears[ear];
        let power = audio.iter().map(|frame| {
            let x = ear.next((frame[0] + frame[1]) / 2.0);
            x * x
        });
        power.sum()
    }

    fn before(&mut self, audio: &[Frame]) {
        self.before = self.power(0, audio);
    }

    fn after(&mut self, audio: &[Frame]) {
        self.after = self.power(1, audio);
    }

    /// Something was changed: what is heard from now on is what counts.
    fn forget(&mut self) {
        self.sums = self.sums.map(|sum| sum * 0.1);
        self.heard *= 0.1;
    }

    fn process(&mut self, audio: &mut [Frame]) {
        let count = audio.len() as f32;
        if self.before > 1e-7 * count {
            let keep = (-count / Self::MEMORY).exp();
            self.sums[0] = self.sums[0] * keep + self.before;
            self.sums[1] = self.sums[1] * keep + self.after;
            self.heard = self.heard * keep + count;
        }
        let from = self.gain;
        if self.heard > Self::LEAST {
            let goal = (self.sums[0] / self.sums[1].max(1e-9)).sqrt();
            let goal = goal.clamp(0.2, 4.0);
            self.gain += (goal - self.gain) * (1.0 - (-count / Self::PACE).exp());
        }
        let step = (self.gain - from) / count;
        for (n, frame) in audio.iter_mut().enumerate() {
            let gain = from + step * (n + 1) as f32;
            *frame = frame.map(|sample| sample * gain);
        }
    }
}

/// Plays a [`Trial`]. Its position is a moment of the recording, not of what comes out.
pub struct Tryout {
    trial: Arc<Trial>,
    seen: u64,
    voice: Voice,
    /// The edit before the last change, on its way out.
    leaving: Option<(Voice, usize)>,
    evener: Option<Evener>,
    guard: Guard,
    quiet: usize,
    /// Frames made since the start or the last jump, and the second where that was.
    made: u64,
    base: f32,
    /// Which moment was made when.
    places: VecDeque<(u64, f64, Shape)>,
    block: Vec<Frame>,
    old: Vec<Frame>,
}

impl Tryout {
    /// `even` makes up for what the effects do to the loudness.
    pub fn new(trial: Arc<Trial>, even: bool) -> Self {
        let seen = trial.changes.load(Acquire);
        let (edit, looped) = trial.edit();
        let shape = Shape::new(&edit, looped, trial.pcm.frames());
        let voice = Voice::new(trial.pcm.clone(), shape, &edit.effects, shape.from);
        Self {
            trial,
            seen,
            voice,
            leaving: None,
            evener: even.then(Evener::new),
            guard: Guard::default(),
            quiet: 0,
            made: 0,
            base: 0.0,
            places: VecDeque::new(),
            block: Vec::new(),
            old: Vec::new(),
        }
    }

    fn follow(&mut self) {
        let now = self.trial.changes.load(Acquire);
        // One after the other: two that leave at once would be cut off.
        if now == self.seen || self.leaving.is_some() {
            return;
        }
        self.seen = now;
        let (edit, looped) = self.trial.edit();
        let shape = Shape::new(&edit, looped, self.trial.pcm.frames());
        if self.voice.shape == shape && self.voice.effects.config == edit.effects {
            return;
        }
        if let Some(evener) = &mut self.evener {
            evener.forget();
        }
        if self.voice.adopt(shape, &edit.effects) {
            return;
        }
        let old = &self.voice.shape;
        let at = old.inside(self.voice.heard().max(old.from));
        let at = if shape.back == old.back { at } else { -at };
        let at = match () {
            () if at < shape.from => shape.from,
            () if at < shape.to => at,
            () if shape.looped => shape.from,
            () => shape.to,
        };
        let fresh = Voice::new(self.trial.pcm.clone(), shape, &edit.effects, at);
        let old = std::mem::replace(&mut self.voice, fresh);
        self.leaving = Some((old, 0));
    }

    fn is_over(&self) -> bool {
        let quiet = self.quiet as f64 > 0.25 * RATE;
        let after = self.voice.after();
        after.is_some_and(|after| after >= self.voice.tail || quiet)
    }
}

impl Stream for Tryout {
    fn next(&mut self, out: &mut Vec<f32>) -> bool {
        self.follow();
        if self.is_over() {
            return false;
        }
        self.places
            .push_back((self.made, self.voice.heard(), self.voice.shape));
        if self.places.len() > REMEMBERED {
            self.places.pop_front();
        }
        self.voice
            .render(BLOCK, &mut self.block, self.evener.as_mut());
        if let Some((old, done)) = &mut self.leaving {
            old.render(BLOCK, &mut self.old, None);
            for (new, old) in self.block.iter_mut().zip(&self.old) {
                let t = (*done as f32 / BLEND as f32).min(1.0);
                *new = [0, 1].map(|side| old[side] + (new[side] - old[side]) * t);
                *done += 1;
            }
            if *done >= BLEND {
                self.leaving = None;
            }
        }
        if let Some(evener) = &mut self.evener {
            evener.process(&mut self.block);
        }
        self.guard.process(&mut self.block);
        let loud = |sample: &f32| sample.abs() > SILENCE;
        self.quiet = if self.block.as_flattened().iter().any(loud) {
            0
        } else {
            self.quiet + BLOCK
        };
        self.made += BLOCK as u64;
        out.extend_from_slice(self.block.as_flattened());
        true
    }

    fn seek(&mut self, seconds: f32) -> bool {
        self.seen = self.trial.changes.load(Acquire);
        let (edit, looped) = self.trial.edit();
        let shape = Shape::new(&edit, looped, self.trial.pcm.frames());
        let at = shape.moment(f64::from(seconds));
        self.voice = Voice::new(self.trial.pcm.clone(), shape, &edit.effects, at);
        self.leaving = None;
        self.places.clear();
        (self.made, self.quiet, self.base) = (0, 0, seconds);
        true
    }

    fn ahead(&self) -> f32 {
        AHEAD
    }

    fn moment(&self, seconds: f32) -> f32 {
        let frame = (f64::from((seconds - self.base).max(0.0)) * RATE) as u64;
        let known = self.places.iter().rev().find(|place| place.0 <= frame);
        let Some((made, at, shape)) = known.or(self.places.front()) else {
            return self.voice.shape.seconds(self.voice.heard()) as f32;
        };
        let passed = frame.saturating_sub(*made) as f64;
        shape.seconds(at + passed * shape.speed) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    struct Folder(std::path::PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A tone that gets louder, so that every moment can be told from the others.
    fn recording(name: &str, seconds: f32) -> (Folder, Arc<Pcm>) {
        let folder =
            std::env::temp_dir().join(format!("yapdeck-trial-{name}-{}", std::process::id()));
        let count = (seconds * RATE as f32) as usize;
        let audio: Vec<Frame> = (0..count)
            .map(|n| {
                let level = 0.1 + 0.4 * n as f32 / count as f32;
                [(n as f32 * 500.0 * std::f32::consts::TAU / RATE as f32).sin() * level; 2]
            })
            .collect();
        let store = Store::new(folder.clone()).unwrap();
        let pcm = store.write("a", |out| out.push(&audio)).unwrap();
        (Folder(folder), pcm)
    }

    fn effect(kind: &str) -> EffectConfig {
        EffectConfig {
            kind: kind.into(),
            enabled: true,
            params: Default::default(),
        }
    }

    fn hear(tryout: &mut Tryout, seconds: f32) -> Vec<f32> {
        let mut out = Vec::new();
        while out.len() < (seconds * RATE as f32) as usize * 2 && tryout.next(&mut out) {}
        out.iter().step_by(2).copied().collect()
    }

    fn hertz(audio: &[f32]) -> f32 {
        let rises = audio
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0);
        rises.count() as f32 * RATE as f32 / audio.len() as f32
    }

    fn jump(audio: &[f32]) -> f32 {
        let steps = audio.windows(2).map(|pair| (pair[1] - pair[0]).abs());
        steps.fold(0.0, f32::max)
    }

    #[test]
    fn plays_only_what_is_left_and_then_ends() {
        let (_folder, pcm) = recording("trim", 3.0);
        let edit = ClipEdit {
            start: 1.0,
            end: Some(1.5),
            ..ClipEdit::default()
        };
        let trial = Arc::new(Trial::new(pcm, edit.clone(), false));
        let mut tryout = Tryout::new(trial.clone(), true);
        assert!((tryout.moment(0.0) - 1.0).abs() < 0.001);
        let audio = hear(&mut tryout, 9.0);
        assert!(
            (audio.len() as f64 / RATE - 0.5).abs() < 0.02,
            "{}",
            audio.len()
        );
        assert!((tryout.moment(0.25) - 1.25).abs() < 0.001);
        assert!((tryout.moment(5.0) - 1.5).abs() < 0.001);

        // Around and around, for as long as somebody wants to hear it.
        trial.change(edit, true);
        let mut tryout = Tryout::new(trial, true);
        let audio = hear(&mut tryout, 2.2);
        assert!(audio.len() as f64 / RATE > 2.1);
        assert!(
            (tryout.moment(2.1) - 1.1).abs() < 0.001,
            "{}",
            tryout.moment(2.1)
        );
        assert!(jump(&audio) < 0.05);
    }

    #[test]
    fn a_change_is_heard_while_it_plays() {
        let (_folder, pcm) = recording("live", 8.0);
        let mut edit = ClipEdit::default();
        let trial = Arc::new(Trial::new(pcm, edit.clone(), false));
        let mut tryout = Tryout::new(trial.clone(), true);
        let mut all = hear(&mut tryout, 0.5);
        assert!((hertz(&all) - 500.0).abs() < 5.0);
        let mut next = |edit: &ClipEdit| {
            trial.change(edit.clone(), false);
            let audio = hear(&mut tryout, 0.6);
            let end = &audio[audio.len() / 2..];
            let (heard, at) = (hertz(end), tryout.moment(tryout.made as f32 / RATE as f32));
            all.extend(&audio);
            (heard, at)
        };
        edit.pitch = 12.0;
        let (heard, at) = next(&edit);
        assert!((heard - 1000.0).abs() < 25.0, "{heard}");
        assert!((at - 1.1).abs() < 0.05, "{at}");
        edit.pitch = 24.0;
        let (heard, _) = next(&edit);
        assert!((heard - 2000.0).abs() < 50.0, "{heard}");
        (edit.pitch, edit.speed) = (0.0, 2.0);
        let (heard, at) = next(&edit);
        assert!((heard - 500.0).abs() < 15.0, "{heard}");
        assert!((at - 2.9).abs() < 0.15, "{at}");
        edit.speed = 1.0;
        edit.reverse = true;
        let (heard, back) = next(&edit);
        assert!(
            (heard - 500.0).abs() < 5.0 && back < at - 0.4,
            "{heard} {at} {back}"
        );
        edit.effects = vec![effect("reverb")];
        next(&edit);
        assert!(all.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
        assert!(jump(&all) < 0.3, "{}", jump(&all));
    }

    #[test]
    fn it_stays_as_loud_whatever_the_effects_do() {
        let (_folder, pcm) = recording("even", 8.0);
        let level = |audio: &[f32]| {
            let end = &audio[audio.len() / 2..];
            (end.iter().map(|x| x * x).sum::<f32>() / end.len() as f32).sqrt()
        };
        let of = |effects: Vec<EffectConfig>| {
            let edit = ClipEdit {
                effects,
                ..ClipEdit::default()
            };
            let trial = Arc::new(Trial::new(pcm.clone(), edit, false));
            level(&hear(&mut Tryout::new(trial, true), 3.0))
        };
        let plain = of(Vec::new());
        for spec in yapdeck_dsp::catalog() {
            let is = of(vec![effect(spec.kind)]);
            assert!(
                is.is_finite() && is < plain * 2.5,
                "{}: {is} {plain}",
                spec.kind
            );
        }
    }

    #[test]
    fn trimming_away_what_plays_goes_back_to_the_start() {
        let (_folder, pcm) = recording("jump", 4.0);
        let mut edit = ClipEdit::default();
        let trial = Arc::new(Trial::new(pcm, edit.clone(), true));
        let mut tryout = Tryout::new(trial.clone(), true);
        hear(&mut tryout, 2.0);
        edit.end = Some(1.0);
        trial.change(edit.clone(), true);
        hear(&mut tryout, 0.3);
        let at = tryout.moment(tryout.made as f32 / RATE as f32);
        assert!((at - 0.3).abs() < 0.03, "{at}");
        // The start is moved past it as well.
        edit.start = 0.6;
        trial.change(edit, true);
        hear(&mut tryout, 0.2);
        let at = tryout.moment(tryout.made as f32 / RATE as f32);
        assert!((at - 0.8).abs() < 0.03, "{at}");
        assert!(tryout.seek(0.7) && (tryout.moment(0.7) - 0.7).abs() < 0.001);
    }
}
