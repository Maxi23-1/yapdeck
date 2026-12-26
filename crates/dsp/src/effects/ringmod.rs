use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{Lfo, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "ringmod",
    name: "Ring modulator",
    about: "Multiplies your voice by a tone, for classic metal aliens.",
    group: "Dirt",
    params: &[
        ParamSpec::new("freq", "Tone", (5.0, 2000.0), 60.0, 1.0, "Hz").log(),
        ParamSpec::percent("edge", "Edge", 0.0),
        ParamSpec::percent("mix", "Mix", 80.0),
    ],
};

struct RingModulator {
    sample_rate: f32,
    tone: Lfo,
    edge: Ramp,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(RingModulator {
        sample_rate: context.sample_rate,
        tone: Lfo::default(),
        edge: Ramp::new(0.0),
        mix: Ramp::new(1.0),
    })
}

impl Effect for RingModulator {
    fn configure(&mut self, params: &[f32]) {
        let &[freq, edge, mix] = params else { return };
        self.tone.set(self.sample_rate, freq);
        self.edge.set(edge / 100.0);
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let sine = self.tone.sine();
            let squarish = (sine * 4.0).clamp(-1.0, 1.0);
            let tone = sine * 1.3 + (squarish - sine * 1.3) * self.edge.next();
            *x *= 1.0 + (tone - 1.0) * self.mix.next();
        }
    }

    fn reset(&mut self) {
        self.edge.finish();
        self.mix.finish();
    }
}
