use super::{Context, Effect, CONTROL_BLOCK};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{semitones_to_ratio, time_coefficient};
use crate::voice::{Analysis, Grain, Synthesis};
use std::f32::consts::TAU;

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "melody",
    name: "Melody",
    about: "Makes your voice sing a tune while you just talk.",
    group: "Pitch",
    params: &[
        ParamSpec::choice("tune", "Tune", TUNES, 0.0),
        ParamSpec::choice("key", "Key", super::autotune::KEYS, 0.0),
        ParamSpec::new("tempo", "Tempo", (40.0, 240.0), 110.0, 1.0, "bpm"),
        ParamSpec::new("glide", "Glide", (0.0, 400.0), 20.0, 5.0, "ms"),
        ParamSpec::percent("vibrato", "Vibrato", 25.0),
        ParamSpec::new("transpose", "Transpose", (-24.0, 24.0), 0.0, 1.0, "st"),
        ParamSpec::new("formant", "Formant", (-12.0, 12.0), 0.0, 0.1, "st"),
    ],
};

const TUNES: &[&str] = &["Pop", "Sad", "Epic", "Trap", "Lullaby", "Arcade", "Opera", "Staircase"];
/// Semitones above the key, two notes to a beat, in the order of `TUNES`.
const NOTES: [[i8; 16]; 8] = [
    [0, 0, 4, 4, 7, 7, 4, 2, 0, 0, 4, 7, 9, 9, 7, 4],
    [0, 0, 3, 3, 7, 7, 3, 2, 0, 0, 3, 3, 8, 8, 7, 7],
    [0, 0, 0, 7, 7, 7, 8, 8, 10, 10, 8, 7, 3, 3, 2, 2],
    [0, 3, 0, 3, 7, 3, 0, -2, 0, 3, 0, 3, 10, 7, 3, 0],
    [7, 7, 4, 4, 7, 7, 4, 4, 9, 9, 7, 7, 5, 5, 4, 2],
    [0, 4, 7, 12, 7, 4, 0, 4, 5, 9, 12, 14, 12, 9, 5, 9],
    [0, 0, 0, 0, 7, 7, 7, 7, 12, 12, 12, 12, 11, 11, 7, 7],
    [0, 2, 4, 5, 7, 9, 11, 12, 11, 9, 7, 5, 4, 2, 0, 0],
];
/// The tune starts over after a pause this long, so that every sentence begins with its start.
const PAUSE_S: f32 = 0.7;
const SILENCE: f32 = 0.004;
const VIBRATO_HZ: f32 = 5.4;
const VIBRATO_SEMITONES: f32 = 0.6;
/// How far the speaker may drift from the tune's octave before it follows, in semitones.
const LEASH: f32 = 9.0;

struct Melody {
    sample_rate: f32,
    analysis: Analysis,
    synthesis: Synthesis,
    notes: &'static [i8; 16],
    key: f32,
    steps_per_second: f32,
    glide_s: f32,
    vibrato: f32,
    transpose: f32,
    formant: f32,
    /// Seconds since the tune began, and since somebody was last heard.
    clock: f32,
    silent_for: f32,
    /// Time passes in steps of a control block, however the audio is cut up.
    counted: usize,
    loudest: f32,
    singer: Singer,
}

/// Pitches in MIDI numbers.
#[derive(Clone, Copy, Default)]
struct Singer {
    /// The key, in the octave that suits the speaker.
    base: Option<f32>,
    /// Where the speaker's pitch usually is.
    usual: f32,
    /// The note that sounds right now.
    now: Option<f32>,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Melody {
        sample_rate: context.sample_rate,
        analysis: Analysis::new(context.sample_rate),
        synthesis: Synthesis::new(context.sample_rate),
        notes: &NOTES[0],
        key: 0.0,
        steps_per_second: 1.0,
        glide_s: 0.0,
        vibrato: 0.0,
        transpose: 0.0,
        formant: 1.0,
        clock: 0.0,
        silent_for: 0.0,
        counted: 0,
        loudest: 0.0,
        singer: Singer::default(),
    })
}

/// The octave of `key` that lies just below the middle of what is usual, as tunes go up from it.
fn octave_of(key: f32, usual: f32) -> f32 {
    key + 12.0 * ((usual - 4.0 - key) / 12.0).round()
}

impl Melody {
    fn count(&mut self, block: &[f32]) {
        self.loudest = block.iter().fold(self.loudest, |most, x| most.max(x.abs()));
        self.counted += block.len();
        if self.counted < CONTROL_BLOCK {
            return;
        }
        let seconds = self.counted as f32 / self.sample_rate;
        self.silent_for = if self.loudest > SILENCE { 0.0 } else { self.silent_for + seconds };
        self.clock = if self.silent_for > PAUSE_S { 0.0 } else { self.clock + seconds };
        (self.counted, self.loudest) = (0, 0.0);
    }
}

impl Effect for Melody {
    fn configure(&mut self, params: &[f32]) {
        let &[tune, key, tempo, glide, vibrato, transpose, formant] = params else { return };
        self.notes = &NOTES[tune as usize];
        if self.key != key {
            self.key = key;
            self.singer.base = None;
        }
        self.steps_per_second = tempo / 60.0 * 2.0;
        self.glide_s = glide / 1000.0;
        self.vibrato = vibrato / 100.0 * VIBRATO_SEMITONES;
        self.transpose = transpose;
        self.formant = semitones_to_ratio(formant);
    }

    fn process(&mut self, block: &mut [f32]) {
        let step = (self.clock * self.steps_per_second) as usize % self.notes.len();
        let note = f32::from(self.notes[step]);
        let wobble = (self.clock * VIBRATO_HZ * TAU).sin() * self.vibrato;
        let Self { sample_rate, key, glide_s, transpose, formant, .. } = *self;
        self.count(block);
        self.analysis.push(block);
        block.fill(0.0);
        let singer = &mut self.singer;
        self.synthesis.render(&self.analysis, block, formant, |mark| {
            let rate = sample_rate / mark.period;
            let sung = 69.0 + 12.0 * (rate / 440.0).log2();
            let base = match singer.base {
                Some(base) => {
                    singer.usual += (sung - singer.usual) * time_coefficient(1.5, rate);
                    if (singer.usual - 4.0 - base).abs() > LEASH {
                        octave_of(key, singer.usual)
                    } else {
                        base
                    }
                }
                None => {
                    singer.usual = sung;
                    octave_of(key, sung)
                }
            };
            singer.base = Some(base);
            let target = base + note;
            let now = match singer.now {
                Some(now) if glide_s > 0.0 => {
                    now + (target - now) * time_coefficient(glide_s, rate)
                }
                _ => target,
            };
            singer.now = Some(now);
            let shift = now - sung + wobble + transpose;
            Grain { period: mark.period / semitones_to_ratio(shift), formant }
        });
    }

    fn reset(&mut self) {
        self.analysis.reset();
        self.synthesis.reset();
        self.singer = Singer::default();
        (self.clock, self.silent_for) = (0.0, 0.0);
        (self.counted, self.loudest) = (0, 0.0);
    }

    fn latency(&self) -> usize {
        self.analysis.latency()
    }
}
