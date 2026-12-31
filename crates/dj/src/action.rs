//! What a hand can do, and what there is to see.

use crate::{blend::Style, deck::CUES, fx::Effect, fx::EFFECTS, tape::PARTS};
use serde::{Deserialize, Serialize};

/// Decks there can be. A and C are on the left of the crossfader, B and D on the right.
pub const DECKS: usize = 4;

/// A deck, 0 to 3.
pub type Side = usize;

/// How tension builds up before a drop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DropKind {
    /// Noise and a tone rise, and the song gets thinner and falls into pieces.
    #[default]
    Riser,
    /// The snare of the song itself, faster and faster.
    Snare,
    /// Every beat is chopped up.
    Stutter,
    /// Only the voice is left, and then it is chopped up.
    Vocal,
    /// Everything runs down like a tape machine.
    Tape,
    /// It drops, stops short, and then really drops.
    Double,
    /// The song sinks under water, until it breaks through the surface.
    Filter,
    /// Less and less of the song is played, and the rest is its echo.
    Echo,
    /// The record is scratched, and thrown backwards in the end.
    Spin,
    /// A fast rhythm is cut into the song.
    Gate,
    /// The song goes far away, and a heart beats faster and faster.
    Heart,
    /// A siren wails above the song.
    Siren,
}

pub const DROPS: [DropKind; 12] = [
    DropKind::Riser,
    DropKind::Snare,
    DropKind::Stutter,
    DropKind::Vocal,
    DropKind::Tape,
    DropKind::Double,
    DropKind::Filter,
    DropKind::Echo,
    DropKind::Spin,
    DropKind::Gate,
    DropKind::Heart,
    DropKind::Siren,
];

/// Most that a song, or one of its parts, can be turned up to.
pub const LOUDEST: f32 = 5.0;

/// Everything a hand can do. Moments are in seconds of the song, levels go from 0 to 1 unless it
/// says something else.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Action {
    /// How many decks there are, 2 or 4.
    Decks {
        count: usize,
    },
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
    /// With `slip`, the song is then where it would have been. Without, the record keeps the speed
    /// of the hand and slides back to its own. `speed` is what the hand gave it last, 1 for the
    /// speed of the song, if whoever holds it knows better.
    LetGo {
        deck: Side,
        slip: bool,
        speed: Option<f64>,
    },
    Brake {
        deck: Side,
    },
    Spin {
        deck: Side,
    },
    /// Backwards while it is held. Then the song is where it would have been.
    Reverse {
        deck: Side,
        on: bool,
    },
    /// Scratches to the beat while it is held. Then the song is where it would have been.
    Scratch {
        deck: Side,
        on: bool,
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
    /// Goes over to another deck. Without a style it picks one that fits, and without a deck the
    /// one that fits best.
    Mix {
        style: Option<Style>,
        beats: Option<f64>,
        to: Option<Side>,
    },
    CancelMix,
    /// Builds up tension while it is held, and lets the best part go when it is released. Without a
    /// kind it is the one from the last time.
    Drop {
        down: bool,
        kind: Option<DropKind>,
    },
    /// Plays all songs at once, as one that changes all the time.
    Weave {
        on: bool,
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

#[derive(Clone, Debug, Serialize)]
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
    /// The ready-made look it has on.
    pub look: Option<String>,
    /// It has effects of its own, from a look or put together by the user.
    pub chain: bool,
}

impl Default for DeckState {
    /// An empty deck.
    fn default() -> Self {
        Self {
            track: None,
            at: 0.0,
            ghost: None,
            playing: false,
            touched: false,
            speed: 0.0,
            tempo: 1.0,
            bpm: 0.0,
            beat: 0.0,
            sync: true,
            lock: true,
            semitones: 0.0,
            cue: 0.0,
            cues: [None; CUES],
            looped: None,
            loop_beats: 4.0,
            volume: 1.0,
            bands: [1.0; 3],
            sweep: 0.0,
            parts: [1.0; PARTS],
            trim: 1.0,
            preview: false,
            effects: [(false, 0.5); EFFECTS.len()],
            effect_beats: 0.75,
            level: 0.0,
            split: false,
            grid: 0,
            look: None,
            chain: false,
        }
    }
}

/// The way from one song to another that is going on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlendState {
    pub style: Style,
    pub from: Side,
    pub to: Side,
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

/// Whose parts are heard while several songs play as one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeaveState {
    /// Voice, drums, bass and the rest.
    pub parts: [Option<Side>; PARTS],
    /// Beats until they change.
    pub left: f64,
}

/// A finished recording that plays next to the decks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MashupState {
    pub at: f64,
    pub playing: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// Always all of them, also those that are not in use.
    pub decks: [DeckState; DECKS],
    /// How many are in use, 2 or 4.
    pub count: usize,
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
    /// After it dropped: how far the way back to the plain song has come, 0 to 1.
    pub landing: Option<f32>,
    /// How the last drop was built up, or the one that is being built up.
    pub drop_kind: DropKind,
    pub weave: Option<WeaveState>,
    pub mashup: Option<MashupState>,
    pub pads: Vec<String>,
}
