//! The button that builds up tension, and everything after it: silence, the drop, a while in which
//! the song is more than itself, and a landing at the end of the phrase that leads into what comes
//! next.

use crate::{
    action::{DropKind, Side},
    grid::{Grid, BAR},
    mix::{deep_note, next_stroke},
    rig::{Rig, TICK},
    Track, RATE,
};

/// Beats until the tension cannot rise any more.
const FULL: f64 = 12.0;
/// Shortest and longest time after a drop until it lands, in beats.
const PHRASE: (f64, f64) = (16.0, 64.0);
/// Beats of the first of two drops.
const TEASE: f64 = 4.0;
/// Between which beats the record is scratched before it is thrown back.
const SCRATCHED: [(f64, f64); 3] = [(3.0, 4.0), (7.0, 8.0), (10.0, 12.0)];
/// Sixteenths of a bar and a bar that a gate lets through. Off the beat, so that it drives.
const GATE: [bool; 16] = {
    const O: bool = false;
    const X: bool = true;
    [X, O, X, X, O, X, X, O, X, O, X, X, O, X, X, X]
};

/// What comes after the strong part.
#[derive(Clone, Copy, Debug, PartialEq)]
enum After {
    /// It goes on as strong as before.
    Same,
    /// It gets calmer.
    Calm,
}

/// Where it drops.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Target {
    /// Seconds of the song.
    at: f64,
    /// Beats until the end of the phrase.
    beats: f64,
    after: After,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Rising,
    /// The button was released. It drops in `left` beats, and is silent for the last `hush` of them.
    Falling {
        left: f64,
        hush: f64,
    },
    /// The first of two drops, with the beats that are left of it.
    Tease {
        left: f64,
    },
    High {
        done: f64,
    },
}

pub struct Drop {
    kind: DropKind,
    deck: Side,
    /// Beats since it began, by a clock of its own, as the record may slow down.
    clock: f64,
    /// Beat of the song at which it began.
    begin: f64,
    /// Beats a second.
    pace: f64,
    phase: Phase,
    target: Target,
}

impl Drop {
    pub fn tension(&self) -> Option<f32> {
        match self.phase {
            Phase::Rising => Some((self.clock / FULL).min(1.0) as f32),
            Phase::Falling { .. } | Phase::Tease { .. } => Some(1.0),
            Phase::High { .. } => None,
        }
    }

    pub fn landing(&self) -> Option<f32> {
        match self.phase {
            Phase::High { done } => Some((done / self.target.beats).clamp(0.0, 1.0) as f32),
            _ => None,
        }
    }

    /// Nothing else should begin now.
    pub fn is_urgent(&self) -> bool {
        !matches!(self.phase, Phase::High { .. })
    }

    /// Whether a moment lies in the block that ends now, in beats since it began.
    fn passes(&self, moment: f64, step: f64) -> bool {
        self.clock >= moment && self.clock - step < moment
    }

    /// Beat of the song at the end of this block.
    fn beat(&self) -> f64 {
        self.begin + self.clock
    }
}

/// Goes from 0 to 1 between two moments.
fn way(at: f64, from: f64, to: f64) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0) as f32;
    t * t * (3.0 - 2.0 * t)
}

/// How high a siren is, in octaves around its middle. It wails faster and faster.
fn wail(now: f64) -> f32 {
    let until = now.min(FULL);
    // One wail in four beats at first, and one in every beat in the end.
    let turns = until * 0.25 + until * until * 0.75 / (2.0 * FULL) + (now - until);
    -0.55 * (turns * std::f64::consts::TAU).cos() as f32
}

/// Whether a song is let through a gate that gets narrower and faster.
fn is_open(beat: f64, now: f64) -> bool {
    if now >= FULL {
        return (beat * 8.0).rem_euclid(1.0) < 0.5;
    }
    let steps = beat * 4.0;
    let long = 0.8 - 0.3 * now / FULL;
    now < 0.5 || GATE[steps.floor().rem_euclid(16.0) as usize] && steps.rem_euclid(1.0) < long
}

/// The best place to drop at. It lasts, it is as strong as it gets, and rather ahead than behind.
fn target(track: &Track, grid: &Grid, here: f64) -> Target {
    let whole_bars = |beats: f64| (beats / BAR).round() * BAR;
    let highs = track.highs().filter_map(|high| {
        let from = grid.beat_at(high.from).round();
        let beats = whole_bars(grid.beat_at(high.to.min(track.end)) - from);
        if beats < PHRASE.0 {
            return None;
        }
        let ahead = high.from - here;
        let place = if ahead > 1.0 {
            0.3 - (ahead / 120.0).min(1.0) * 0.25
        } else if here < high.to {
            // It plays already.
            -0.1
        } else {
            0.05
        };
        let long = (beats / 32.0).min(1.0) * 0.6;
        let next = track.section_at(high.to + 0.1);
        let goes_on = next.is_some_and(|next| next.energy > high.energy * 0.8);
        let target = Target {
            at: grid.time_of(from),
            beats: beats.min(PHRASE.1),
            after: if beats > PHRASE.1 || goes_on {
                After::Same
            } else {
                After::Calm
            },
        };
        Some((f64::from(high.energy) + long + place, target))
    });
    let best = highs.max_by(|a, b| a.0.total_cmp(&b.0));
    best.map_or_else(
        || {
            // Nothing stands out, so it goes on from the next bar, or from its best moment.
            let next = grid.time_of((grid.beat_at(here) / BAR).ceil() * BAR);
            Target {
                at: track.best().map_or(next, |at| grid.snap(at, 1.0)),
                beats: 32.0,
                after: After::Same,
            }
        },
        |(_, target)| target,
    )
}

impl Rig {
    pub fn drop_button(&mut self, down: bool, kind: Option<DropKind>) {
        if down {
            self.press_drop(kind);
        } else {
            self.release_drop();
        }
    }

    fn press_drop(&mut self, kind: Option<DropKind>) {
        let is_busy = self.run.is_some() || self.drop.as_ref().is_some_and(Drop::is_urgent);
        let deck = match &self.weave {
            Some(_) => Some(self.leader),
            None => self.front(),
        };
        let (Some(side), false) = (deck, is_busy) else {
            return;
        };
        self.let_drop_go();
        let kind = kind.unwrap_or(self.drop_kind);
        self.drop_kind = kind;
        let deck = &mut self.decks[side];
        if kind == DropKind::Vocal && self.weave.is_none() {
            // Without a voice here, it is the best line of the song.
            let hook = deck.track().zip(deck.grid()).and_then(|(track, grid)| {
                let at = deck.at();
                let sings = track.sung(at, at + 4.0) > 0.4;
                let hook = track.hook(grid, 8.0).filter(|_| !sings)?;
                Some(grid.time_of(hook))
            });
            if let Some(at) = hook {
                deck.jump_in_time(at, true);
            }
        }
        let deck = &self.decks[side];
        let Some(lead) = deck.lead() else { return };
        self.drop = Some(Drop {
            kind,
            deck: side,
            clock: 0.0,
            begin: lead.beat,
            pace: lead.pace.max(0.5),
            phase: Phase::Rising,
            target: Target {
                at: 0.0,
                beats: 32.0,
                after: After::Same,
            },
        });
    }

    fn release_drop(&mut self) {
        let Some(drop) = &mut self.drop else { return };
        if drop.phase != Phase::Rising {
            return;
        }
        let deck = &self.decks[drop.deck];
        let (Some(track), Some(grid)) = (deck.track(), deck.grid()) else {
            return;
        };
        drop.target = target(track, grid, grid.time_of(drop.beat()));
        // Soon, but with a moment of silence. If others play as well, on their next bar.
        let others = self.decks.iter().enumerate();
        let mut others = others.filter(|(side, other)| *side != drop.deck && other.playing);
        let bar = if others.next().is_some() { BAR } else { 1.0 };
        let mut left = bar - drop.beat().rem_euclid(bar);
        // A record that is thrown back needs more time.
        let least = if drop.kind == DropKind::Spin {
            1.0
        } else {
            0.4
        };
        if left < least {
            left += bar;
        }
        drop.phase = Phase::Falling {
            left,
            hush: if bar > 1.0 { 1.0 } else { left },
        };
    }

    /// Everything a drop did goes back to where it was, softly.
    pub fn let_drop_go(&mut self) {
        let Some(drop) = self.drop.take() else {
            return;
        };
        if drop.kind == DropKind::Spin {
            self.decks[drop.deck].end_trick();
        }
        self.extras.riser.rest();
        for deck in &mut self.decks {
            deck.surge.ease();
            deck.rack.throw = 0.0;
            deck.rack.wash = 0.0;
            deck.dry.set = 1.0;
            deck.end_roll();
            deck.drag_down(1.0);
        }
    }

    pub fn step_drop(&mut self) {
        let Some(mut drop) = self.drop.take() else {
            return;
        };
        let deck = &self.decks[drop.deck];
        let is_high = matches!(drop.phase, Phase::High { .. });
        if deck.track().is_none() || (!deck.playing && !matches!(drop.phase, Phase::Falling { .. }))
        {
            self.drop = Some(drop);
            return self.let_drop_go();
        }
        let steady = !matches!(drop.kind, DropKind::Tape | DropKind::Spin) || is_high;
        if let Some(lead) = deck.lead().filter(|_| steady) {
            drop.pace = lead.pace.max(0.5);
        }
        let step = drop.pace * TICK;
        drop.clock += step;
        match drop.phase {
            Phase::Rising => self.rise(&drop, step),
            Phase::Falling { left, hush } => {
                if left <= step {
                    return self.let_it_drop(drop, left);
                }
                if left > hush {
                    self.rise(&drop, step);
                } else {
                    self.hush(&drop, left, left + step > hush);
                }
                drop.phase = Phase::Falling {
                    left: left - step,
                    hush,
                };
            }
            Phase::Tease { left } => {
                if left <= step {
                    return self.let_it_drop(drop, left);
                }
                self.tease(&drop, left, step);
                drop.phase = Phase::Tease { left: left - step };
            }
            Phase::High { done } => {
                // Somebody moved the song, so there is nothing to land any more.
                let beat = deck.lead().map_or(0.0, |lead| lead.beat);
                if (beat - drop.begin - done).abs() > 1.5 {
                    self.drop = Some(drop);
                    return self.let_drop_go();
                }
                let done = beat - drop.begin + step;
                self.lift(&drop, done, step);
                if done >= drop.target.beats {
                    return self.touch_down(&drop);
                }
                drop.phase = Phase::High { done };
            }
        }
        self.drop = Some(drop);
    }

    /// Tension, for one more block.
    fn rise(&mut self, drop: &Drop, step: f64) {
        let now = drop.clock;
        let way_up = (now / FULL).min(1.0) as f32;
        let beat = drop.beat();
        let on_beat = beat.floor() > (beat - step).floor();
        let stroke = |rate: f64| next_stroke(beat - step, beat, rate, drop.pace);
        let (mut noise, mut tone) = (0.0, 0.0);
        let mut snare = (0.0, 0.0, 1.0);
        let marks = |marks: [(f64, f64); 4]| {
            let mut due = marks.into_iter();
            due.find(|(moment, _)| drop.passes(*moment, step))
                .map(|(_, length)| length)
        };
        let mut roll = None;
        match drop.kind {
            DropKind::Riser => {
                noise = 0.15 + 0.85 * way_up;
                tone = way(now, 3.0, 9.0);
                roll = marks([(4.0, 1.0), (8.0, 0.5), (10.0, 0.25), (12.0, 0.125)]);
            }
            DropKind::Snare => {
                let rate = match now {
                    n if n < 4.0 => 1.0,
                    n if n < 8.0 => 2.0,
                    n if n < FULL => 4.0,
                    _ => 8.0,
                };
                let accent = if stroke(1.0).is_some() { 1.25 } else { 1.0 };
                snare = (
                    rate,
                    (0.35 + 0.45 * way_up) * accent,
                    1.0 + 0.5 * f64::from(way_up),
                );
                noise = 0.45 * way_up;
            }
            DropKind::Stutter => {
                if on_beat && now > 0.5 {
                    // Another piece of the song on every beat, shorter and shorter.
                    let odd = (beat.floor() as i64).rem_euclid(2) == 1;
                    roll = Some(match (now, odd) {
                        (n, _) if n < 3.0 => 0.5,
                        (n, false) if n < 8.0 => 0.5,
                        (n, true) if n < 8.0 => 0.25,
                        (_, false) => 0.25,
                        (_, true) => 0.125,
                    });
                }
            }
            DropKind::Vocal => {
                noise = 0.4 * way(now, 4.0, FULL);
                roll = marks([(8.0, 2.0), (10.0, 1.0), (11.0, 0.5), (12.0, 0.25)]);
            }
            DropKind::Tape => {}
            DropKind::Double => {
                snare = (if now < 6.0 { 1.0 } else { 2.0 }, 0.3 + 0.3 * way_up, 1.0);
                tone = 0.4 + 0.6 * way_up;
                noise = 0.3 * way_up;
                roll = marks([(6.0, 1.0), (9.0, 0.5), (11.0, 0.25), (f64::INFINITY, 1.0)]);
            }
            DropKind::Filter => {
                noise = 0.45 * way(now, 5.0, FULL);
                tone = 0.6 * way(now, 6.0, FULL);
                roll = marks([
                    (8.0, 1.0),
                    (12.0, 0.5),
                    (f64::INFINITY, 1.0),
                    (f64::INFINITY, 1.0),
                ]);
            }
            DropKind::Echo => noise = 0.5 * way(now, 4.0, FULL),
            DropKind::Spin => {
                noise = 0.6 * way_up;
                snare = (if now < 8.0 { 1.0 } else { 2.0 }, 0.2 + 0.35 * way_up, 1.0);
            }
            DropKind::Gate => {
                noise = 0.15 + 0.6 * way_up;
                tone = 0.8 * way(now, 4.0, FULL);
            }
            DropKind::Heart => noise = 0.3 * way(now, 8.0, FULL),
            DropKind::Siren => {
                noise = 0.5 + 0.5 * way_up;
                tone = 2.6;
                if now >= 4.0 {
                    snare = (if now < 9.0 { 1.0 } else { 4.0 }, 0.2 + 0.4 * way_up, 1.0);
                }
            }
        }
        self.extras.riser.at = noise.max(if tone > 0.0 { 0.2 + 0.8 * way_up } else { 0.0 });
        self.extras.riser.tone = tone;
        self.extras.riser.hiss = match drop.kind {
            DropKind::Double | DropKind::Siren => 0.25,
            _ => 1.0,
        };
        let track = self.decks[drop.deck].track();
        let deep = deep_note(track.map(|track| &**track));
        self.extras.riser.hertz = if drop.kind == DropKind::Siren {
            deep * 12.0 * 2f32.powf(wail(now))
        } else {
            deep * 8.0
        };
        let (rate, gain, speed) = snare;
        if let Some(wait) = stroke(rate) {
            let own = track.and_then(|track| track.study()?.snare.as_ref());
            self.extras.snare(own, gain, speed, wait);
        }
        if drop.kind == DropKind::Heart {
            let gain = 0.5 + 0.5 * way_up;
            let (rate, after) = match now {
                n if n < 4.0 => (0.5, 0.5),
                n if n < 10.0 => (1.0, 0.33),
                _ => (2.0, 0.25),
            };
            if let Some(wait) = stroke(rate) {
                self.extras.heart(gain, 1.0, wait);
            }
            // The second thump is lighter.
            if let Some(wait) = next_stroke(beat - step - after, beat - after, rate, drop.pace) {
                self.extras.heart(gain * 0.6, 1.25, wait);
            }
        }

        for (side, deck) in self.decks.iter_mut().enumerate() {
            if !deck.playing {
                continue;
            }
            let is_split = deck
                .track()
                .is_some_and(|track| track.stems.get().is_some());
            let surge = &mut deck.surge;
            match drop.kind {
                DropKind::Riser => surge.sweep.set = 0.12 + 0.55 * way_up,
                DropKind::Snare => {
                    surge.bands[0].set = 1.0 - way(now, 0.0, 4.0);
                    surge.sweep.set = 0.35 * way_up;
                    surge.gain.set = 1.0 - 0.4 * way_up;
                }
                DropKind::Stutter => {
                    // The second half of every beat is cut shorter and shorter.
                    let open = 0.8 - 0.35 * f64::from(way_up);
                    let is_open = now < 1.0 || beat.rem_euclid(1.0) < open;
                    surge.gain.set = if is_open { 1.0 } else { 0.0 };
                    surge.sweep.set = 0.2 * way(now, 6.0, FULL);
                    surge.bands[0].set = 1.0 - 0.7 * way(now, 6.0, FULL);
                }
                DropKind::Vocal => {
                    let rest = 1.0 - way(now, 1.0, 5.0);
                    let drums = 1.0 - way(now, 0.0, 1.0);
                    if is_split {
                        for (part, level) in surge.parts[1..].iter_mut().zip([drums, drums, rest]) {
                            part.set = level;
                        }
                    } else {
                        surge.bands[0].set = drums;
                        surge.bands[2].set = 0.4 + 0.6 * rest;
                    }
                    surge.gain.set = 1.0 + 0.25 * (1.0 - rest);
                    deck.rack.throw = 0.25 + 0.45 * way_up;
                    deck.rack.wash = 0.3 * way(now, 2.0, 8.0);
                }
                DropKind::Tape => {
                    surge.sweep.set = -0.3 * way_up;
                    if side != drop.deck {
                        // Only one of them can run down in tune.
                        surge.gain.set = 1.0 - way(now, 0.0, 2.0);
                    }
                }
                DropKind::Double => {
                    surge.bands[0].set = 1.0 - way(now, 1.0, 5.0);
                    surge.sweep.set = 0.3 * way_up;
                }
                DropKind::Filter => {
                    // Down at once, and then deeper and deeper.
                    surge.sweep.set = -0.3 * way(now, 0.0, 1.5) - 0.42 * way_up;
                    surge.pump.set = 0.5 * way(now, 2.0, 6.0);
                    surge.gain.set = 1.0 + 0.2 * way_up;
                }
                DropKind::Echo => {
                    // One beat of four, one of two, and then only the beginning of each.
                    let (every, open) = match now {
                        n if n < 4.0 => (4.0, 2.0),
                        n if n < 8.0 => (2.0, 1.0),
                        _ => (1.0, 0.5),
                    };
                    let is_open = now < 1.0 || beat.rem_euclid(every) < open;
                    surge.gain.set = if is_open { 1.0 - 0.3 * way_up } else { 0.0 };
                    surge.bands[0].set = 1.0 - 0.8 * way(now, 2.0, 7.0);
                    surge.sweep.set = 0.28 * way(now, 4.0, FULL);
                    deck.rack.throw = 0.6 + 0.25 * way_up;
                    deck.rack.wash = 0.35 * way_up;
                }
                DropKind::Spin => {
                    surge.bands[0].set = 1.0 - way(now, 2.0, 7.0);
                    surge.sweep.set = 0.22 * way_up;
                }
                DropKind::Gate => {
                    surge.gain.set = if is_open(beat, now) { 1.0 } else { 0.0 };
                    surge.bands[0].set = 1.0 - way(now, 2.0, 8.0);
                    surge.sweep.set = 0.3 * way(now, 3.0, FULL);
                    deck.rack.wash = 0.22 * way_up;
                }
                DropKind::Heart => {
                    surge.sweep.set = -0.42 * way(now, 0.0, 3.0) - 0.12 * way_up;
                    surge.gain.set = 1.0 - 0.45 * way(now, 0.0, 3.0) - 0.25 * way_up;
                }
                DropKind::Siren => {
                    surge.bands[0].set = 1.0 - way(now, 1.0, 6.0);
                    surge.sweep.set = 0.34 * way_up;
                    surge.gain.set = 1.0 - 0.35 * way_up;
                }
            }
            if let Some(length) = roll {
                // From where the song is now, not from where the last one began.
                if drop.kind == DropKind::Stutter {
                    deck.end_roll();
                }
                deck.roll(length);
            }
            if drop.kind == DropKind::Tape && side == drop.deck {
                deck.drag_down(1.0 - 0.45 * f64::from(way(now, 0.0, FULL)));
            }
            if drop.kind == DropKind::Spin && side == drop.deck {
                for (from, to) in SCRATCHED {
                    if drop.passes(from, step) {
                        deck.scratch();
                    } else if drop.passes(to, step) {
                        deck.end_trick();
                    }
                }
            }
        }
    }

    /// The moment before it drops. `left` is in beats, `first` says that it begins now.
    fn hush(&mut self, drop: &Drop, left: f64, first: bool) {
        self.extras.riser.rest();
        if drop.kind == DropKind::Tape {
            if first {
                self.decks[drop.deck].brake(left / drop.pace * 0.9);
            }
            return;
        }
        if drop.kind == DropKind::Spin {
            for (side, deck) in self.decks.iter_mut().enumerate() {
                if side != drop.deck {
                    deck.surge.gain.set = 0.0;
                } else if first {
                    deck.spin_back(left / drop.pace * 0.94);
                }
            }
            return;
        }
        if first && drop.kind == DropKind::Heart {
            // One last time, all alone.
            self.extras.heart(1.0, 0.92, 0);
        }
        if first && drop.kind == DropKind::Snare {
            // The last stroke, and what is left of it.
            let track = self.decks[drop.deck].track();
            let own = track.and_then(|track| track.study()?.snare.as_ref());
            for (after, gain) in [(0.0, 0.8), (0.5, 0.3), (1.0, 0.12)] {
                if after < left - 0.2 {
                    let wait = after / drop.pace * f64::from(RATE);
                    self.extras.snare(own, gain, 0.9, wait as usize);
                }
            }
        }
        for deck in &mut self.decks {
            deck.surge.gain.set = 0.0;
        }
    }

    /// The first of two drops stops short.
    fn tease(&mut self, drop: &Drop, left: f64, step: f64) {
        for deck in self.decks.iter_mut().filter(|deck| deck.playing) {
            for (moment, length) in [(2.0, 0.5), (1.5, 0.25)] {
                if left >= moment && left - step < moment {
                    deck.roll(length);
                }
            }
            if left < 1.0 {
                deck.surge.gain.set = 0.0;
            }
        }
        if left < 1.0 && left + step >= 1.0 {
            let track = self.decks[drop.deck].track();
            let own = track.and_then(|track| track.study()?.snare.as_ref());
            self.extras.snare(own, 0.7, 1.0, 0);
        }
    }

    /// Now. The song is on its first beat in `left` beats, which is within this block.
    fn let_it_drop(&mut self, mut drop: Drop, left: f64) {
        let until = left / drop.pace;
        let wait = (until * f64::from(RATE)) as usize;
        self.extras.riser.rest();
        for deck in &mut self.decks {
            // They were silent, so nothing has to be blended.
            deck.surge.reset();
            deck.dry.set = 1.0;
            deck.rack.throw = 0.0;
            deck.rack.wash = 0.0;
        }
        let is_weaving = self.weave.is_some();
        if is_weaving {
            self.drop_weave(until);
        } else {
            let deck = &mut self.decks[drop.deck];
            deck.strike(drop.target.at, None);
            let place = drop.target.at - until * deck.speed();
            deck.strike(place, None);
            self.leader = drop.deck;
            let lead = self.decks[drop.deck].lead();
            for (side, other) in self.decks.iter_mut().enumerate() {
                if let (Some(lead), true) = (lead, side != drop.deck && other.playing) {
                    let at = other.at();
                    other.strike(at, Some(lead));
                    other.align(lead);
                }
            }
        }
        let deck = &self.decks[drop.deck];
        let note = deep_note(deck.track().map(|track| &**track));
        let is_first = drop.kind == DropKind::Double && matches!(drop.phase, Phase::Falling { .. });
        if is_first {
            self.extras.impact(0.6, 0.3, note, wait);
            drop.phase = Phase::Tease { left: TEASE + left };
        } else {
            self.extras.impact(1.0, 1.0, note, wait);
            self.extras.fall(0.65, 6.0 / drop.pace);
            let grid = deck.grid();
            drop.begin = match grid {
                Some(grid) if !is_weaving => grid.beat_at(drop.target.at).round(),
                _ => deck.lead().map_or(0.0, |lead| lead.beat) + left,
            };
            if is_weaving {
                drop.target.beats = 32.0;
                drop.target.after = After::Same;
            }
            drop.phase = Phase::High { done: -left };
        }
        self.drop = Some(drop);
    }

    /// The song after the drop is brighter, breathes with the kick and has claps of its own, and at
    /// the end of the phrase something leads into what follows.
    fn lift(&mut self, drop: &Drop, done: f64, step: f64) {
        let whole = drop.target.beats;
        let left = whole - done;
        // Strongest at first, and gone when it lands.
        let strength =
            (1.0 - 0.35 * way(done, 12.0, 28.0)) * (1.0 - way(done, whole - 5.0, whole - 2.0));
        let lands_soft = drop.target.after == After::Calm;
        for deck in self.decks.iter_mut().filter(|deck| deck.playing) {
            let surge = &mut deck.surge;
            surge.pump.set = 0.3 * strength;
            surge.bands[2].set = 1.0 + 0.24 * strength;
            surge.parts[1].set = 1.0 + 0.14 * strength;
            if lands_soft {
                // The last word is thrown into an echo, half a beat of air, and the calm part is there.
                deck.rack.throw = if (0.5..1.5).contains(&left) { 0.8 } else { 0.0 };
                deck.dry.set = if left < 0.5 { 0.0 } else { 1.0 };
                surge.sweep.set = 0.25 * way(done, whole - 4.0, whole - 0.5);
            } else {
                surge.bands[0].set = 1.0 - way(done, whole - 2.2, whole - 2.0);
                for (moment, length) in [(2.0, 0.5), (1.0, 0.25)] {
                    if left <= moment && left + step > moment {
                        deck.roll(length);
                    }
                }
            }
        }
        let track = self.decks[drop.deck].track();
        let own = track.and_then(|track| track.study()?.snare.as_ref());
        let before = done - step;
        if left > 2.0 {
            // On the second and the fourth beat, and hats between the beats.
            if let Some(wait) = next_stroke(before - 1.0, done - 1.0, 0.5, drop.pace) {
                self.extras.snare(own, 0.2 * strength, 1.0, wait);
            }
            if let Some(wait) = next_stroke(before - 0.5, done - 0.5, 1.0, drop.pace) {
                self.extras.hat(0.11 * strength, wait);
            }
        } else if !lands_soft {
            if let Some(wait) = next_stroke(before, done, 4.0, drop.pace) {
                let louder = 0.22 + 0.28 * (1.0 - left / 2.0) as f32;
                self.extras.snare(own, louder, 1.0, wait);
            }
        }
    }

    /// The last line of the phrase.
    fn touch_down(&mut self, drop: &Drop) {
        let pace = drop.pace;
        let note = deep_note(self.decks[drop.deck].track().map(|track| &**track));
        for deck in &mut self.decks {
            if deck.playing {
                deck.end_roll();
            }
            deck.surge.rush();
            deck.dry.rush(1.0);
            deck.rack.throw = 0.0;
        }
        match drop.target.after {
            After::Calm => {
                self.extras.impact(0.45, 0.5, note, 0);
                self.extras.fall(0.6, 8.0 / pace);
            }
            After::Same => {
                self.extras.impact(0.6, 0.6, note, 0);
                self.extras.fall(0.45, 3.0 / pace);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Section;
    use yapdeck_studio::Store;

    /// A song at 120 with parts of so many bars.
    fn song(parts: &[(f64, f32)]) -> Track {
        let folder = std::env::temp_dir().join(format!("yapdeck-drop-{}", std::process::id()));
        let store = Store::new(folder).unwrap();
        let pcm = store.write("empty", |writer| writer.push(&[[0.0; 2]; 8]));
        let beats: Vec<f32> = (0..800).map(|n| n as f32 / 2.0).collect();
        let grid = Grid::new(&beats, 0, 120.0);
        let mut track = Track::new("a".into(), "a".into(), pcm.unwrap(), grid);
        let mut from = 0.0;
        for &(bars, energy) in parts {
            let to = from + bars * 2.0;
            track.sections.push(Section {
                from,
                to,
                energy,
                ..Section::default()
            });
            from = to;
        }
        track.end = from;
        track
    }

    #[test]
    fn it_drops_where_there_is_something_to_drop_into() {
        // The next strong part is only two bars long, so it is the one after it.
        let track = song(&[(16.0, 0.5), (2.0, 1.0), (8.0, 0.5), (16.0, 1.0), (8.0, 0.4)]);
        let grid = track.grid();
        let found = target(&track, &grid, 10.0);
        assert_eq!((found.at, found.beats), (52.0, 64.0));
        assert_eq!(found.after, After::Calm);
        // From within the last one there is only its start again.
        assert_eq!(target(&track, &grid, 60.0).at, 52.0);

        // A long one lands in the middle and goes on.
        let track = song(&[(8.0, 0.5), (32.0, 1.0), (8.0, 0.4)]);
        let found = target(&track, &grid, 2.0);
        assert_eq!(
            (found.at, found.beats, found.after),
            (16.0, 64.0, After::Same)
        );

        // Nothing is known about it.
        let found = target(&song(&[]), &grid, 10.2);
        assert_eq!(found.at.rem_euclid(2.0), 0.0);
    }
}
