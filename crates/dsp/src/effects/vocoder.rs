use super::bands::BandTransfer;
use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{semitones_to_ratio, Noise, Oscillator, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "vocoder",
    name: "Vocoder",
    about: "Lets a synthesizer say your words.",
    group: "Voice",
    params: &[
        ParamSpec::choice("carrier", "Synth", CARRIERS, 0.0),
        ParamSpec::new("note", "Note", (30.0, 600.0), 110.0, 1.0, "Hz").log(),
        ParamSpec::new("formant", "Formant", (-12.0, 12.0), 0.0, 0.1, "st"),
        ParamSpec::new("response", "Response", (2.0, 200.0), 8.0, 1.0, "ms").log(),
        ParamSpec::percent("sibilance", "Consonants", 60.0),
        ParamSpec::percent("mix", "Mix", 100.0),
    ],
};

const CARRIERS: &[&str] =
    &["Saw", "Square", "Noise", "Major chord", "Minor chord", "Fifths", "Unison"];
const OSCILLATORS: usize = 4;
/// Semitones above the note for each oscillator.
const TUNINGS: [[f32; OSCILLATORS]; 7] = [
    [0.0, 0.0, 0.0, 0.0],
    [0.0, 0.0, 0.0, 0.0],
    [0.0, 0.0, 0.0, 0.0],
    [0.0, 4.0, 7.0, 12.0],
    [0.0, 3.0, 7.0, 12.0],
    [0.0, 7.0, 12.0, 19.0],
    [0.0, 0.11, -0.13, 12.05],
];

#[derive(Clone, Copy, PartialEq)]
enum Carrier {
    Saw,
    Square,
    Noise,
    Stack,
}

struct Vocoder {
    sample_rate: f32,
    bands: BandTransfer,
    carrier: Carrier,
    oscillators: [Oscillator; OSCILLATORS],
    noise: Noise,
    sibilance: Ramp,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Vocoder {
        sample_rate: context.sample_rate,
        bands: BandTransfer::new(context.sample_rate),
        carrier: Carrier::Saw,
        oscillators: std::array::from_fn(|i| Oscillator::at(i as f32 * 0.37 % 1.0)),
        noise: Noise::new(5 + context.channel as u32),
        sibilance: Ramp::new(0.0),
        mix: Ramp::new(1.0),
    })
}

impl Effect for Vocoder {
    fn configure(&mut self, params: &[f32]) {
        let &[carrier, note, formant, response, sibilance, mix] = params else { return };
        let carrier = carrier as usize;
        self.carrier = match carrier {
            0 => Carrier::Saw,
            1 => Carrier::Square,
            2 => Carrier::Noise,
            _ => Carrier::Stack,
        };
        for (oscillator, interval) in self.oscillators.iter_mut().zip(TUNINGS[carrier]) {
            oscillator.set(self.sample_rate, note * semitones_to_ratio(interval));
        }
        self.bands.configure(response / 1000.0, semitones_to_ratio(formant));
        self.sibilance.set(sibilance / 100.0);
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let carrier = match self.carrier {
                Carrier::Saw => self.oscillators[0].saw(),
                Carrier::Square => self.oscillators[0].square(),
                Carrier::Noise => self.noise.white(),
                Carrier::Stack => {
                    0.5 * self.oscillators.iter_mut().map(Oscillator::saw).sum::<f32>()
                }
            };
            let wet = self.bands.next(*x, carrier, self.sibilance.next());
            *x += (wet - *x) * self.mix.next();
        }
    }

    fn reset(&mut self) {
        self.bands.reset();
        self.sibilance.finish();
        self.mix.finish();
    }
}
