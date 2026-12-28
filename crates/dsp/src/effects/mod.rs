//! The effects themselves, one per file, and the registry that finds them by name.

use crate::catalog::EffectSpec;

/// Parameters are updated once per this many samples; effects never see longer blocks.
pub(crate) const CONTROL_BLOCK: usize = 32;

pub(crate) struct Context {
    pub sample_rate: f32,
    /// 0 for mono and left, 1 for right. Used to decorrelate stereo clips.
    pub channel: usize,
}

/// A mono effect. Everything except construction must be real-time safe.
pub(crate) trait Effect: Send {
    /// Receives all parameter values, in the order of the effect's spec.
    fn configure(&mut self, params: &[f32]);
    fn process(&mut self, block: &mut [f32]);
    /// Forgets all audio, as if just built with the current parameters.
    fn reset(&mut self);
    fn latency(&self) -> usize {
        0
    }
}

macro_rules! register {
    ($($name:ident),* $(,)?) => {
        $(mod $name;)*

        static CATALOG: &[EffectSpec] = &[$($name::SPEC),*];
        static BUILDERS: &[fn(&Context) -> Box<dyn Effect>] = &[$($name::build),*];
    };
}

register! {
    denoise, gate, compressor, gain,
    pitch, autotune, melody, harmonizer, octaver, robot, vibrato,
    vocoder, whisper, growl,
    eq, radio, exciter, wah, resonator,
    distortion, crusher, ringmod, invert, dropout,
    tremolo, chorus, flanger, phaser, tape, tempo, stutter, backwards,
    reverb, echo,
    ambience,
}

mod bands;

/// Every effect the engine knows, in menu order.
pub fn catalog() -> &'static [EffectSpec] {
    CATALOG
}

/// Warms up per-thread tables of the noise suppressor. Call it once at the start of an audio
/// thread that will run a chain it did not build; otherwise the first block with noise
/// suppression allocates them.
pub fn prepare_thread() {
    denoise::warm_up();
}

pub(crate) fn build(
    kind: &str,
    context: &Context,
) -> Option<(&'static EffectSpec, Box<dyn Effect>)> {
    let index = CATALOG.iter().position(|spec| spec.kind == kind)?;
    Some((&CATALOG[index], BUILDERS[index](context)))
}
