use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{db_to_gain, time_coefficient, Envelope};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "gate",
    name: "Noise gate",
    about: "Closes the microphone while you are not talking.",
    group: "Dynamics",
    params: &[
        ParamSpec::new("threshold", "Opens at", (-80.0, 0.0), -45.0, 1.0, "dB"),
        ParamSpec::new("reduction", "Closed level", (-80.0, 0.0), -60.0, 1.0, "dB"),
        ParamSpec::new("attack", "Attack", (0.1, 50.0), 2.0, 0.1, "ms").log(),
        ParamSpec::new("hold", "Hold", (0.0, 1000.0), 120.0, 10.0, "ms"),
        ParamSpec::new("release", "Release", (5.0, 1000.0), 120.0, 5.0, "ms").log(),
    ],
};

/// The gate closes this far below the opening threshold, so it does not flutter.
const HYSTERESIS: f32 = 0.6;

struct Gate {
    sample_rate: f32,
    level: Envelope,
    threshold: f32,
    floor: f32,
    attack: f32,
    release: f32,
    hold: usize,
    held: usize,
    gain: f32,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Gate {
        sample_rate: context.sample_rate,
        level: Envelope::new(context.sample_rate, 0.0005, 0.015),
        threshold: 0.0,
        floor: 0.0,
        attack: 1.0,
        release: 1.0,
        hold: 0,
        held: 0,
        gain: 0.0,
    })
}

impl Effect for Gate {
    fn configure(&mut self, params: &[f32]) {
        let &[threshold, reduction, attack, hold, release] = params else { return };
        self.threshold = db_to_gain(threshold);
        self.floor = db_to_gain(reduction);
        self.attack = time_coefficient(attack / 1000.0, self.sample_rate);
        self.release = time_coefficient(release / 1000.0, self.sample_rate);
        self.hold = (hold / 1000.0 * self.sample_rate) as usize;
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let level = self.level.next(*x);
            if level > self.threshold {
                self.held = self.hold + 1;
            } else if level < self.threshold * HYSTERESIS {
                self.held = self.held.saturating_sub(1);
            }
            if self.held > 0 {
                self.gain += (1.0 - self.gain) * self.attack;
            } else {
                self.gain += (self.floor - self.gain) * self.release;
            }
            *x *= self.gain;
        }
    }

    fn reset(&mut self) {
        self.level.reset();
        self.held = 0;
        self.gain = self.floor;
    }
}
