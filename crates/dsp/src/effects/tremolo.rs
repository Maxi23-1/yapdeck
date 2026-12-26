use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{Lfo, OnePole, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "tremolo",
    name: "Tremolo",
    about: "Makes your voice throb louder and quieter.",
    group: "Movement",
    params: &[
        ParamSpec::new("rate", "Speed", (0.2, 40.0), 6.0, 0.1, "Hz").log(),
        ParamSpec::percent("depth", "Depth", 60.0),
        ParamSpec::percent("chop", "Chop", 0.0),
    ],
};

struct Tremolo {
    sample_rate: f32,
    lfo: Lfo,
    depth: Ramp,
    chop: Ramp,
    /// Rounds the corners of the chopped wave so it does not click.
    smooth: OnePole,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Tremolo {
        sample_rate: context.sample_rate,
        lfo: Lfo::at(0.25),
        depth: Ramp::new(0.0),
        chop: Ramp::new(0.0),
        smooth: OnePole::new(context.sample_rate, 120.0),
    })
}

impl Effect for Tremolo {
    fn configure(&mut self, params: &[f32]) {
        let &[rate, depth, chop] = params else { return };
        self.lfo.set(self.sample_rate, rate);
        self.depth.set(depth / 100.0);
        self.chop.set(chop / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let sine = self.lfo.sine();
            let square = (sine * 20.0).clamp(-1.0, 1.0);
            let wave = self.smooth.low(sine + (square - sine) * self.chop.next());
            *x *= 1.0 - self.depth.next() * (0.5 - 0.5 * wave);
        }
    }

    fn reset(&mut self) {
        self.depth.finish();
        self.chop.finish();
    }
}
