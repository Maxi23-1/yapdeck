use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{db_to_gain, Envelope, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "compressor",
    name: "Compressor",
    about: "Evens out loud and quiet moments.",
    group: "Dynamics",
    params: &[
        ParamSpec::new("threshold", "Threshold", (-60.0, 0.0), -24.0, 1.0, "dB"),
        ParamSpec::new("ratio", "Ratio", (1.0, 20.0), 4.0, 0.1, ":1").log(),
        ParamSpec::new("attack", "Attack", (0.1, 100.0), 5.0, 0.1, "ms").log(),
        ParamSpec::new("release", "Release", (10.0, 1000.0), 120.0, 10.0, "ms").log(),
        ParamSpec::new("makeup", "Make-up gain", (0.0, 30.0), 6.0, 0.5, "dB"),
    ],
};

const KNEE_DB: f32 = 6.0;

struct Compressor {
    sample_rate: f32,
    level: Envelope,
    threshold: Ramp,
    slope: Ramp,
    makeup: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Compressor {
        sample_rate: context.sample_rate,
        level: Envelope::default(),
        threshold: Ramp::new(0.0),
        slope: Ramp::new(0.0),
        makeup: Ramp::new(1.0),
    })
}

impl Effect for Compressor {
    fn configure(&mut self, params: &[f32]) {
        let &[threshold, ratio, attack, release, makeup] = params else { return };
        self.threshold.set(threshold);
        self.slope.set(1.0 - 1.0 / ratio);
        self.level.set(self.sample_rate, attack / 1000.0, release / 1000.0);
        self.makeup.set(db_to_gain(makeup));
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let level = self.level.next(*x);
            let over = 20.0 * level.max(1e-6).log10() - self.threshold.next();
            let slope = self.slope.next();
            let reduction = if over <= -KNEE_DB / 2.0 {
                0.0
            } else if over < KNEE_DB / 2.0 {
                (over + KNEE_DB / 2.0).powi(2) / (2.0 * KNEE_DB)
            } else {
                over
            };
            let gain = if reduction > 0.0 { db_to_gain(-reduction * slope) } else { 1.0 };
            *x *= gain * self.makeup.next();
        }
    }

    fn reset(&mut self) {
        self.level.reset();
        self.threshold.finish();
        self.slope.finish();
        self.makeup.finish();
    }
}
