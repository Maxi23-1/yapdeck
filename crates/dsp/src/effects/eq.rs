use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{Biquad, Shape};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "eq",
    name: "Equalizer",
    about: "Shapes bass, middle and treble.",
    group: "Tone",
    params: &[
        ParamSpec::new("low_cut", "Low cut", (20.0, 2000.0), 20.0, 1.0, "Hz").log(),
        ParamSpec::new("bass", "Bass", (-24.0, 24.0), 0.0, 0.5, "dB"),
        ParamSpec::new("mid_freq", "Middle", (150.0, 8000.0), 1000.0, 10.0, "Hz").log(),
        ParamSpec::new("mid", "Middle gain", (-24.0, 24.0), 0.0, 0.5, "dB"),
        ParamSpec::new("width", "Middle width", (0.3, 8.0), 1.0, 0.1, "Q").log(),
        ParamSpec::new("treble", "Treble", (-24.0, 24.0), 0.0, 0.5, "dB"),
        ParamSpec::new("high_cut", "High cut", (200.0, 20000.0), 20000.0, 10.0, "Hz").log(),
    ],
};

const BASS_HZ: f32 = 180.0;
const TREBLE_HZ: f32 = 4_500.0;
/// The cuts are transparent at the end of their ranges.
const LOW_CUT_OFF: f32 = 21.0;
const HIGH_CUT_OFF: f32 = 19_500.0;

struct Eq {
    sample_rate: f32,
    low_cut: Biquad,
    bass: Biquad,
    middle: Biquad,
    treble: Biquad,
    high_cut: Biquad,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Eq {
        sample_rate: context.sample_rate,
        low_cut: Biquad::default(),
        bass: Biquad::default(),
        middle: Biquad::default(),
        treble: Biquad::default(),
        high_cut: Biquad::default(),
    })
}

impl Effect for Eq {
    fn configure(&mut self, params: &[f32]) {
        let &[low_cut, bass, mid_freq, mid, width, treble, high_cut] = params else { return };
        let rate = self.sample_rate;
        let q = Biquad::BUTTERWORTH_2;
        if low_cut > LOW_CUT_OFF {
            self.low_cut.set(Shape::HighPass, rate, low_cut, q, 0.0);
        } else {
            self.low_cut.bypass();
        }
        if high_cut < HIGH_CUT_OFF {
            self.high_cut.set(Shape::LowPass, rate, high_cut, q, 0.0);
        } else {
            self.high_cut.bypass();
        }
        self.bass.set(Shape::LowShelf, rate, BASS_HZ, q, bass);
        self.middle.set(Shape::Peak, rate, mid_freq, width, mid);
        self.treble.set(Shape::HighShelf, rate, TREBLE_HZ, q, treble);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let y = self.bass.next(self.low_cut.next(*x));
            *x = self.high_cut.next(self.treble.next(self.middle.next(y)));
        }
    }

    fn reset(&mut self) {
        for filter in [
            &mut self.low_cut,
            &mut self.bass,
            &mut self.middle,
            &mut self.treble,
            &mut self.high_cut,
        ] {
            filter.reset();
        }
    }
}
