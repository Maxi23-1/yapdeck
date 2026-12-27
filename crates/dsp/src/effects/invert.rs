use std::f32::consts::TAU;

use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{db_to_gain, Filter, Lfo, Ramp, Shape};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "invert",
    name: "Invert",
    about: "Turns your voice upside down: what is high becomes low, and the other way round.",
    group: "Dirt",
    params: &[
        ParamSpec::choice("what", "What", &["Tones", "Wave"], 0.0),
        ParamSpec::new("mirror", "Mirror", (1000.0, 8000.0), 3000.0, 50.0, "Hz").log(),
        ParamSpec::percent("mix", "Mix", 100.0),
    ],
};

/// Rumble and hum end up as a whistle at the mirror, so they are not let in.
const LOW_CUT_HZ: f32 = 140.0;
/// Q values that turn four cascaded low-passes into an eighth-order Butterworth.
const BUTTERWORTH_8: [f32; 4] = [0.509_796, 0.601_345, 0.899_976, 2.562_915];
/// The loud low end of a voice lands where ears are most sensitive.
const LEVEL_DB: f32 = -3.0;

struct Invert {
    sample_rate: f32,
    low_cut: [Filter; 2],
    /// Whatever lies beyond the mirror would fold back into the result.
    high_cut: [Filter; 4],
    quadrature: Quadrature,
    mirror: Lfo,
    /// Flips the wave itself. It has no mix: half of it would be silence.
    flips: bool,
    mix: Ramp,
    level: f32,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Invert {
        sample_rate: context.sample_rate,
        low_cut: Filter::BUTTERWORTH_4
            .map(|q| Filter::new(Shape::HighPass, context.sample_rate, LOW_CUT_HZ, q, 0.0)),
        high_cut: [Filter::default(); 4],
        quadrature: Quadrature::default(),
        mirror: Lfo::default(),
        flips: false,
        mix: Ramp::new(1.0),
        level: db_to_gain(LEVEL_DB),
    })
}

impl Effect for Invert {
    fn configure(&mut self, params: &[f32]) {
        let &[what, mirror, mix] = params else { return };
        self.flips = what == 1.0;
        self.mirror.set(self.sample_rate, mirror);
        for (filter, q) in self.high_cut.iter_mut().zip(BUTTERWORTH_8) {
            filter.set(Shape::LowPass, self.sample_rate, 0.93 * mirror, q, 0.0);
        }
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        if self.flips {
            block.iter_mut().for_each(|x| *x = -*x);
            return;
        }
        for x in block {
            let inside = self.low_cut.iter_mut().fold(*x, |x, filter| filter.next(x));
            let inside = self.high_cut.iter_mut().fold(inside, |x, filter| filter.next(x));
            // A ring modulator gives the sum and the difference of two tones. With the voice in
            // two versions a quarter turn apart, the sums cancel and only the mirror image stays.
            let (straight, turned) = self.quadrature.next(inside);
            let (sin, cos) = (self.mirror.advance() * TAU).sin_cos();
            let mirrored = (straight * cos - turned * sin) * self.level;
            *x += (mirrored - *x) * self.mix.next();
        }
    }

    fn reset(&mut self) {
        self.low_cut.iter_mut().chain(&mut self.high_cut).for_each(Filter::reset);
        self.quadrature = Quadrature::default();
        self.mix.finish();
    }
}

/// Splits a signal into two that are 90 degrees apart at every frequency that matters, with two
/// chains of all-pass filters (coefficients by Olli Niemitalo).
#[derive(Default)]
struct Quadrature {
    straight: [TwoStepAllpass; 4],
    turned: [TwoStepAllpass; 4],
    last: f32,
}

impl Quadrature {
    const STRAIGHT: [f32; 4] = [0.479_400_86, 0.876_218_5, 0.976_597_6, 0.997_499_26];
    const TURNED: [f32; 4] = [0.161_758_5, 0.733_028_94, 0.945_349_7, 0.990_599_15];

    #[inline]
    fn next(&mut self, x: f32) -> (f32, f32) {
        let run = |chain: &mut [TwoStepAllpass; 4], coefficients: [f32; 4]| {
            chain.iter_mut().zip(coefficients).fold(x, |x, (stage, c)| stage.next(x, c))
        };
        let straight = run(&mut self.straight, Self::STRAIGHT);
        let turned = run(&mut self.turned, Self::TURNED);
        (std::mem::replace(&mut self.last, straight), turned)
    }
}

#[derive(Clone, Copy, Default)]
struct TwoStepAllpass {
    x: [f32; 2],
    y: [f32; 2],
}

impl TwoStepAllpass {
    #[inline]
    fn next(&mut self, x: f32, c: f32) -> f32 {
        let y = c * (x + self.y[1]) - self.x[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}
