use std::collections::BTreeMap;

use crate::{Chain, EffectConfig};

/// A mono canvas that sounds are painted onto.
pub(super) struct Track {
    pub rate: f32,
    pub samples: Vec<f32>,
}

impl Track {
    pub fn new(rate: f32, seconds: f32) -> Self {
        Self { rate, samples: vec![0.0; (rate * seconds) as usize] }
    }

    /// Adds `sound(t)` starting at `at`, with `t` in seconds since then. The last few
    /// milliseconds are faded, so a decay that has not quite finished does not click.
    pub fn add(&mut self, at: f32, seconds: f32, mut sound: impl FnMut(f32) -> f32) {
        let start = (at * self.rate) as usize;
        let end = (start + (seconds * self.rate) as usize).min(self.samples.len());
        if let Some(target) = self.samples.get_mut(start..end) {
            let (length, fade) = (target.len(), 0.005 * self.rate);
            for (i, x) in target.iter_mut().enumerate() {
                let end = ((length - i) as f32 / fade).min(1.0);
                *x += sound(i as f32 / self.rate) * end;
            }
        }
    }

    /// Runs the whole track through one of the voice effects.
    pub fn effect(&mut self, kind: &str, params: &[(&str, f32)]) {
        let params: BTreeMap<_, _> = params.iter().map(|&(id, v)| (id.to_string(), v)).collect();
        let config = EffectConfig { kind: kind.to_string(), enabled: true, params };
        Chain::new(self.rate, &[config]).process(&mut self.samples);
    }

    /// Brings the sound to a common loudness, fades the very end and returns it.
    pub fn finish(mut self) -> Vec<f32> {
        super::loudness::master(&mut self.samples, self.rate);
        let fade = (0.02 * self.rate) as usize;
        for (i, x) in self.samples.iter_mut().rev().take(fade).enumerate() {
            *x *= i as f32 / fade as f32;
        }
        self.samples
    }
}

/// Percussive envelope: a short linear attack, then an exponential decay.
pub(super) fn hit(t: f32, attack: f32, decay: f32) -> f32 {
    (t / attack).min(1.0) * (-t / decay).exp()
}

/// Envelope of a held note with soft edges.
pub(super) fn hold(t: f32, length: f32, attack: f32, release: f32) -> f32 {
    (t / attack).min((length - t) / release).clamp(0.0, 1.0)
}

/// Accumulates phase so that a pitch can move without breaking the wave. Returns 0..1.
#[derive(Default)]
pub(super) struct Phase(f32);

impl Phase {
    pub fn advance(&mut self, hz: f32, rate: f32) -> f32 {
        self.0 = (self.0 + hz / rate).fract();
        self.0
    }

    pub fn sine(&mut self, hz: f32, rate: f32) -> f32 {
        (self.advance(hz, rate) * std::f32::consts::TAU).sin()
    }
}
