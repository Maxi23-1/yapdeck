//! Voice effects, voice presets, clip rendering and starter sounds for Yapdeck.
//!
//! [`Chain`] runs live on the audio thread: after construction it never allocates, locks or
//! panics. Everything under [`render_clip`] is offline and free to allocate.

mod catalog;
mod chain;
mod clip;
mod config;
mod effects;
mod presets;
mod primitives;
mod starter;
mod voice;

pub use catalog::{EffectSpec, ParamSpec, Scale};
pub use chain::Chain;
pub use clip::{render_clip, tail_seconds, ClipEdit};
pub use config::EffectConfig;
pub use effects::{catalog, prepare_thread};
pub use presets::{clip_presets, voice_presets, ClipPreset, Look, VoicePreset};
pub use primitives::{flush_denormals, Filter, Shape};
pub use starter::{starter_sounds, StarterSound};

/// The largest block the app hands to a [`Chain`]. Longer blocks work too.
pub const MAX_BLOCK: usize = 1024;
