use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{semitones_to_ratio, Lfo, Ramp};
use crate::voice::{Analysis, Grain, Synthesis};

const VOICES: usize = 4;

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "harmonizer",
    name: "Harmonizer",
    about: "Adds up to four extra singers at intervals you choose.",
    group: "Pitch",
    params: &[
        ParamSpec::new("voices", "Voices", (1.0, 4.0), 2.0, 1.0, ""),
        ParamSpec::new("voice1", "Voice 1", (-24.0, 24.0), 4.0, 0.1, "st"),
        ParamSpec::new("voice2", "Voice 2", (-24.0, 24.0), 7.0, 0.1, "st"),
        ParamSpec::new("voice3", "Voice 3", (-24.0, 24.0), 12.0, 0.1, "st"),
        ParamSpec::new("voice4", "Voice 4", (-24.0, 24.0), -12.0, 0.1, "st"),
        ParamSpec::new("formant", "Formant", (-12.0, 12.0), 0.0, 0.1, "st"),
        ParamSpec::percent("drift", "Looseness", 30.0),
        ParamSpec::percent("dry", "Your voice", 100.0),
        ParamSpec::percent("wet", "Added voices", 70.0),
    ],
};

/// Slow pitch drift of each singer, so they never lock together.
const DRIFT_HZ: [f32; VOICES] = [0.71, 0.93, 1.17, 0.57];
const DRIFT_SEMITONES: f32 = 0.35;
/// Singers are slightly different people.
const FORMANT_OFFSET: [f32; VOICES] = [0.6, -0.5, 1.0, -0.9];

struct Harmonizer {
    analysis: Analysis,
    singers: [Singer; VOICES],
    drift: f32,
    dry: Ramp,
}

struct Singer {
    synthesis: Synthesis,
    lfo: Lfo,
    /// Current pitch drift at full looseness, in semitones.
    wander: f32,
    interval: f32,
    formant: f32,
    level: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    let rate = context.sample_rate;
    Box::new(Harmonizer {
        analysis: Analysis::new(rate),
        singers: std::array::from_fn(|i| {
            let mut lfo = Lfo::at(i as f32 * 0.29);
            lfo.set(rate, DRIFT_HZ[i]);
            Singer {
                synthesis: Synthesis::new(rate),
                lfo,
                wander: 0.0,
                interval: 0.0,
                formant: 1.0,
                level: Ramp::new(0.0),
            }
        }),
        drift: 0.0,
        dry: Ramp::new(1.0),
    })
}

impl Effect for Harmonizer {
    fn configure(&mut self, params: &[f32]) {
        let &[voices, i1, i2, i3, i4, formant, drift, dry, wet] = params else { return };
        self.drift = drift / 100.0;
        self.dry.set(dry / 100.0);
        let intervals = [i1, i2, i3, i4];
        for (i, singer) in self.singers.iter_mut().enumerate() {
            singer.interval = intervals[i];
            // Singers far from the original also grow or shrink a little.
            let own = FORMANT_OFFSET[i] * self.drift + intervals[i] * 0.12;
            singer.formant = semitones_to_ratio((formant + own).clamp(-12.0, 12.0));
            let present = (voices - i as f32).clamp(0.0, 1.0);
            singer.level.set(present * wet / 100.0 / voices.sqrt());
        }
    }

    fn process(&mut self, block: &mut [f32]) {
        self.analysis.push(block);
        let start = self.analysis.block_start(block.len());
        for (i, x) in block.iter_mut().enumerate() {
            *x = self.analysis.dry(start + i as i64) * self.dry.next();
        }
        for singer in &mut self.singers {
            if self.analysis.block_starts_at_tick(block.len()) {
                singer.wander = singer.lfo.sine_over(super::CONTROL_BLOCK) * DRIFT_SEMITONES;
            }
            if singer.level.is_silent() {
                continue;
            }
            let ratio = semitones_to_ratio(singer.interval + singer.wander * self.drift);
            let formant = singer.formant;
            let mut voice = [0.0; super::CONTROL_BLOCK];
            let voice = &mut voice[..block.len()];
            singer.synthesis.render(&self.analysis, voice, formant, |mark| Grain {
                period: mark.period / ratio,
                formant,
            });
            for (y, v) in block.iter_mut().zip(voice.iter()) {
                *y += v * singer.level.next();
            }
        }
    }

    fn reset(&mut self) {
        self.analysis.reset();
        self.dry.finish();
        for singer in &mut self.singers {
            singer.synthesis.reset();
            singer.level.finish();
        }
    }

    fn latency(&self) -> usize {
        self.analysis.latency()
    }
}
