//! Small building blocks shared by the effects. None of them allocate after construction.

mod delay;
mod denormals;
mod dynamics;
mod filter;
mod modulation;
mod oscillator;
mod oversample;
mod resample;

pub(crate) use delay::DelayLine;
pub use denormals::flush_denormals;
pub(crate) use dynamics::{Envelope, Limiter};
pub(crate) use filter::{Allpass, DcBlock, OnePole, Svf};
pub use filter::{Filter, Shape};
pub(crate) use modulation::{Lfo, Noise, Ramp};
pub(crate) use oscillator::Oscillator;
pub(crate) use oversample::Oversampler;
pub(crate) use resample::StreamResampler;

pub(crate) fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub(crate) fn semitones_to_ratio(semitones: f32) -> f32 {
    2f32.powf(semitones / 12.0)
}

/// One-pole coefficient that covers 63% of the distance in `seconds`.
pub(crate) fn time_coefficient(seconds: f32, sample_rate: f32) -> f32 {
    1.0 - (-1.0 / (seconds.max(1e-5) * sample_rate)).exp()
}

/// Dry and wet gains for effects that add space around a voice. The voice stays at full level up
/// to the middle, and the wet side starts gently, because a little space goes a long way.
pub(crate) fn space_mix(mix: f32) -> (f32, f32) {
    ((2.0 - 2.0 * mix).min(1.0), (2.0 * mix).min(1.0).powf(1.6))
}

/// Smooth saturation: linear near zero, never beyond ±1.
pub(crate) fn soft_clip(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

/// Four-point Hermite interpolation between `b` (t = 0) and `c` (t = 1).
#[inline]
pub(crate) fn hermite(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    let c1 = 0.5 * (c - a);
    let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
    let c3 = 0.5 * (d - a) + 1.5 * (b - c);
    ((c3 * t + c2) * t + c1) * t + b
}

/// Dot product in eight independent lanes, which the compiler turns into SIMD. Lengths are
/// expected to be equal multiples of eight; a remainder is ignored.
#[inline]
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for i in 0..8 {
            lanes[i] += a[i] * b[i];
        }
    }
    lanes.iter().sum()
}
