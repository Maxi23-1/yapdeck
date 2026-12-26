use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{soft_clip, Biquad, Ramp, Shape};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "exciter",
    name: "Exciter",
    about: "Adds sparkle that a dull microphone missed.",
    group: "Tone",
    params: &[
        ParamSpec::percent("amount", "Amount", 35.0),
        ParamSpec::new("freq", "From", (1500.0, 8000.0), 3200.0, 100.0, "Hz").log(),
    ],
};

struct Exciter {
    sample_rate: f32,
    amount: Ramp,
    before: Biquad,
    after: Biquad,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Exciter {
        sample_rate: context.sample_rate,
        amount: Ramp::new(0.0),
        before: Biquad::default(),
        after: Biquad::default(),
    })
}

impl Effect for Exciter {
    fn configure(&mut self, params: &[f32]) {
        let &[amount, freq] = params else { return };
        self.amount.set(amount / 100.0);
        self.before.set(Shape::HighPass, self.sample_rate, freq, 0.7, 0.0);
        self.after.set(Shape::HighPass, self.sample_rate, freq * 1.3, 0.7, 0.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let high = self.before.next(*x);
            // Lopsided on purpose: even harmonics sound like air rather than fuzz.
            let harmonics = soft_clip(high * 8.0 + 4.0 * high.abs()) * 0.35;
            *x += self.after.next(harmonics) * self.amount.next();
        }
    }

    fn reset(&mut self) {
        self.before.reset();
        self.after.reset();
        self.amount.finish();
    }
}
