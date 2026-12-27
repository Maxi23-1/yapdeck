use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{semitones_to_ratio, time_coefficient};
use crate::voice::{Analysis, Grain, Synthesis};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "autotune",
    name: "Autotune",
    about: "Pulls your voice onto the nearest note of a scale.",
    group: "Pitch",
    params: &[
        ParamSpec::choice("key", "Key", KEYS, 0.0),
        ParamSpec::choice("scale", "Scale", SCALES, 2.0),
        ParamSpec::new("speed", "Glide", (0.0, 400.0), 10.0, 5.0, "ms"),
        ParamSpec::percent("amount", "Amount", 100.0),
        ParamSpec::new("transpose", "Transpose", (-24.0, 24.0), 0.0, 1.0, "st"),
        ParamSpec::new("formant", "Formant", (-12.0, 12.0), 0.0, 0.1, "st"),
    ],
};

pub(super) const KEYS: &[&str] = &["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const SCALES: &[&str] = &["Chromatic", "Major", "Minor", "Pentatonic", "Blues", "Octaves"];
/// Allowed semitones above the key, one bit each, in the order of `SCALES`.
const SCALE_NOTES: [u16; 6] = [
    0b1111_1111_1111,
    0b1010_1011_0101,
    0b0101_1010_1101,
    0b0010_1001_0101,
    0b0100_1110_1001,
    0b0000_0000_0001,
];
/// A neighbouring note has to be this much closer before the target moves, in semitones.
const STICKINESS: f32 = 0.2;

struct Autotune {
    sample_rate: f32,
    analysis: Analysis,
    synthesis: Synthesis,
    key: usize,
    notes: u16,
    glide_s: f32,
    amount: f32,
    transpose: f32,
    formant: f32,
    tuner: Tuner,
}

/// Which note is being sung, in MIDI numbers.
#[derive(Clone, Copy, Default)]
struct Tuner {
    target: Option<f32>,
    /// Current offset from the sung pitch, in semitones.
    correction: f32,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Autotune {
        sample_rate: context.sample_rate,
        analysis: Analysis::new(context.sample_rate),
        synthesis: Synthesis::new(context.sample_rate),
        key: 0,
        notes: SCALE_NOTES[0],
        glide_s: 0.0,
        amount: 1.0,
        transpose: 0.0,
        formant: 1.0,
        tuner: Tuner::default(),
    })
}

fn nearest_note(note: f32, key: usize, notes: u16, held: Option<f32>) -> f32 {
    let allowed = |n: i32| notes >> (n - key as i32).rem_euclid(12) & 1 == 1;
    let centre = note.round() as i32;
    let nearest = (centre - 12..=centre + 12)
        .filter(|&n| allowed(n))
        .map(|n| n as f32)
        .min_by(|a, b| (a - note).abs().total_cmp(&(b - note).abs()))
        .unwrap_or(note);
    match held {
        Some(held)
            if allowed(held as i32)
                && (held - note).abs() < (nearest - note).abs() + STICKINESS =>
        {
            held
        }
        _ => nearest,
    }
}

impl Effect for Autotune {
    fn configure(&mut self, params: &[f32]) {
        let &[key, scale, speed, amount, transpose, formant] = params else { return };
        self.key = key as usize;
        self.notes = SCALE_NOTES[scale as usize];
        self.glide_s = speed / 1000.0;
        self.amount = amount / 100.0;
        self.transpose = transpose;
        self.formant = semitones_to_ratio(formant);
    }

    fn process(&mut self, block: &mut [f32]) {
        self.analysis.push(block);
        block.fill(0.0);
        let Self { sample_rate, key, notes, glide_s, amount, transpose, formant, .. } = *self;
        let tuner = &mut self.tuner;
        self.synthesis.render(&self.analysis, block, formant, |mark| {
            let sung = 69.0 + 12.0 * (sample_rate / mark.period / 440.0).log2();
            let target = nearest_note(sung, key, notes, tuner.target);
            let wanted = (target - sung) * amount;
            let blend = if tuner.target.is_some() && glide_s > 0.0 {
                time_coefficient(glide_s, sample_rate / mark.period)
            } else {
                1.0
            };
            tuner.target = Some(target);
            tuner.correction += (wanted - tuner.correction) * blend;
            let shift = tuner.correction + transpose;
            Grain { period: mark.period / semitones_to_ratio(shift), formant }
        });
    }

    fn reset(&mut self) {
        self.analysis.reset();
        self.synthesis.reset();
        self.tuner = Tuner::default();
    }

    fn latency(&self) -> usize {
        self.analysis.latency()
    }
}
