//! Two or four decks and a mixer. [`Rig`] is all of it without a sound card: it takes [`Action`]s and makes
//! blocks of sound. [`Desk`] runs one on a thread of its own and plays it.
//!
//! Sound is made only a few hundredths of a second before it is heard, so that a hand on a record or
//! a knob feels direct.

mod action;
mod auto;
mod bin;
mod blend;
mod choose;
mod deck;
mod desk;
mod drop;
mod extras;
mod fx;
mod grid;
mod grip;
mod knob;
mod look;
mod mix;
mod player;
mod reader;
mod rig;
mod sampler;
mod stretch;
mod study;
mod tape;
#[cfg(test)]
mod tests;
mod tone;
mod track;
mod vinyl;
mod weave;

pub use action::{
    Action, AutoState, BlendState, DeckState, DropKind, MashupState, Side, State, WeaveState,
    DECKS, DROPS, LOUDEST,
};
pub use blend::{Style, STYLES};
pub use desk::{Desk, Outputs};
pub use fx::{Effect, EFFECTS};
pub use grid::Grid;
pub use look::Look;
pub use rig::Rig;
pub use tape::PARTS;
pub use track::Track;
pub use yapdeck_beat::{Key, Section};

/// A stereo frame.
pub type Frame = [f32; 2];

const RATE: f32 = yapdeck_engine::RATE as f32;

/// Everything is made in pieces of this many frames, which is under three thousandths of a second.
pub const BLOCK: usize = 128;
