use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{DelayLine, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "backwards",
    name: "Backwards",
    about: "Plays every piece of your sentence in reverse.",
    group: "Movement",
    params: &[
        ParamSpec::new("chunk", "Piece", (60.0, 1000.0), 300.0, 10.0, "ms").log(),
        ParamSpec::percent("mix", "Mix", 100.0),
    ],
};

const LONGEST_S: f32 = 1.0;
const OVERLAP_S: f32 = 0.012;

struct Backwards {
    sample_rate: f32,
    memory: DelayLine,
    chunk: f32,
    /// Two readers half a crossfade apart: the current piece and the one fading out.
    age: f32,
    length: f32,
    previous_length: f32,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Backwards {
        sample_rate: context.sample_rate,
        memory: DelayLine::new((2.1 * LONGEST_S * context.sample_rate) as usize + 64),
        chunk: 1.0,
        age: 0.0,
        length: 1.0,
        previous_length: 1.0,
        mix: Ramp::new(1.0),
    })
}

impl Effect for Backwards {
    fn configure(&mut self, params: &[f32]) {
        let &[chunk, mix] = params else { return };
        self.chunk = (chunk / 1000.0 * self.sample_rate).round();
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        let overlap = OVERLAP_S * self.sample_rate;
        for x in block {
            self.memory.push(*x);
            if self.age >= self.length {
                self.previous_length = self.length;
                self.length = self.chunk;
                self.age = 0.0;
            }
            // Reading backwards while time moves forwards: the distance grows two per sample.
            let mut wet = self.memory.read(1.0 + 2.0 * self.age);
            if self.age < overlap {
                let t = self.age / overlap;
                let ending = self.memory.read(1.0 + 2.0 * (self.age + self.previous_length));
                wet = wet * t + ending * (1.0 - t);
            }
            self.age += 1.0;
            *x += (wet - *x) * self.mix.next();
        }
    }

    fn reset(&mut self) {
        self.memory.clear();
        self.age = 0.0;
        self.length = self.chunk;
        self.previous_length = self.chunk;
        self.mix.finish();
    }
}
