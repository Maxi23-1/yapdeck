use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{soft_clip, DcBlock, DelayLine, OnePole, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "resonator",
    name: "Resonator",
    about: "Puts your voice inside a pipe, a can or a bucket.",
    group: "Tone",
    params: &[
        ParamSpec::new("note", "Size", (40.0, 1500.0), 180.0, 1.0, "Hz").log(),
        ParamSpec::percent("ring", "Ring", 70.0),
        ParamSpec::new("damping", "Damping", (500.0, 16000.0), 5000.0, 100.0, "Hz").log(),
        ParamSpec::choice("shape", "Shape", &["Open pipe", "Closed pipe"], 0.0),
        ParamSpec::percent("mix", "Mix", 60.0),
    ],
};

const LOWEST_HZ: f32 = 40.0;

struct Resonator {
    sample_rate: f32,
    line: DelayLine,
    length: Ramp,
    feedback: Ramp,
    damping: OnePole,
    dc: DcBlock,
    mix: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Resonator {
        sample_rate: context.sample_rate,
        line: DelayLine::new((context.sample_rate / LOWEST_HZ) as usize + 8),
        length: Ramp::new(100.0),
        feedback: Ramp::new(0.0),
        damping: OnePole::default(),
        dc: DcBlock::new(context.sample_rate),
        mix: Ramp::new(1.0),
    })
}

impl Effect for Resonator {
    fn configure(&mut self, params: &[f32]) {
        let &[note, ring, damping, shape, mix] = params else { return };
        let closed = shape > 0.5;
        // A closed pipe reflects upside down, so it sounds an octave lower for its length.
        let note = if closed { note * 2.0 } else { note };
        self.length.set(self.sample_rate / note);
        let feedback = 0.97 * (ring / 100.0).sqrt();
        self.feedback.set(if closed { -feedback } else { feedback });
        self.damping.set(self.sample_rate, damping);
        self.mix.set(mix / 100.0);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            let echo = self.damping.low(self.line.read(self.length.next()));
            let feedback = self.feedback.next();
            let ringing = self.dc.next(*x + echo * feedback);
            self.line.push(2.0 * soft_clip(0.5 * ringing));
            // Keeps the loudness of the ringing independent of how long it rings.
            let wet = ringing * (1.0 - feedback * feedback).sqrt() * 1.4;
            *x += (wet - *x) * self.mix.next();
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        self.damping.reset();
        self.dc.reset();
        self.length.finish();
        self.feedback.finish();
        self.mix.finish();
    }
}
