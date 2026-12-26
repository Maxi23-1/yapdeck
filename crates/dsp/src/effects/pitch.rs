use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{semitones_to_ratio, Ramp};
use crate::voice::{Analysis, Grain, Synthesis};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "pitch",
    name: "Pitch and formant",
    about: "Moves how high you speak and how big you sound, separately.",
    group: "Pitch",
    params: &[
        ParamSpec::new("pitch", "Pitch", (-24.0, 24.0), 0.0, 0.1, "st"),
        ParamSpec::new("formant", "Formant", (-12.0, 12.0), 0.0, 0.1, "st"),
    ],
};

struct Pitch {
    analysis: Analysis,
    synthesis: Synthesis,
    ratio: f32,
    formant: f32,
    /// 0 plays the delayed input untouched, which is what "no change" should sound like.
    shifted: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Pitch {
        analysis: Analysis::new(context.sample_rate),
        synthesis: Synthesis::new(context.sample_rate),
        ratio: 1.0,
        formant: 1.0,
        shifted: Ramp::new(0.0),
    })
}

impl Effect for Pitch {
    fn configure(&mut self, params: &[f32]) {
        let &[pitch, formant] = params else { return };
        self.ratio = semitones_to_ratio(pitch);
        self.formant = semitones_to_ratio(formant);
        let neutral = pitch.abs() < 0.02 && formant.abs() < 0.02;
        self.shifted.set(if neutral { 0.0 } else { 1.0 });
    }

    fn process(&mut self, block: &mut [f32]) {
        self.analysis.push(block);
        let start = self.analysis.block_start(block.len());
        block.fill(0.0);
        let (ratio, formant) = (self.ratio, self.formant);
        self.synthesis.render(&self.analysis, block, formant, |mark| Grain {
            period: mark.period / ratio,
            formant,
        });
        for (i, y) in block.iter_mut().enumerate() {
            let dry = self.analysis.dry(start + i as i64);
            *y = dry + (*y - dry) * self.shifted.next();
        }
    }

    fn reset(&mut self) {
        self.analysis.reset();
        self.synthesis.reset();
        self.shifted.finish();
    }

    fn latency(&self) -> usize {
        self.analysis.latency()
    }
}
