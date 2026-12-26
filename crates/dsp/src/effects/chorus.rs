use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{DelayLine, Lfo, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "chorus",
    name: "Chorus",
    about: "Turns one voice into a small crowd of you.",
    group: "Movement",
    params: &[
        ParamSpec::new("rate", "Speed", (0.05, 8.0), 0.8, 0.05, "Hz").log(),
        ParamSpec::new("depth", "Depth", (0.0, 12.0), 3.0, 0.1, "ms"),
        ParamSpec::new("spread", "Spread", (4.0, 50.0), 14.0, 1.0, "ms"),
        ParamSpec::percent("mix", "Mix", 50.0),
    ],
};

const COPIES: usize = 3;
/// Rates and delays of the copies relative to the settings; unrelated so they never align.
const RATES: [f32; COPIES] = [1.0, 0.77, 1.31];
const DELAYS: [f32; COPIES] = [1.0, 1.43, 1.87];

struct Chorus {
    sample_rate: f32,
    line: DelayLine,
    lfos: [Lfo; COPIES],
    depth: Ramp,
    spread: Ramp,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    let offset = context.channel as f32 * 0.25;
    Box::new(Chorus {
        sample_rate: context.sample_rate,
        line: DelayLine::new((0.13 * context.sample_rate) as usize),
        lfos: std::array::from_fn(|i| Lfo::at((i as f32 / COPIES as f32 + offset) % 1.0)),
        depth: Ramp::new(0.0),
        spread: Ramp::new(100.0),
        mix: Ramp::new(0.0),
    })
}

impl Effect for Chorus {
    fn configure(&mut self, params: &[f32]) {
        let &[rate, depth, spread, mix] = params else { return };
        for (lfo, factor) in self.lfos.iter_mut().zip(RATES) {
            lfo.set(self.sample_rate, rate * factor);
        }
        self.depth.set(depth / 1000.0 * self.sample_rate);
        self.spread.set(spread / 1000.0 * self.sample_rate);
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            self.line.push(*x);
            let (depth, spread) = (self.depth.next(), self.spread.next());
            let mut wet = 0.0;
            for (lfo, delay) in self.lfos.iter_mut().zip(DELAYS) {
                wet += self.line.read(spread * delay + depth * (1.0 + lfo.sine()));
            }
            // The copies are unrelated, so their power adds up rather than their amplitude.
            let mix = self.mix.next();
            *x = *x * (1.0 - 0.5 * mix) + wet * 0.55 * mix;
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        self.depth.finish();
        self.spread.finish();
        self.mix.finish();
    }
}
