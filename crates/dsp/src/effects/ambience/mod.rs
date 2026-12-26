//! Synthesised background beds. Nothing here is a recording.

mod beds;

use beds::{Bed, Kit};

use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{db_to_gain, Envelope, OnePole, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "ambience",
    name: "Atmosphere",
    about: "Puts a place behind your voice: rain, static, an engine, a crowd.",
    group: "Atmosphere",
    params: &[
        ParamSpec::choice("place", "Sound", PLACES, 0.0),
        ParamSpec::new("level", "Level", (-60.0, 0.0), -26.0, 1.0, "dB"),
        ParamSpec::new("tone", "Tone", (300.0, 20000.0), 20000.0, 100.0, "Hz").log(),
        ParamSpec::percent("gated", "Only while talking", 0.0),
    ],
};

const PLACES: &[&str] = &[
    "Rain", "Wind", "Radio static", "Vinyl crackle", "Electric hum", "Bubbles", "Engine", "Crowd",
    "Campfire", "Night",
];

struct Ambience {
    sample_rate: f32,
    kit: Box<Kit>,
    bed: Bed,
    level: Ramp,
    tone: OnePole,
    gated: Ramp,
    voice: Envelope,
    open: OnePole,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    let rate = context.sample_rate;
    Box::new(Ambience {
        sample_rate: rate,
        kit: Box::new(Kit::new(rate, context.channel)),
        bed: Bed::Rain,
        level: Ramp::new(0.0),
        tone: OnePole::default(),
        gated: Ramp::new(0.0),
        voice: Envelope::new(rate, 0.002, 0.15),
        open: OnePole::new(rate, 12.0),
    })
}

impl Effect for Ambience {
    fn configure(&mut self, params: &[f32]) {
        let &[place, level, tone, gated] = params else { return };
        self.bed = Bed::ALL[place as usize];
        self.level.set(db_to_gain(level));
        self.tone.set(self.sample_rate, tone);
        self.gated.set(gated / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let bed = self.tone.low(self.kit.next(self.bed));
            let talking = if self.voice.next(*x) > 0.01 { 1.0 } else { 0.0 };
            let open = self.open.low(talking);
            let presence = 1.0 + (open - 1.0) * self.gated.next();
            *x += bed * presence * self.level.next();
        }
    }

    fn reset(&mut self) {
        self.voice.reset();
        self.open.reset();
        self.tone.reset();
        self.level.finish();
        self.gated.finish();
    }
}
