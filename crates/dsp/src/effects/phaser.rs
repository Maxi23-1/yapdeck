use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{Allpass, Lfo, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "phaser",
    name: "Phaser",
    about: "Slow swirling notches that make a voice feel liquid.",
    group: "Movement",
    params: &[
        ParamSpec::new("rate", "Speed", (0.02, 10.0), 0.5, 0.01, "Hz").log(),
        ParamSpec::percent("depth", "Depth", 70.0),
        ParamSpec::percent("feedback", "Feedback", 40.0),
        ParamSpec::percent("mix", "Mix", 50.0),
    ],
};

const STAGES: usize = 6;
const LOWEST_HZ: f32 = 180.0;
const OCTAVES: f32 = 4.2;

struct Phaser {
    sample_rate: f32,
    lfo: Lfo,
    stages: [Allpass; STAGES],
    last: f32,
    depth: Ramp,
    feedback: Ramp,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Phaser {
        sample_rate: context.sample_rate,
        lfo: Lfo::at(context.channel as f32 * 0.25),
        stages: [Allpass::default(); STAGES],
        last: 0.0,
        depth: Ramp::new(0.0),
        feedback: Ramp::new(0.0),
        mix: Ramp::new(0.0),
    })
}

impl Effect for Phaser {
    fn configure(&mut self, params: &[f32]) {
        let &[rate, depth, feedback, mix] = params else { return };
        self.lfo.set(self.sample_rate, rate);
        self.depth.set(depth / 100.0);
        self.feedback.set(0.9 * feedback / 100.0);
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let sweep = 0.5 + 0.5 * self.lfo.sine() * self.depth.next();
            let hz = LOWEST_HZ * (sweep * OCTAVES).exp2();
            let coefficient = Allpass::coefficient(self.sample_rate, hz);
            let input = *x + self.last * self.feedback.next();
            let y = self.stages.iter_mut().fold(input, |x, stage| stage.next(x, coefficient));
            self.last = y;
            let mix = self.mix.next();
            *x = *x * (1.0 - 0.5 * mix) + y * mix;
        }
    }

    fn reset(&mut self) {
        self.stages.iter_mut().for_each(Allpass::reset);
        self.last = 0.0;
        self.depth.finish();
        self.feedback.finish();
        self.mix.finish();
    }
}
