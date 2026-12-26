use std::f32::consts::FRAC_PI_2;

use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{db_to_gain, soft_clip, DcBlock, DelayLine, OnePole, Oversampler, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "distortion",
    name: "Distortion",
    about: "Overdrives your voice, from warm to destroyed.",
    group: "Dirt",
    params: &[
        ParamSpec::choice("shape", "Shape", &["Warm", "Hard", "Fuzz", "Fold"], 0.0),
        ParamSpec::new("drive", "Drive", (0.0, 50.0), 18.0, 0.5, "dB"),
        ParamSpec::new("tone", "Tone", (500.0, 20000.0), 7000.0, 100.0, "Hz").log(),
        ParamSpec::percent("mix", "Mix", 100.0),
    ],
};

#[derive(Clone, Copy)]
enum Curve {
    Warm,
    Hard,
    Fuzz,
    Fold,
}

struct Distortion {
    sample_rate: f32,
    curve: Curve,
    drive: Ramp,
    level: Ramp,
    oversampler: Oversampler,
    tone: [OnePole; 2],
    dc: DcBlock,
    dry: DelayLine,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Distortion {
        sample_rate: context.sample_rate,
        curve: Curve::Warm,
        drive: Ramp::new(1.0),
        level: Ramp::new(1.0),
        oversampler: Oversampler::new(),
        tone: [OnePole::default(); 2],
        dc: DcBlock::new(context.sample_rate),
        dry: DelayLine::new(Oversampler::LATENCY),
        mix: Ramp::new(1.0),
    })
}

fn bend(curve: Curve, x: f32) -> f32 {
    match curve {
        // Slightly lopsided, like a valve.
        Curve::Warm => soft_clip(x + 0.12 * x * x / (1.0 + x * x)),
        Curve::Hard => x.clamp(-1.0, 1.0),
        Curve::Fuzz => {
            let square = x / (0.08 + x.abs());
            if x > 0.0 {
                square
            } else {
                0.7 * square
            }
        }
        Curve::Fold => (x * FRAC_PI_2).sin(),
    }
}

impl Effect for Distortion {
    fn configure(&mut self, params: &[f32]) {
        let &[shape, drive, tone, mix] = params else { return };
        self.curve = [Curve::Warm, Curve::Hard, Curve::Fuzz, Curve::Fold][shape as usize];
        self.drive.set(db_to_gain(drive));
        // Speech sits around -20 dBFS; this keeps it about as loud at every drive setting.
        let typical = 0.14;
        let driven = bend(self.curve, typical * db_to_gain(drive)).abs().max(0.3);
        self.level.set((typical / driven).min(1.0));
        for filter in &mut self.tone {
            filter.set(self.sample_rate, tone);
        }
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        let curve = self.curve;
        for x in block {
            self.dry.push(*x);
            let driven = *x * self.drive.next();
            let bent = self.dc.next(self.oversampler.next(driven, |x| bend(curve, x)));
            let toned = self.tone.iter_mut().fold(bent, |x, filter| filter.low(x));
            let dry = self.dry.tap(Oversampler::LATENCY);
            *x = dry + (toned * self.level.next() - dry) * self.mix.next();
        }
    }

    fn reset(&mut self) {
        self.oversampler.reset();
        self.tone.iter_mut().for_each(OnePole::reset);
        self.dc.reset();
        self.dry.clear();
        self.drive.finish();
        self.level.finish();
        self.mix.finish();
    }

    fn latency(&self) -> usize {
        Oversampler::LATENCY
    }
}
