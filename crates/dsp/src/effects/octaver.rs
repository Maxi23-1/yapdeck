use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::Ramp;
use crate::voice::{Analysis, Grain, Synthesis};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "octaver",
    name: "Octaver",
    about: "Stacks copies of your voice one or two octaves away.",
    group: "Pitch",
    params: &[
        ParamSpec::percent("up", "Octave up", 0.0),
        ParamSpec::percent("dry", "Your voice", 100.0),
        ParamSpec::percent("down", "Octave down", 70.0),
        ParamSpec::percent("sub", "Two octaves down", 0.0),
    ],
};

/// Period multiplier and formant ratio of the up, down and sub copies.
const COPIES: [(f32, f32); 3] = [(0.5, 1.06), (2.0, 0.94), (4.0, 0.84)];

struct Octaver {
    analysis: Analysis,
    copies: [(Synthesis, Ramp); 3],
    dry: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Octaver {
        analysis: Analysis::new(context.sample_rate),
        copies: std::array::from_fn(|_| (Synthesis::new(context.sample_rate), Ramp::new(0.0))),
        dry: Ramp::new(1.0),
    })
}

impl Effect for Octaver {
    fn configure(&mut self, params: &[f32]) {
        let &[up, dry, down, sub] = params else { return };
        self.dry.set(dry / 100.0);
        for ((_, level), percent) in self.copies.iter_mut().zip([up, down, sub]) {
            level.set(percent / 100.0);
        }
    }

    fn process(&mut self, block: &mut [f32]) {
        self.analysis.push(block);
        let start = self.analysis.block_start(block.len());
        for (i, x) in block.iter_mut().enumerate() {
            *x = self.analysis.dry(start + i as i64) * self.dry.next();
        }
        for ((synthesis, level), (stretch, formant)) in self.copies.iter_mut().zip(COPIES) {
            if level.is_silent() {
                continue;
            }
            let mut voice = [0.0; super::CONTROL_BLOCK];
            let voice = &mut voice[..block.len()];
            synthesis.render(&self.analysis, voice, formant, |mark| Grain {
                period: mark.period * stretch,
                formant,
            });
            for (y, v) in block.iter_mut().zip(voice.iter()) {
                *y += v * level.next();
            }
        }
    }

    fn reset(&mut self) {
        self.analysis.reset();
        self.dry.finish();
        for (synthesis, level) in &mut self.copies {
            synthesis.reset();
            level.finish();
        }
    }

    fn latency(&self) -> usize {
        self.analysis.latency()
    }
}
