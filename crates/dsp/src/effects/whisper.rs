use super::bands::{BandTransfer, BANDS};
use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{db_to_gain, semitones_to_ratio, Noise, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "whisper",
    name: "Whisper",
    about: "Replaces your vocal cords with air.",
    group: "Voice",
    params: &[
        ParamSpec::percent("amount", "Amount", 100.0),
        ParamSpec::percent("air", "Air", 50.0),
        ParamSpec::new("formant", "Formant", (-12.0, 12.0), 0.0, 0.1, "st"),
        ParamSpec::new("smear", "Smear", (3.0, 200.0), 8.0, 1.0, "ms").log(),
    ],
};

struct Whisper {
    bands: BandTransfer,
    noise: Noise,
    air: Ramp,
    amount: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Whisper {
        bands: BandTransfer::new(context.sample_rate),
        noise: Noise::new(23 + context.channel as u32),
        air: Ramp::new(0.0),
        amount: Ramp::new(1.0),
    })
}

impl Effect for Whisper {
    fn configure(&mut self, params: &[f32]) {
        let &[amount, air, formant, smear] = params else { return };
        self.bands.configure(smear / 1000.0, semitones_to_ratio(formant));
        // Whispered speech has almost no energy where the vocal cords would be.
        for (i, gain) in self.bands.tilt.iter_mut().enumerate() {
            let position = i as f32 / (BANDS as f32 - 1.0);
            let low_loss = -22.0 * (1.0 - position / 0.35).max(0.0);
            *gain = db_to_gain(low_loss + position * (4.0 + 0.1 * air));
        }
        self.air.set(0.5 + air / 100.0);
        self.amount.set(amount / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let wet = self.bands.next(*x, self.noise.white(), self.air.next());
            *x += (wet - *x) * self.amount.next();
        }
    }

    fn reset(&mut self) {
        self.bands.reset();
        self.air.finish();
        self.amount.finish();
    }
}
