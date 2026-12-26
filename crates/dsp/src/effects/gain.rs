use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{db_to_gain, Limiter, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "gain",
    name: "Volume and limiter",
    about: "Sets the final level and stops peaks from clipping.",
    group: "Dynamics",
    params: &[
        ParamSpec::new("gain", "Volume", (-40.0, 40.0), 0.0, 0.1, "dB"),
        ParamSpec::new("ceiling", "Peak limit", (-24.0, 0.0), -1.0, 0.5, "dB"),
    ],
};

struct Gain {
    gain: Ramp,
    ceiling: Ramp,
    limiter: Limiter,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Gain {
        gain: Ramp::new(1.0),
        ceiling: Ramp::new(1.0),
        limiter: Limiter::new(context.sample_rate, 1.0),
    })
}

impl Effect for Gain {
    fn configure(&mut self, params: &[f32]) {
        let &[gain, ceiling] = params else { return };
        self.gain.set(db_to_gain(gain));
        self.ceiling.set(db_to_gain(ceiling));
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let ceiling = self.ceiling.next();
            *x = self.limiter.next(*x * self.gain.next() / ceiling) * ceiling;
        }
    }

    fn reset(&mut self) {
        self.gain.finish();
        self.ceiling.finish();
        self.limiter.reset();
    }
}
