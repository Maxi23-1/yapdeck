use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{DelayLine, Envelope, Noise};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "stutter",
    name: "Stutter",
    about: "Grabs a syllable and repeats it, peats it, peats it.",
    group: "Movement",
    params: &[
        ParamSpec::new("rate", "How often", (0.1, 4.0), 0.8, 0.1, "/s").log(),
        ParamSpec::new("slice", "Slice", (20.0, 400.0), 110.0, 5.0, "ms").log(),
        ParamSpec::new("repeats", "Repeats", (1.0, 12.0), 3.0, 1.0, ""),
        ParamSpec::new("slide", "Pitch slide", (-12.0, 12.0), 0.0, 0.5, "st"),
    ],
};

const LONGEST_S: f32 = 0.4;
const FADE_S: f32 = 0.004;
/// Only something audible is worth repeating.
const AUDIBLE: f32 = 0.02;

struct Stutter {
    sample_rate: f32,
    /// The last moments of the input; stands still during a burst.
    memory: DelayLine,
    /// Continuous samples in `memory`.
    remembered: f32,
    level: Envelope,
    noise: Noise,
    chance: f32,
    slice: f32,
    repeats: f32,
    slide: f32,
    burst: Option<Burst>,
}

#[derive(Clone, Copy)]
struct Burst {
    slice: f32,
    repeats: f32,
    repeat: f32,
    /// Position inside the current repeat, in input samples.
    position: f32,
    speed: f32,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    Box::new(Stutter {
        sample_rate: context.sample_rate,
        memory: DelayLine::new((LONGEST_S * context.sample_rate) as usize + 8),
        remembered: 0.0,
        level: Envelope::new(context.sample_rate, 0.002, 0.05),
        noise: Noise::new(313),
        chance: 0.0,
        slice: 1.0,
        repeats: 1.0,
        slide: 0.0,
        burst: None,
    })
}

impl Effect for Stutter {
    fn configure(&mut self, params: &[f32]) {
        let &[rate, slice, repeats, slide] = params else { return };
        self.chance = rate / self.sample_rate;
        self.slice = slice / 1000.0 * self.sample_rate;
        self.repeats = repeats.round();
        self.slide = slide;
    }

    fn process(&mut self, block: &mut [f32]) {
        let fade = FADE_S * self.sample_rate;
        for x in block {
            let level = self.level.next(*x);
            if self.burst.is_none() {
                self.memory.push(*x);
                self.remembered += 1.0;
            }
            let ready = self.burst.is_none() && level > AUDIBLE && self.remembered > self.slice;
            if ready && self.noise.unit() < self.chance {
                self.remembered = 0.0;
                self.burst = Some(Burst {
                    slice: self.slice,
                    repeats: self.repeats,
                    repeat: 0.0,
                    position: 0.0,
                    speed: 1.0,
                });
            }
            let Some(burst) = &mut self.burst else { continue };
            let y = self.memory.read(1.0 + burst.slice - burst.position);
            let edge = burst.position.min(burst.slice - burst.position) / fade;
            let mut y = y * edge.clamp(0.0, 1.0);
            // Crossfade with the live voice at both ends of the burst.
            if burst.repeat == 0.0 && burst.position < fade {
                y += *x * (1.0 - burst.position / fade);
            } else if burst.repeat + 1.0 >= burst.repeats {
                y += *x * (1.0 - (burst.slice - burst.position) / fade).max(0.0);
            }
            *x = y;
            burst.position += burst.speed;
            if burst.position >= burst.slice {
                burst.position = 0.0;
                burst.repeat += 1.0;
                burst.speed = (self.slide * burst.repeat / burst.repeats / 12.0).exp2();
                if burst.repeat >= burst.repeats {
                    self.burst = None;
                }
            }
        }
    }

    fn reset(&mut self) {
        self.memory.clear();
        self.remembered = 0.0;
        self.level.reset();
        self.burst = None;
    }
}
