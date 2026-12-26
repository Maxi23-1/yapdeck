use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{DelayLine, Lfo, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "flanger",
    name: "Flanger",
    about: "A sweeping jet-engine whoosh over your voice.",
    group: "Movement",
    params: &[
        ParamSpec::new("rate", "Speed", (0.02, 10.0), 0.25, 0.01, "Hz").log(),
        ParamSpec::new("depth", "Depth", (0.1, 10.0), 3.0, 0.1, "ms"),
        ParamSpec::new("feedback", "Feedback", (-95.0, 95.0), 60.0, 1.0, "%"),
        ParamSpec::percent("mix", "Mix", 50.0),
    ],
};

const SHORTEST_S: f32 = 0.0004;

struct Flanger {
    sample_rate: f32,
    line: DelayLine,
    lfo: Lfo,
    depth: Ramp,
    feedback: Ramp,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Flanger {
        sample_rate: context.sample_rate,
        line: DelayLine::new((0.012 * context.sample_rate) as usize),
        lfo: Lfo::at(context.channel as f32 * 0.25),
        depth: Ramp::new(0.0),
        feedback: Ramp::new(0.0),
        mix: Ramp::new(0.0),
    })
}

impl Effect for Flanger {
    fn configure(&mut self, params: &[f32]) {
        let &[rate, depth, feedback, mix] = params else { return };
        self.lfo.set(self.sample_rate, rate);
        self.depth.set(depth / 1000.0 * self.sample_rate);
        self.feedback.set(feedback / 100.0);
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        let shortest = SHORTEST_S * self.sample_rate;
        for x in block {
            let sweep = 0.5 + 0.5 * self.lfo.triangle();
            let delayed = self.line.read(shortest + self.depth.next() * sweep);
            let feedback = self.feedback.next();
            self.line.push(*x + delayed * feedback);
            let wet = delayed * (1.0 - 0.6 * feedback.abs()).sqrt();
            let mix = self.mix.next();
            *x = *x * (1.0 - 0.5 * mix) + wet * mix;
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        self.depth.finish();
        self.feedback.finish();
        self.mix.finish();
    }
}
