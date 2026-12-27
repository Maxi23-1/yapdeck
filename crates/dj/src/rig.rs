//! Both decks, the mixer between them, and the hands that help: the button that mixes, the one that
//! builds up tension, and the DJ who does it all alone.

use crate::{
    blend::{choose, Match, Picture, Side as Look, Style},
    build::Noise,
    deck::{Deck, Knob, Lead, CUES},
    fx::{Effect, EFFECTS},
    grid::{fold, Grid, BAR},
    sampler::Sampler,
    tape::PARTS,
    tone::Ceiling,
    Frame, Track, BLOCK, RATE,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use yapdeck_studio::Pcm;

/// Seconds in a block.
const TICK: f64 = BLOCK as f64 / RATE as f64;
/// Beats over which a song goes back to its own tempo after it was mixed in.
const HOMING: f64 = 48.0;

/// Deck 0 or 1.
pub type Side = usize;

/// Everything a hand can do. Moments are in seconds of the song, levels go from 0 to 1 unless it
/// says something else.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Action {
    Play {
        deck: Side,
    },
    Pause {
        deck: Side,
    },
    Toggle {
        deck: Side,
    },
    Cue {
        deck: Side,
        down: bool,
    },
    Hot {
        deck: Side,
        index: usize,
    },
    ClearHot {
        deck: Side,
        index: usize,
    },
    /// The marks that were kept from the last time.
    Cues {
        deck: Side,
        cues: Vec<Option<f64>>,
    },
    Sync {
        deck: Side,
        on: bool,
    },
    /// 1 is the song's own speed.
    Tempo {
        deck: Side,
        value: f64,
    },
    Lock {
        deck: Side,
        on: bool,
    },
    Pitch {
        deck: Side,
        semitones: f32,
    },
    MatchKey {
        deck: Side,
    },
    /// 0.04 is four percent faster, for as long as it is not 0.
    Bend {
        deck: Side,
        by: f64,
    },
    Seek {
        deck: Side,
        at: f64,
    },
    Skip {
        deck: Side,
        beats: f64,
    },
    /// Null ends the loop.
    Loop {
        deck: Side,
        beats: Option<f64>,
    },
    LoopSize {
        deck: Side,
        beats: f64,
    },
    Roll {
        deck: Side,
        beats: Option<f64>,
    },
    Touch {
        deck: Side,
    },
    Drag {
        deck: Side,
        by: f64,
    },
    LetGo {
        deck: Side,
        slip: bool,
    },
    Brake {
        deck: Side,
    },
    Spin {
        deck: Side,
    },
    Effect {
        deck: Side,
        effect: Effect,
        on: Option<bool>,
        amount: Option<f32>,
    },
    EffectBeats {
        deck: Side,
        beats: f32,
    },
    Volume {
        deck: Side,
        value: f32,
    },
    /// 1 is untouched, 2 twice as loud.
    Band {
        deck: Side,
        band: usize,
        value: f32,
    },
    /// -1 to 1, with nothing in the middle.
    Sweep {
        deck: Side,
        value: f32,
    },
    Part {
        deck: Side,
        part: usize,
        value: f32,
    },
    Trim {
        deck: Side,
        value: f32,
    },
    /// Only in your headphones.
    Preview {
        deck: Side,
        on: bool,
    },
    Unload {
        deck: Side,
    },
    Fader {
        value: f32,
    },
    /// Cuts from one side to the other without a slope, for scratching.
    Sharp {
        on: bool,
    },
    Master {
        value: f32,
    },
    Quantize {
        on: bool,
    },
    /// Goes over to the other deck. Without a style it picks one that fits.
    Mix {
        style: Option<Style>,
        beats: Option<f64>,
    },
    CancelMix,
    /// Builds up tension while it is held, and lets the best part go when it is released.
    Drop {
        down: bool,
    },
    Auto {
        on: bool,
    },
    /// Plays only the best parts of each song when it mixes alone.
    Highlights {
        on: bool,
    },
    /// Always the same way, or null to choose each time.
    AutoStyle {
        style: Option<Style>,
    },
    StopPads,
    /// The first beat of the bar is `beats` later than was thought.
    TurnGrid {
        deck: Side,
        beats: usize,
    },
    ShiftGrid {
        deck: Side,
        by: f64,
    },
    /// Twice as many beats, or half of them.
    PaceGrid {
        deck: Side,
        twice: bool,
    },
    /// Everything back to neutral, without stopping the music.
    Calm,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckState {
    pub track: Option<String>,
    pub at: f64,
    /// Where the song would be without a hand or a loop.
    pub ghost: Option<f64>,
    pub playing: bool,
    pub touched: bool,
    /// Speed right now, also while it is scratched.
    pub speed: f64,
    pub tempo: f64,
    pub bpm: f64,
    /// Beat of the song, counted from its first bar.
    pub beat: f64,
    pub sync: bool,
    pub lock: bool,
    pub semitones: f32,
    pub cue: f64,
    pub cues: [Option<f64>; CUES],
    pub looped: Option<(f64, f64)>,
    pub loop_beats: f64,
    pub volume: f32,
    pub bands: [f32; 3],
    pub sweep: f32,
    pub parts: [f32; PARTS],
    pub trim: f32,
    pub preview: bool,
    pub effects: [(bool, f32); EFFECTS.len()],
    pub effect_beats: f32,
    pub level: f32,
    pub split: bool,
    /// Goes up when the beats were corrected.
    pub grid: u32,
}

/// The way from one song to the other that is going on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlendState {
    pub style: Style,
    pub from: Side,
    /// 0 to 1, or 0 while it waits.
    pub at: f64,
    /// Beats until it begins.
    pub wait: f64,
    pub beats: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoState {
    pub on: bool,
    pub highlights: bool,
    pub style: Option<Style>,
    /// It needs another song on this deck.
    pub wants: Option<Side>,
    /// When the way to the next song begins, in seconds of the one that plays.
    pub leaves: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub decks: [DeckState; 2],
    /// Seconds until the moment that is shown is heard.
    pub late: f64,
    pub fader: f32,
    pub sharp: bool,
    pub master: f32,
    pub level: f32,
    pub quantize: bool,
    pub blend: Option<BlendState>,
    pub auto: AutoState,
    /// How far the tension has built up, 0 to 1.
    pub tension: Option<f32>,
    pub pads: Vec<String>,
}

struct Run {
    style: Style,
    old: Side,
    beats: f64,
    /// Beats until it begins, then beats since.
    wait: f64,
    done: f64,
    /// Where the new song comes in, in seconds.
    entry: f64,
    entered: bool,
    pace: f64,
    /// Controls that the user took over.
    taken: Vec<Taken>,
    before: Option<Picture>,
}

#[derive(Clone, Copy, PartialEq)]
enum Taken {
    Fader,
    Band(Side, usize),
    Sweep(Side),
    Part(Side, usize),
}

enum Tension {
    Rising {
        deck: Side,
        beats: f64,
    },
    /// Silence until the next beat.
    Falling {
        deck: Side,
        left: f64,
        to: f64,
    },
}

struct Plan {
    /// The songs it was made for.
    songs: [String; 2],
    style: Style,
    beats: f64,
    /// Beat of the old song at which it begins.
    from: f64,
    entry: f64,
}

pub struct Rig {
    pub decks: [Deck; 2],
    /// The deck that the other one follows.
    leader: Side,
    fader: Knob,
    sharp: bool,
    master: Knob,
    quantize: bool,
    run: Option<Run>,
    auto: AutoState,
    plan: Option<Plan>,
    last_style: Option<Style>,
    turn: u32,
    homing: Option<f64>,
    tension: Option<Tension>,
    noise: Noise,
    pub sampler: Sampler,
    ceiling: Ceiling,
    level: f32,
    /// Seconds each deck has been heard since it came in.
    played: [f64; 2],
    grids: [u32; 2],
}

impl Default for Rig {
    fn default() -> Self {
        Self::new()
    }
}

impl Rig {
    pub fn new() -> Self {
        Self {
            decks: [Deck::new(), Deck::new()],
            leader: 0,
            fader: Knob::new(0.5),
            sharp: false,
            master: Knob::new(1.0),
            quantize: true,
            run: None,
            auto: AutoState::default(),
            plan: None,
            last_style: None,
            turn: 0,
            homing: None,
            tension: None,
            noise: Noise::new(),
            sampler: Sampler::default(),
            ceiling: Ceiling::new(),
            level: 0.0,
            played: [0.0; 2],
            grids: [0; 2],
        }
    }

    pub fn load(&mut self, deck: Side, track: Arc<Track>) {
        if self
            .run
            .as_ref()
            .is_some_and(|run| run.old == deck || run.entered)
        {
            self.finish_run();
        }
        let Some(target) = self.decks.get_mut(deck) else {
            return;
        };
        target.load(track);
        target.sync = true;
        self.played[deck] = 0.0;
        self.plan = None;
        self.grids[deck] += 1;
        if self.leader == deck {
            self.hand_over();
        }
    }

    /// The other deck sets the pace from now on, at the speed it has.
    fn hand_over(&mut self) {
        let next = 1 - self.leader;
        if self.decks[next].playing {
            self.leader = next;
        }
    }

    pub fn is_busy(&self) -> bool {
        self.decks.iter().any(Deck::is_busy) || !self.sampler.is_empty() || !self.noise.is_silent()
    }

    /// Something is being played, as opposed to ringing out.
    pub fn is_playing(&self) -> bool {
        self.decks.iter().any(|deck| deck.playing) || !self.sampler.is_empty()
    }

    /// The deck that is followed, if it goes round by itself.
    fn lead_for(&self, deck: Side) -> Option<Lead> {
        let leader = &self.decks[self.leader];
        (deck != self.leader && leader.playing)
            .then(|| leader.lead())
            .flatten()
    }

    fn play(&mut self, deck: Side) {
        if !self.decks[1 - deck].playing {
            self.leader = deck;
        }
        let lead = self.lead_for(deck);
        self.decks[deck].play(lead);
    }

    pub fn act(&mut self, action: Action) {
        use Action::*;
        let quantize = self.quantize;
        // Whoever turns a knob while the button mixes keeps it.
        let taken = match action {
            Fader { .. } => Some(Taken::Fader),
            Band { deck, band, .. } => Some(Taken::Band(deck, band)),
            Sweep { deck, .. } => Some(Taken::Sweep(deck)),
            Part { deck, part, .. } => Some(Taken::Part(deck, part)),
            _ => None,
        };
        if let (Some(run), Some(taken)) = (&mut self.run, taken) {
            if !run.taken.contains(&taken) {
                run.taken.push(taken);
            }
        }
        match action {
            Fader { value } => self.fader.set = value.clamp(0.0, 1.0),
            Sharp { on } => self.sharp = on,
            Master { value } => self.master.set = value.clamp(0.0, 2.0),
            Quantize { on } => self.quantize = on,
            Mix { style, beats } => self.start_mix(style, beats),
            CancelMix => self.cancel_mix(),
            Drop { down } => self.drop_button(down),
            Auto { on } => {
                self.auto.on = on;
                self.plan = None;
            }
            Highlights { on } => {
                self.auto.highlights = on;
                self.plan = None;
            }
            AutoStyle { style } => {
                self.auto.style = style;
                self.plan = None;
            }
            StopPads => self.sampler.stop_all(),
            Calm => self.calm(),
            Play { deck } | Toggle { deck } if deck < 2 && !self.decks[deck].playing => {
                self.let_through(deck);
                self.play(deck);
            }
            Hot { deck, index } if deck < 2 => {
                self.let_through(deck);
                if !self.decks[1 - deck].playing {
                    self.leader = deck;
                }
                let lead = self.lead_for(deck);
                self.decks[deck].press_hot(index, quantize, lead);
            }
            MatchKey { deck } if deck < 2 => self.match_key(deck),
            Sync { deck, on } if deck < 2 => {
                self.decks[deck].sync = on;
                if on && self.decks[deck].playing {
                    if let Some(lead) = self.lead_for(deck) {
                        self.decks[deck].align(lead);
                    }
                }
            }
            TurnGrid { deck, beats } => self.correct(deck, |grid| grid.turned(beats)),
            ShiftGrid { deck, by } => self.correct(deck, |grid| grid.shifted(by.clamp(-1.0, 1.0))),
            PaceGrid { deck, twice } => self.correct(deck, |grid| {
                let next = grid.bpm() * if twice { 2.0 } else { 0.5 };
                if (40.0..=250.0).contains(&next) {
                    grid.at_pace(twice)
                } else {
                    grid.clone()
                }
            }),
            other => self.act_on_deck(other, quantize),
        }
    }

    /// Silence, without tidying anything up. Automatic mixing ends too, or it would start again.
    pub fn stop(&mut self) {
        self.auto.on = false;
        self.plan = None;
        self.cancel_mix();
        self.calm();
        self.sampler.stop_all();
        self.decks.iter_mut().for_each(Deck::pause);
    }

    fn act_on_deck(&mut self, action: Action, quantize: bool) {
        use Action::*;
        let (Play { deck }
        | Pause { deck }
        | Toggle { deck }
        | Cue { deck, .. }
        | ClearHot { deck, .. }
        | Cues { deck, .. }
        | Tempo { deck, .. }
        | Lock { deck, .. }
        | Pitch { deck, .. }
        | Bend { deck, .. }
        | Seek { deck, .. }
        | Skip { deck, .. }
        | Loop { deck, .. }
        | LoopSize { deck, .. }
        | Roll { deck, .. }
        | Touch { deck }
        | Drag { deck, .. }
        | LetGo { deck, .. }
        | Brake { deck }
        | Spin { deck }
        | Effect { deck, .. }
        | EffectBeats { deck, .. }
        | Volume { deck, .. }
        | Band { deck, .. }
        | Sweep { deck, .. }
        | Part { deck, .. }
        | Trim { deck, .. }
        | Preview { deck, .. }
        | Unload { deck }) = action
        else {
            return;
        };
        let Some(target) = self.decks.get_mut(deck) else {
            return;
        };
        match action {
            Pause { .. } | Toggle { .. } => target.pause(),
            Cue { down: true, .. } => target.press_cue(quantize),
            Cue { down: false, .. } => target.release_cue(),
            ClearHot { index, .. } => {
                if let Some(slot) = target.cues.get_mut(index) {
                    *slot = None;
                }
            }
            Cues { cues, .. } => {
                for (slot, cue) in target.cues.iter_mut().zip(cues) {
                    *slot = cue.filter(|at| at.is_finite());
                }
            }
            Tempo { value, .. } => {
                target.tempo = value.clamp(0.25, 4.0);
                target.sync = false;
                self.homing = None;
            }
            Lock { on, .. } => target.lock = on,
            Pitch { semitones, .. } => target.semitones = semitones.clamp(-12.0, 12.0),
            Bend { by, .. } => target.bend = by.clamp(-0.5, 0.5),
            Seek { at, .. } => target.jump_in_time(at, quantize),
            Skip { beats, .. } => target.skip(beats),
            Loop {
                beats: Some(beats), ..
            } => target.start_loop(beats, quantize),
            Loop { beats: None, .. } | Roll { beats: None, .. } => target.end_loop(),
            LoopSize { beats, .. } => target.resize_loop(beats),
            Roll {
                beats: Some(beats), ..
            } => target.roll(beats),
            Touch { .. } => target.touch(),
            Drag { by, .. } => target.drag(by),
            LetGo { slip, .. } => target.let_go(slip),
            Brake { .. } => target.brake(1.1),
            Spin { .. } => target.spin_back(),
            Effect {
                effect, on, amount, ..
            } => target.rack.set(effect, on, amount),
            EffectBeats { beats, .. } => target.rack.beats = beats.clamp(0.0625, 4.0),
            Volume { value, .. } => target.volume.set = value.clamp(0.0, 1.0),
            Band { band, value, .. } => {
                if let Some(knob) = target.bands.get_mut(band) {
                    knob.set = value.clamp(0.0, 2.0);
                }
            }
            Sweep { value, .. } => target.sweep.set = value.clamp(-1.0, 1.0),
            Part { part, value, .. } => {
                if let Some(knob) = target.parts.get_mut(part) {
                    knob.set = value.clamp(0.0, 1.5);
                }
            }
            Trim { value, .. } => {
                let own = target.track().map_or(1.0, |track| track.gain);
                target.gain.set = own * value.clamp(0.0, 4.0);
            }
            Preview { on, .. } => target.preview = on,
            Unload { .. } => {
                target.unload();
                self.plan = None;
                self.hand_over();
            }
            _ => {}
        }
    }

    fn correct(&mut self, deck: Side, change: impl Fn(&Grid) -> Grid) {
        let Some(track) = self.decks.get(deck).and_then(Deck::track) else {
            return;
        };
        track.set_grid(change(&track.grid()));
        self.grids[deck] += 1;
        self.plan = None;
    }

    fn calm(&mut self) {
        self.tension = None;
        self.noise.at = 0.0;
        for deck in &mut self.decks {
            deck.rack.off();
            deck.end_loop();
            deck.bend = 0.0;
            put(deck, Look::PLAIN);
        }
    }

    fn match_key(&mut self, deck: Side) {
        let keys = [&self.decks[deck], &self.decks[1 - deck]].map(|d| {
            let key = d.track().and_then(|track| track.key)?;
            Some(key.shifted(d.semitones.round() as i32))
        });
        let own = self.decks[deck].track().and_then(|track| track.key);
        if let (Some(own), [_, Some(other)]) = (own, keys) {
            self.decks[deck].semitones = own.shift_to(other) as f32;
        }
    }

    // From one song to the next

    /// How well the song on the other deck goes with the one that plays.
    fn compare(&self, old: Side) -> Option<Match> {
        let new = 1 - old;
        let (a, b) = (self.decks[old].track()?, self.decks[new].track()?);
        let lead = self.decks[old].lead()?;
        let speed = self.decks[new].matched(lead);
        let keys_fit = match (a.key, b.key) {
            (Some(a), Some(b)) => a.shifted(self.decks[old].semitones.round() as i32).fits(b),
            _ => true,
        };
        let at = self.decks[old].at();
        let voice = |track: &Track, at: f64| {
            let section = track.sections.iter().find(|s| s.to > at);
            section.is_some_and(|section| section.voice > 0.35)
        };
        Some(Match {
            sure: a.sure.min(b.sure) > 0.35 && !a.grid().is_empty() && !b.grid().is_empty(),
            strain: speed - 1.0,
            keys_fit,
            split: a.stems.get().is_some() && b.stems.get().is_some(),
            sung: [voice(a, at), voice(b, b.start)],
            has_drop: b.best().is_some_and(|best| best > b.start + 8.0),
        })
    }

    fn pick_style(&mut self, old: Side) -> Style {
        self.turn = self
            .turn
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        match self.compare(old) {
            Some(songs) => choose(songs, self.last_style, self.turn >> 16),
            None => Style::Echo,
        }
    }

    /// Where the new song should come in, so that its best part arrives when the way is done.
    fn find_entry(&self, new: Side, style: Style, beats: f64, highlights: bool) -> f64 {
        let deck = &self.decks[new];
        let Some(track) = deck.track() else {
            return 0.0;
        };
        // The user has already chosen a place.
        if (deck.at() - track.start).abs() > 0.4 {
            return deck.at();
        }
        let grid = track.grid();
        if grid.is_empty() {
            return track.start;
        }
        let bar = |beat: f64| (beat / BAR).ceil() * BAR;
        let first = grid.time_of(bar(grid.beat_at(track.start) - 0.1)).max(0.0);
        let Some(best) = track.best() else {
            return first;
        };
        let best = grid.beat_at(best);
        if !style.overlaps() {
            let showy = matches!(style, Style::Riser | Style::Brake | Style::Spin);
            return if highlights || showy {
                grid.time_of(best)
            } else {
                first
            };
        }
        let lead = self.decks[1 - new].lead();
        let ratio = lead.map_or(1.0, |lead| fold(grid.pace_at(track.start), lead.pace));
        let from = grid.time_of(((best - beats * ratio) / BAR).round() * BAR);
        let is_far = from > first + 24.0;
        if from < first || (is_far && !highlights) {
            first
        } else {
            from
        }
    }

    fn start_mix(&mut self, style: Option<Style>, beats: Option<f64>) {
        if let Some(run) = &mut self.run {
            // Pressed again: right now.
            run.wait = 0.0;
            return;
        }
        let old = if self.decks[self.leader].playing {
            self.leader
        } else {
            1 - self.leader
        };
        let new = 1 - old;
        if self.decks[new].track().is_none() {
            return;
        }
        if !self.decks[old].playing {
            // Nothing to come from, so it just begins.
            self.fader.set = new as f32;
            return self.play(new);
        }
        // Both play already. Then it is from the louder one to the other, which stays where it is.
        let both = self.decks[new].playing;
        let (old, new) = if both && (self.fader.set > 0.5) != (old == 1) {
            (new, old)
        } else {
            (old, new)
        };
        let style = match style {
            Some(style) if both && !style.overlaps() => Some(Style::Filter),
            None if both => Some(Style::Filter),
            style => style,
        };
        let style = style.unwrap_or_else(|| self.pick_style(old));
        let beats = beats.unwrap_or(style.beats()).clamp(1.0, 64.0);
        let entry = self.find_entry(new, style, beats, self.auto.highlights);
        let lead = self.decks[old].lead();
        let beat = lead.map_or(0.0, |lead| lead.beat);
        let mut wait = BAR - beat.rem_euclid(BAR);
        if wait < 0.25 {
            wait += BAR;
        }
        self.begin(old, style, beats, wait, entry);
        if let (true, Some(run)) = (both, &mut self.run) {
            run.entered = true;
        }
    }

    fn begin(&mut self, old: Side, style: Style, beats: f64, wait: f64, entry: f64) {
        // Not further than the old song goes.
        let left = self.decks[old].track().map_or(0.0, |track| {
            let grid = track.grid();
            let end = grid.beat_at(track.pcm.duration());
            end - grid.beat_at(self.decks[old].at()) - wait
        });
        let beats = if beats > left {
            (left / BAR).floor().max(1.0) * BAR
        } else {
            beats
        };
        self.last_style = Some(style);
        self.leader = old;
        self.decks[old].sync = false;
        self.decks[old].tempo = self.decks[old].speed().clamp(0.25, 4.0);
        self.decks[1 - old].sync = style != Style::Fade;
        self.homing = None;
        self.run = Some(Run {
            style,
            old,
            beats,
            wait,
            done: 0.0,
            entry,
            entered: false,
            pace: self.decks[old].pace().max(0.5),
            taken: Vec::new(),
            before: None,
        });
        self.plan = None;
    }

    fn cancel_mix(&mut self) {
        let Some(run) = self.run.take() else { return };
        let old = run.old;
        if run.entered {
            self.decks[1 - old].pause();
        }
        self.noise.at = 0.0;
        self.decks[old].end_loop();
        self.decks[old].rack.set(Effect::Echo, Some(false), None);
        self.decks
            .iter_mut()
            .for_each(|deck| put(deck, Look::PLAIN));
        self.fader.set = old as f32;
    }

    fn step_run(&mut self) {
        let Some(mut run) = self.run.take() else {
            return;
        };
        let (old, new) = (run.old, 1 - run.old);
        if self.decks[old].track().is_none() || self.decks[new].track().is_none() {
            self.noise.at = 0.0;
            return;
        }
        // A record that is being stopped is no clock any more.
        let is_slowing = run.before.is_some_and(|before| before.brake || before.spin);
        if !is_slowing && self.decks[old].playing {
            run.pace = self.decks[old]
                .lead()
                .map_or(run.pace, |lead| lead.pace)
                .max(0.5);
        }
        let step = run.pace * TICK;
        if run.wait > 0.0 {
            run.wait -= step;
            if run.wait > 0.0 {
                self.run = Some(run);
                return;
            }
            run.done = -run.wait;
            run.wait = 0.0;
        } else {
            run.done += step;
        }
        let at = (run.done / run.beats).min(1.0);
        if !run.entered && at >= run.style.entry() {
            run.entered = true;
            self.played[new] = 0.0;
            // The part of a block that has already gone by.
            let late = (run.done - run.style.entry() * run.beats) / run.pace;
            self.decks[new].jump(run.entry + late.clamp(0.0, 0.1));
            self.enter(new, run.style, run.pace);
        }
        let now = run.style.picture(at, run.beats);
        self.follow(&mut run, now);
        if at >= 1.0 {
            self.run = Some(run);
            self.finish_run();
        } else {
            run.before = Some(now);
            self.run = Some(run);
        }
    }

    fn enter(&mut self, new: Side, style: Style, pace: f64) {
        if style.overlaps() {
            return self.play(new);
        }
        // It starts on its own beat, at a tempo that does not break the flow if it can be helped.
        let lead = Lead { beat: 0.0, pace };
        let speed = self.decks[new].matched(lead);
        let is_close = style != Style::Fade && (speed - 1.0).abs() < 0.09;
        self.decks[new].sync = false;
        self.decks[new].tempo = if is_close { speed } else { 1.0 };
        self.decks[new].play(None);
    }

    /// Puts the hands where the picture wants them.
    fn follow(&mut self, run: &mut Run, now: Picture) {
        let (old, new) = (run.old, 1 - run.old);
        let free = |taken: Taken| !run.taken.contains(&taken);
        if free(Taken::Fader) {
            self.fader.set = if old == 0 { now.fader } else { 1.0 - now.fader };
        }
        for (side, look) in [(old, now.old), (new, now.new)] {
            let deck = &mut self.decks[side];
            for (band, knob) in deck.bands.iter_mut().enumerate() {
                if free(Taken::Band(side, band)) {
                    knob.set = look.bands[band];
                }
            }
            if free(Taken::Sweep(side)) {
                deck.sweep.set = look.sweep;
            }
            for (part, knob) in deck.parts.iter_mut().enumerate() {
                if free(Taken::Part(side, part)) {
                    knob.set = look.parts[part];
                }
            }
        }
        self.noise.at = now.noise;
        let was = |read: fn(&Picture) -> bool| run.before.as_ref().is_some_and(read);
        let deck = &mut self.decks[old];
        if now.echo && !was(|before| before.echo) {
            deck.rack.beats = 0.75;
            deck.rack.set(Effect::Echo, Some(true), Some(0.55));
        }
        if now.brake && !was(|before| before.brake) {
            deck.brake(2.2 / run.pace);
        }
        if now.spin && !was(|before| before.spin) {
            deck.spin_back();
        }
        if now.roll != run.before.and_then(|before| before.roll) {
            match now.roll {
                Some(beats) => deck.roll(beats),
                None => deck.end_loop(),
            }
        }
    }

    /// The old song is gone: its deck is tidied up for the next one.
    fn finish_run(&mut self) {
        let Some(run) = self.run.take() else { return };
        let (old, new) = (run.old, 1 - run.old);
        self.noise.at = 0.0;
        self.fader.set = new as f32;
        let speed = self.decks[new].speed();
        let deck = &mut self.decks[old];
        deck.pause();
        deck.rack.set(Effect::Echo, Some(false), None);
        deck.sync = true;
        deck.semitones = 0.0;
        self.leader = new;
        let deck = &mut self.decks[new];
        deck.sync = false;
        if (0.25..4.0).contains(&speed) {
            deck.tempo = speed;
        }
        self.homing = Some(HOMING);
        self.decks
            .iter_mut()
            .for_each(|deck| put(deck, Look::PLAIN));
    }

    /// After it was mixed in, a song returns to its own tempo so slowly that nobody notices.
    fn go_home(&mut self) {
        let Some(left) = &mut self.homing else { return };
        let deck = &mut self.decks[self.leader];
        let step = deck.pace().max(0.5) * TICK;
        if *left <= step || !deck.playing || deck.sync {
            if deck.playing && !deck.sync {
                deck.tempo = 1.0;
            }
            self.homing = None;
            return;
        }
        deck.tempo += (1.0 - deck.tempo) * step / *left;
        *left -= step;
    }

    // Alone

    fn step_auto(&mut self) {
        self.auto.wants = None;
        self.auto.leaves = None;
        if !self.auto.on || self.run.is_some() || self.tension.is_some() {
            return;
        }
        let playing = [0, 1].map(|side| self.decks[side].playing);
        let old = match playing {
            [true, true] => return,
            [false, false] => {
                // The last one is over, or none has begun yet.
                let fresh = |side: &Side| {
                    let deck = &self.decks[*side];
                    deck.track().is_some() && !deck.ended && self.played[*side] == 0.0
                };
                match [0, 1].iter().find(|side| fresh(side)) {
                    Some(&side) => {
                        self.fader.set = side as f32;
                        self.play(side);
                    }
                    None => self.auto.wants = Some(1 - self.leader),
                }
                return;
            }
            [true, false] => 0,
            [false, true] => 1,
        };
        let new = 1 - old;
        let is_fresh = self.decks[new].track().is_some() && self.played[new] == 0.0;
        if !is_fresh {
            self.auto.wants = Some(new);
            return;
        }
        let songs = [old, new].map(|side| self.decks[side].track().map(|track| track.id.clone()));
        let [Some(a), Some(b)] = songs else { return };
        let songs = [a, b];
        if self.plan.as_ref().is_none_or(|plan| plan.songs != songs) {
            self.plan = self.make_plan(old, songs);
        }
        let Some(plan) = &self.plan else { return };
        let Some(lead) = self.decks[old].lead() else {
            return;
        };
        let grid = self.decks[old].track().map(|track| track.grid());
        self.auto.leaves = grid.map(|grid| grid.time_of(plan.from));
        let left = plan.from - lead.beat;
        if left <= lead.pace * TICK {
            let (style, beats, entry) = (plan.style, plan.beats, plan.entry);
            // Late, because it was switched on near the end: at the next bar then.
            let wait = if left < -0.5 {
                BAR - lead.beat.rem_euclid(BAR)
            } else {
                left.max(0.0)
            };
            self.begin(old, style, beats, wait, entry);
        }
    }

    fn make_plan(&mut self, old: Side, songs: [String; 2]) -> Option<Plan> {
        let style = match self.auto.style {
            Some(style) => style,
            None => self.pick_style(old),
        };
        let beats = style.beats();
        let entry = self.find_entry(1 - old, style, beats, self.auto.highlights);
        let track = self.decks[old].track()?;
        let grid = track.grid();
        let now = self.decks[old].at();
        // The last bar line that leaves room for all of it.
        let last = ((grid.beat_at(track.end) - beats) / BAR).floor() * BAR;
        let mut from = last;
        if self.auto.highlights {
            const LEAST: f64 = 55.0;
            const MOST: f64 = 110.0;
            let began = now - self.played[old];
            let fits = |section: &&crate::Section| {
                let heard = section.from - began;
                section.from > now + 4.0 && (LEAST..MOST).contains(&heard)
            };
            // It leaves when a strong part is over, or at any change if there is none.
            let mut changes = track.sections.windows(2);
            let calmer =
                changes.find(|pair| fits(&&pair[1]) && pair[1].energy < pair[0].energy * 0.93);
            let any = || track.sections.iter().find(fits).map(|section| section.from);
            if let Some(at) = calmer.map(|pair| pair[1].from).or_else(any) {
                let beat = (grid.beat_at(at) / BAR).round() * BAR;
                // A way that overlaps begins early, so that it is done when the part is over.
                let lead = if style.overlaps() { beats / 2.0 } else { beats };
                from = (beat - lead).max(grid.beat_at(now)).min(last);
                from = (from / BAR).round() * BAR;
            }
        }
        Some(Plan {
            songs,
            style,
            beats,
            from,
            entry,
        })
    }

    // Tension

    fn drop_button(&mut self, down: bool) {
        if down {
            let playing = [self.leader, 1 - self.leader];
            let deck = playing.into_iter().find(|side| self.decks[*side].playing);
            if let (Some(deck), None, None) = (deck, &self.tension, &self.run) {
                self.tension = Some(Tension::Rising { deck, beats: 0.0 });
            }
            return;
        }
        let Some(Tension::Rising { deck, .. }) = self.tension else {
            return;
        };
        let target = &self.decks[deck];
        let (Some(track), Some(lead)) = (target.track(), target.lead()) else {
            return;
        };
        let grid = track.grid();
        let mut left = 1.0 - lead.beat.rem_euclid(1.0);
        if left < 0.4 {
            left += 1.0;
        }
        // The next strong part of this song, or the best one again.
        let here = grid.time_of(lead.beat);
        let strong = track.sections.iter().map(|s| s.energy).fold(0.0, f32::max) * 0.86;
        let next = track
            .sections
            .iter()
            .find(|s| s.from > here + 1.0 && s.energy >= strong);
        let to = next.map(|section| section.from).or_else(|| track.best());
        let to = to.unwrap_or_else(|| grid.time_of(((lead.beat + left) / BAR).round() * BAR));
        self.tension = Some(Tension::Falling {
            deck,
            left,
            to: grid.snap(to, 1.0),
        });
    }

    fn step_tension(&mut self) {
        let Some(tension) = &mut self.tension else {
            return;
        };
        match tension {
            Tension::Rising { deck, beats } => {
                let deck = &mut self.decks[*deck];
                if !deck.playing {
                    self.tension = None;
                    self.noise.at = 0.0;
                    return;
                }
                let before = *beats;
                *beats += deck.lead().map_or(2.0, |lead| lead.pace) * TICK;
                let way = (*beats / 12.0).min(1.0) as f32;
                deck.sweep.set = 0.12 + 0.55 * way;
                self.noise.at = 0.15 + 0.85 * way;
                for (moment, length) in [(4.0, 1.0), (8.0, 0.5), (10.0, 0.25), (12.0, 0.125)] {
                    if before < moment && *beats >= moment {
                        deck.roll(length);
                    }
                }
            }
            Tension::Falling { deck, left, to } => {
                let (side, to) = (*deck, *to);
                let deck = &mut self.decks[side];
                *left -= deck.lead().map_or(2.0, |lead| lead.pace) * TICK;
                self.noise.at = 0.0;
                if *left > 0.0 {
                    deck.bands.iter_mut().for_each(|band| band.set = 0.0);
                    return;
                }
                deck.sweep = Knob::new(0.0);
                deck.bands = [Knob::new(1.0); 3];
                deck.end_loop();
                deck.jump(to);
                self.tension = None;
            }
        }
    }

    // Sound

    /// Plays one of the user's sounds, on the next beat if `on_beat` and something plays.
    pub fn play_pad(&mut self, pad: String, pcm: Arc<Pcm>, gain: f32, on_beat: bool) {
        let lead = self
            .decks
            .iter()
            .filter(|deck| deck.playing)
            .find_map(Deck::lead);
        let wait = match lead.filter(|_| on_beat) {
            Some(lead) => {
                // Half beats are close enough to feel direct.
                let left = (1.0 - (lead.beat * 2.0).rem_euclid(1.0)) / 2.0;
                if left > 0.44 {
                    0
                } else {
                    (left / lead.pace * f64::from(RATE)) as usize
                }
            }
            None => 0,
        };
        self.sampler.play(pad, pcm, gain, wait);
    }

    /// The next block for everybody, and the one for your headphones.
    pub fn render(&mut self, main: &mut [Frame; BLOCK], ears: &mut [Frame; BLOCK]) {
        self.step_auto();
        self.step_run();
        self.step_tension();
        self.go_home();
        main.fill([0.0; 2]);
        ears.fill([0.0; 2]);

        if !self.decks[self.leader].playing {
            self.hand_over();
        }
        let leads = [0, 1].map(|side| self.lead_for(side));
        let (from, to) = self.fader.glide();
        let (from, to) = (self.shares(from), self.shares(to));
        let mut any_preview = false;
        for (side, deck) in self.decks.iter_mut().enumerate() {
            if deck.sync && deck.playing {
                if let Some(lead) = leads[side] {
                    // The tempo slider shows what the deck does, and stays there when it is let go.
                    deck.tempo = deck.matched(lead);
                }
            }
            deck.render(leads[side]);
            if deck.playing {
                self.played[side] += TICK;
            }
            if deck.preview {
                any_preview = true;
                for (ear, frame) in ears.iter_mut().zip(&deck.block) {
                    ear[0] += frame[0];
                    ear[1] += frame[1];
                }
            }
            let volume = deck.volume.glide();
            let (first, last) = (from[side] * volume.0, to[side] * volume.1);
            let mut peak = 0.0f32;
            for (n, frame) in deck.block.iter_mut().enumerate() {
                let gain = first + (last - first) * n as f32 / BLOCK as f32;
                *frame = frame.map(|sample| sample * gain);
                peak = peak.max(frame[0].abs()).max(frame[1].abs());
            }
            deck.peak = deck.peak.max(peak);
            for (out, frame) in main.iter_mut().zip(&deck.block) {
                out[0] += frame[0];
                out[1] += frame[1];
            }
            let pulse = deck.pulse();
            deck.rack.ring(&deck.block, main, pulse);
        }
        self.noise.render(main);
        self.sampler.render(main);
        let (first, last) = self.master.glide();
        for (n, frame) in main.iter_mut().enumerate() {
            let gain = first + (last - first) * n as f32 / BLOCK as f32;
            *frame = frame.map(|sample| sample * gain);
        }
        self.ceiling.process(main);
        let peak = main
            .iter()
            .flatten()
            .fold(0.0f32, |peak, x| peak.max(x.abs()));
        self.level = self.level.max(peak);
        // What is previewed stands out from what everybody hears.
        let (under, over) = if any_preview { (0.4, 0.85) } else { (1.0, 0.0) };
        for (ear, frame) in ears.iter_mut().zip(main.iter()) {
            *ear = [0, 1].map(|side| (frame[side] * under + ear[side] * over).clamp(-1.0, 1.0));
        }
    }

    /// Nobody presses play to hear nothing: if this deck would be the only one, the crossfader
    /// comes over.
    fn let_through(&mut self, deck: Side) {
        let alone = !self.decks[1 - deck].playing && self.run.is_none();
        if alone && self.shares(self.fader.set)[deck] < 0.2 {
            self.fader.set = deck as f32;
        }
    }

    /// How much of each deck the crossfader lets through.
    fn shares(&self, at: f32) -> [f32; 2] {
        if self.sharp {
            return [((1.0 - at) / 0.04).min(1.0), (at / 0.04).min(1.0)];
        }
        let angle = at * std::f32::consts::FRAC_PI_2;
        [angle.cos(), angle.sin()]
    }

    /// How everything stands. Starts a new measurement of the levels.
    pub fn state(&mut self) -> State {
        let grids = self.grids;
        let decks = std::array::from_fn(|side| describe(&mut self.decks[side], grids[side]));
        State {
            decks,
            late: 0.0,
            fader: self.fader.set,
            sharp: self.sharp,
            master: self.master.set,
            level: std::mem::take(&mut self.level),
            quantize: self.quantize,
            blend: self.run.as_ref().map(|run| BlendState {
                style: run.style,
                from: run.old,
                at: (run.done / run.beats).clamp(0.0, 1.0),
                wait: run.wait.max(0.0),
                beats: run.beats,
            }),
            auto: self.auto,
            tension: self.tension.as_ref().map(|tension| match tension {
                Tension::Rising { beats, .. } => (beats / 12.0).min(1.0) as f32,
                Tension::Falling { .. } => 1.0,
            }),
            pads: self.sampler.pads(),
        }
    }
}

/// Sets the controls that a way between songs moves.
fn put(deck: &mut Deck, look: Look) {
    for (knob, value) in deck.bands.iter_mut().zip(look.bands) {
        knob.set = value;
    }
    deck.sweep.set = look.sweep;
    for (knob, value) in deck.parts.iter_mut().zip(look.parts) {
        knob.set = value;
    }
}

fn describe(deck: &mut Deck, grid: u32) -> DeckState {
    let seconds = |frame: i64| frame as f64 / f64::from(RATE);
    let track = deck.track().cloned();
    let at = deck.at();
    let beats = track.as_ref().map(|track| track.grid());
    let own = track.as_ref().map_or(1.0, |track| track.gain);
    DeckState {
        at,
        ghost: deck.ghost(),
        playing: deck.playing,
        touched: deck.is_touched(),
        speed: if deck.playing || deck.is_touched() {
            deck.speed()
        } else {
            0.0
        },
        tempo: deck.tempo,
        bpm: beats.as_ref().map_or(0.0, Grid::bpm),
        beat: beats.as_ref().map_or(0.0, |grid| grid.beat_at(at)),
        sync: deck.sync,
        lock: deck.lock,
        semitones: deck.semitones,
        cue: deck.cue,
        cues: deck.cues,
        looped: deck
            .looped
            .map(|looped| (seconds(looped.from), seconds(looped.to))),
        loop_beats: deck.loop_beats,
        volume: deck.volume.set,
        bands: deck.bands.map(|band| band.set),
        sweep: deck.sweep.set,
        parts: deck.parts.map(|part| part.set),
        trim: deck.gain.set / own.max(1e-6),
        preview: deck.preview,
        effects: EFFECTS.map(|effect| (deck.rack.is_on(effect), deck.rack.amount(effect))),
        effect_beats: deck.rack.beats,
        level: std::mem::take(&mut deck.peak),
        split: track
            .as_ref()
            .is_some_and(|track| track.stems.get().is_some()),
        track: track.map(|track| track.id.clone()),
        grid,
    }
}
