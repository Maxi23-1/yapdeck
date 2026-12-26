use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{soft_clip, DcBlock, Lfo, Noise, OnePole, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "growl",
    name: "Growl",
    about: "Roughens the throat, from a light rasp to a monster.",
    group: "Dirt",
    params: &[
        ParamSpec::percent("depth", "Depth", 60.0),
        ParamSpec::new("rate", "Rattle", (15.0, 120.0), 45.0, 1.0, "Hz").log(),
        ParamSpec::percent("chaos", "Chaos", 50.0),
        ParamSpec::percent("rasp", "Rasp", 30.0),
    ],
};

struct Growl {
    sample_rate: f32,
    rattle: Lfo,
    noise: Noise,
    slow_noise: OnePole,
    depth: Ramp,
    rate: f32,
    chaos: f32,
    rasp: Ramp,
    dc: DcBlock,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Growl {
        sample_rate: context.sample_rate,
        rattle: Lfo::default(),
        noise: Noise::new(41),
        slow_noise: OnePole::new(context.sample_rate, 60.0),
        depth: Ramp::new(0.0),
        rate: 45.0,
        chaos: 0.0,
        rasp: Ramp::new(0.0),
        dc: DcBlock::new(context.sample_rate),
    })
}

impl Effect for Growl {
    fn configure(&mut self, params: &[f32]) {
        let &[depth, rate, chaos, rasp] = params else { return };
        self.depth.set(depth / 100.0);
        self.rate = rate;
        self.chaos = chaos / 100.0;
        self.rasp.set(rasp / 100.0);
        self.rattle.set(self.sample_rate, rate);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let before = self.rattle.phase;
            // A sharpened sine: the folds snap shut and open slowly.
            let wave = self.rattle.sine();
            if self.rattle.phase < before {
                let factor = 1.0 + 0.5 * self.chaos * self.noise.white();
                self.rattle.set(self.sample_rate, self.rate * factor);
            }
            let flutter = self.slow_noise.low(self.noise.white()) * 9.0 * self.chaos;
            let pulse = 0.5 + 0.5 * soft_clip(2.0 * wave + flutter);
            let rough = *x * (1.0 - self.depth.next() * 0.9 * pulse);
            let rasp = self.rasp.next();
            let torn = soft_clip(rough * (1.0 + 9.0 * rasp) + 0.25 * rasp * rough.abs().sqrt());
            *x = rough + (self.dc.next(torn) * (1.0 - 0.55 * rasp) - rough) * rasp;
        }
    }

    fn reset(&mut self) {
        self.slow_noise.reset();
        self.dc.reset();
        self.depth.finish();
        self.rasp.finish();
    }
}
