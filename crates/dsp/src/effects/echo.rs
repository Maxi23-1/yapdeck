use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{space_mix, soft_clip, time_coefficient, DelayLine, OnePole, Ramp};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "echo",
    name: "Echo",
    about: "Repeats what you say, darker each time.",
    group: "Space",
    params: &[
        ParamSpec::new("time", "Time", (20.0, 1500.0), 320.0, 5.0, "ms").log(),
        ParamSpec::percent("feedback", "Feedback", 40.0),
        ParamSpec::new("tone", "Tone", (400.0, 16000.0), 4500.0, 100.0, "Hz").log(),
        ParamSpec::percent("mix", "Mix", 35.0),
    ],
};

const LONGEST_S: f32 = 1.5;
/// Echoes this low only build up mud.
const LOW_CUT_HZ: f32 = 110.0;

struct Echo {
    sample_rate: f32,
    line: DelayLine,
    target: f32,
    delay: f32,
    glide: f32,
    feedback: Ramp,
    tone: OnePole,
    low_cut: OnePole,
    dry: Ramp,
    wet: Ramp,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    let rate = context.sample_rate;
    Box::new(Echo {
        sample_rate: rate,
        line: DelayLine::new((LONGEST_S * rate) as usize + 8),
        target: 1.0,
        delay: 1.0,
        glide: time_coefficient(0.12, rate),
        feedback: Ramp::new(0.0),
        tone: OnePole::default(),
        low_cut: OnePole::new(rate, LOW_CUT_HZ),
        dry: Ramp::new(1.0),
        wet: Ramp::new(0.0),
    })
}

impl Effect for Echo {
    fn configure(&mut self, params: &[f32]) {
        let &[time, feedback, tone, mix] = params else { return };
        self.target = time / 1000.0 * self.sample_rate;
        self.feedback.set(0.98 * feedback / 100.0);
        self.tone.set(self.sample_rate, tone);
        let (dry, wet) = space_mix(mix / 100.0);
        self.dry.set(dry);
        self.wet.set(wet);
    }

    fn process(&mut self, block: &mut [f32]) {
        for x in block {
            self.delay += (self.target - self.delay) * self.glide;
            let echo = self.line.read(self.delay);
            let echo = self.low_cut.high(self.tone.low(echo));
            self.line.push(*x + 1.5 * soft_clip(echo * self.feedback.next() / 1.5));
            *x = *x * self.dry.next() + echo * self.wet.next();
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        self.tone.reset();
        self.low_cut.reset();
        self.delay = self.target;
        self.feedback.finish();
        self.dry.finish();
        self.wet.finish();
    }
}
