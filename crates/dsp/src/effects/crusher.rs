use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::Ramp;

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "crusher",
    name: "Bitcrusher",
    about: "Lowers the quality until it sounds like an old game console.",
    group: "Dirt",
    params: &[
        ParamSpec::new("bits", "Bits", (1.0, 16.0), 6.0, 0.1, "bit"),
        ParamSpec::new("rate", "Sample rate", (500.0, 48000.0), 8000.0, 100.0, "Hz").log(),
        ParamSpec::percent("mix", "Mix", 100.0),
    ],
};

struct Crusher {
    sample_rate: f32,
    levels: Ramp,
    step: f32,
    phase: f32,
    held: f32,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Crusher {
        sample_rate: context.sample_rate,
        levels: Ramp::new(32.0),
        step: 1.0,
        phase: 1.0,
        held: 0.0,
        mix: Ramp::new(1.0),
    })
}

impl Effect for Crusher {
    fn configure(&mut self, params: &[f32]) {
        let &[bits, rate, mix] = params else { return };
        self.levels.set((bits - 1.0).exp2());
        self.step = (rate / self.sample_rate).min(1.0);
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let levels = self.levels.next();
            self.phase += self.step;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
                // The square root spends the few levels on quiet sounds, where speech lives.
                let bent = x.abs().sqrt().min(1.0);
                let rounded = (bent * levels).round() / levels;
                self.held = (rounded * rounded).copysign(*x);
            }
            *x += (self.held - *x) * self.mix.next();
        }
    }

    fn reset(&mut self) {
        self.phase = 1.0;
        self.held = 0.0;
        self.levels.finish();
        self.mix.finish();
    }
}
