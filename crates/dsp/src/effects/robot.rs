use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::semitones_to_ratio;
use crate::voice::{Analysis, Grain, Synthesis};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "robot",
    name: "Robot",
    about: "Holds your voice on one single note, no matter how you speak.",
    group: "Pitch",
    params: &[
        ParamSpec::new("note", "Note", (40.0, 500.0), 110.0, 1.0, "Hz").log(),
        ParamSpec::new("formant", "Formant", (-12.0, 12.0), 0.0, 0.1, "st"),
        ParamSpec::percent("flatness", "Flatness", 100.0),
    ],
};

struct Robot {
    sample_rate: f32,
    analysis: Analysis,
    synthesis: Synthesis,
    note: f32,
    formant: f32,
    flatness: f32,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Robot {
        sample_rate: context.sample_rate,
        analysis: Analysis::new(context.sample_rate),
        synthesis: Synthesis::new(context.sample_rate),
        note: 110.0,
        formant: 1.0,
        flatness: 1.0,
    })
}

impl Effect for Robot {
    fn configure(&mut self, params: &[f32]) {
        let &[note, formant, flatness] = params else { return };
        self.note = note;
        self.formant = semitones_to_ratio(formant);
        self.flatness = flatness / 100.0;
    }

    fn process(&mut self, block: &mut [f32]) {
        self.analysis.push(block);
        block.fill(0.0);
        let Self { sample_rate, note, formant, flatness, .. } = *self;
        let flat = sample_rate / note;
        self.synthesis.render(&self.analysis, block, formant, |mark| Grain {
            period: mark.period * (flat / mark.period).powf(flatness),
            formant,
        });
    }

    fn reset(&mut self) {
        self.analysis.reset();
        self.synthesis.reset();
    }

    fn latency(&self) -> usize {
        self.analysis.latency()
    }
}
