use std::f32::consts::TAU;

use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{semitones_to_ratio, DelayLine, Lfo, Noise, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "vibrato",
    name: "Vibrato",
    about: "Wobbles your pitch up and down.",
    group: "Movement",
    params: &[
        ParamSpec::new("rate", "Speed", (0.3, 14.0), 5.5, 0.1, "Hz").log(),
        ParamSpec::new("depth", "Depth", (0.0, 4.0), 0.5, 0.05, "st"),
        ParamSpec::percent("wander", "Irregularity", 0.0),
    ],
};

/// Longest swing of the delay to either side.
const MAX_SWING_S: f32 = 0.030;

struct Vibrato {
    sample_rate: f32,
    delay: DelayLine,
    lfo: Lfo,
    noise: Noise,
    rate: f32,
    wander: f32,
    swing: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Vibrato {
        sample_rate: context.sample_rate,
        delay: DelayLine::new((2.0 * MAX_SWING_S * context.sample_rate) as usize + 8),
        lfo: Lfo::default(),
        noise: Noise::new(17),
        rate: 5.0,
        wander: 0.0,
        swing: Ramp::new(0.0),
    })
}

impl Effect for Vibrato {
    fn configure(&mut self, params: &[f32]) {
        let &[rate, depth, wander] = params else { return };
        self.rate = rate;
        self.wander = wander / 100.0;
        self.lfo.set(self.sample_rate, rate);
        // The delay has to swing this far for its slope to reach the wanted pitch.
        let swing = (semitones_to_ratio(depth) - 1.0) / (TAU * rate);
        self.swing.set(swing.min(MAX_SWING_S) * self.sample_rate);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            self.delay.push(*x);
            let before = self.lfo.phase;
            let wave = self.lfo.sine();
            if self.lfo.phase < before && self.wander > 0.0 {
                let factor = 1.0 + self.wander * 0.6 * self.noise.white();
                self.lfo.set(self.sample_rate, self.rate * factor);
            }
            *x = self.delay.read(self.swing.next() * (1.0 + wave) + 1.0);
        }
    }

    fn reset(&mut self) {
        self.delay.clear();
        self.swing.finish();
    }

    fn latency(&self) -> usize {
        self.swing.target() as usize + 1
    }
}
