use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{db_to_gain, soft_clip, Filter, DcBlock, Ramp, Shape};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "radio",
    name: "Small speaker",
    about: "Squeezes your voice through a phone, a radio or a cheap speaker.",
    group: "Tone",
    params: &[
        ParamSpec::new("low", "Lowest", (20.0, 2000.0), 300.0, 10.0, "Hz").log(),
        ParamSpec::new("high", "Highest", (500.0, 16000.0), 3400.0, 50.0, "Hz").log(),
        ParamSpec::new("honk", "Honk", (0.0, 24.0), 4.0, 0.5, "dB"),
        ParamSpec::percent("grit", "Grit", 20.0),
        ParamSpec::percent("mix", "Mix", 100.0),
    ],
};

struct Radio {
    sample_rate: f32,
    low_cut: [Filter; 2],
    honk: Filter,
    high_cut: [Filter; 2],
    grit: Ramp,
    mix: Ramp,
    dc: DcBlock,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Radio {
        sample_rate: context.sample_rate,
        low_cut: [Filter::default(); 2],
        honk: Filter::default(),
        high_cut: [Filter::default(); 2],
        grit: Ramp::new(0.0),
        mix: Ramp::new(1.0),
        dc: DcBlock::new(context.sample_rate),
    })
}

impl Effect for Radio {
    fn configure(&mut self, params: &[f32]) {
        let &[low, high, honk, grit, mix] = params else { return };
        let rate = self.sample_rate;
        for (i, q) in Filter::BUTTERWORTH_4.into_iter().enumerate() {
            self.low_cut[i].set(Shape::HighPass, rate, low, q, 0.0);
            self.high_cut[i].set(Shape::LowPass, rate, high.max(low), q, 0.0);
        }
        // Small speakers ring in the upper middle of what they can play.
        let resonance = low.powf(0.35) * high.max(low).powf(0.65);
        self.honk.set(Shape::Peak, rate, resonance, 1.8, honk);
        self.grit.set(grit / 100.0);
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let narrow = self.low_cut.iter_mut().fold(*x, |x, filter| filter.next(x));
            let grit = self.grit.next();
            // The offset makes the distortion lopsided, like a cone hitting its limit.
            let pushed = self.honk.next(narrow) * (1.0 + 11.0 * grit * grit + 2.0 * grit);
            let bias = 0.3 * grit;
            let bent = self.dc.next(soft_clip(pushed + bias) - soft_clip(bias));
            let wet = self.high_cut.iter_mut().fold(bent, |x, filter| filter.next(x));
            let wet = wet * db_to_gain(-7.0 * grit);
            *x += (wet - *x) * self.mix.next();
        }
    }

    fn reset(&mut self) {
        self.low_cut.iter_mut().chain(&mut self.high_cut).for_each(Filter::reset);
        self.honk.reset();
        self.dc.reset();
        self.grit.finish();
        self.mix.finish();
    }
}
