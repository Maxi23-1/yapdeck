//! Pitch-synchronous voice analysis and resynthesis (TD-PSOLA).
//!
//! [`Analysis`] keeps the recent input, tracks its pitch and marks one epoch per glottal pulse.
//! [`Synthesis`] replays short grains cut around those epochs: how often grains start sets the
//! pitch, how fast each one is read sets the formants. Several voices can share one analysis.

mod analysis;
mod synthesis;
mod tracker;

pub(crate) use analysis::Analysis;
pub(crate) use synthesis::{Grain, Synthesis};
