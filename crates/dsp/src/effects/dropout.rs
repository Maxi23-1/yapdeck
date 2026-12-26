use super::{Context, Effect};
use crate::catalog::{EffectSpec, ParamSpec};
use crate::primitives::{DelayLine, Noise};

pub(super) const SPEC: EffectSpec = EffectSpec {
    kind: "dropout",
    name: "Bad connection",
    about: "Loses pieces of what you say, like a call from a tunnel.",
    group: "Dirt",
    params: &[
        ParamSpec::choice("style", "Style", &["Silence", "Freeze"], 0.0),
        ParamSpec::new("rate", "How often", (0.1, 10.0), 2.0, 0.1, "/s").log(),
        ParamSpec::new("length", "Length", (20.0, 1000.0), 120.0, 10.0, "ms").log(),
        ParamSpec::percent("depth", "Depth", 100.0),
    ],
};

const FREEZE_LOOP_S: f32 = 0.045;
const FADE_S: f32 = 0.002;

struct Dropout {
    sample_rate: f32,
    freeze: bool,
    mean_gap: f32,
    length: f32,
    depth: f32,
    noise: Noise,
    recent: DelayLine,
    loop_length: usize,
    /// Samples until the state flips.
    left: f32,
    lost: bool,
    /// Samples since the current gap started.
    age: usize,
    fade: f32,
}

pub(super) fn build(context: &Context) -> Box<dyn Effect> {
    let loop_length = (FREEZE_LOOP_S * context.sample_rate) as usize;
    Box::new(Dropout {
        sample_rate: context.sample_rate,
        freeze: false,
        mean_gap: 1.0,
        length: 1.0,
        depth: 1.0,
        noise: Noise::new(77),
        recent: DelayLine::new((1.7 * context.sample_rate) as usize + 2 * loop_length),
        loop_length,
        left: 0.4 * context.sample_rate,
        lost: false,
        age: 0,
        fade: 0.0,
    })
}

impl Dropout {
    fn flip(&mut self) {
        self.lost = !self.lost;
        self.left = if self.lost {
            self.age = 0;
            self.length * self.noise.range(0.4, 1.6)
        } else {
            self.mean_gap * -self.noise.range(0.02, 1.0).ln()
        };
    }

    /// The last moment before the gap, repeated with short crossfades.
    fn frozen(&self) -> f32 {
        let position = self.age % self.loop_length;
        let a = self.recent.tap(self.age - position + self.loop_length);
        let b = self.recent.tap(self.age - position + 2 * self.loop_length);
        let overlap = self.loop_length / 4;
        let from_end = self.loop_length - position;
        if from_end > overlap {
            a
        } else {
            let t = from_end as f32 / overlap as f32;
            b + (a - b) * t
        }
    }
}

impl Effect for Dropout {
    fn configure(&mut self, params: &[f32]) {
        let &[style, rate, length, depth] = params else { return };
        self.freeze = style > 0.5;
        self.mean_gap = self.sample_rate / rate;
        self.length = length / 1000.0 * self.sample_rate;
        self.depth = depth / 100.0;
    }

    fn process(&mut self, block: &mut [f32]) {
        let step = 1.0 / (FADE_S * self.sample_rate);
        for x in block {
            self.recent.push(*x);
            self.left -= 1.0;
            if self.left <= 0.0 && (self.fade == 0.0 || self.fade == 1.0) {
                self.flip();
            }
            let direction = if self.lost { step } else { -step };
            self.fade = (self.fade + direction).clamp(0.0, 1.0);
            if self.fade == 0.0 {
                continue;
            }
            let replacement = if self.freeze { self.frozen() } else { 0.0 };
            self.age += 1;
            *x += (replacement - *x) * self.fade * self.depth;
        }
    }

    fn reset(&mut self) {
        self.recent.clear();
        self.lost = false;
        self.fade = 0.0;
        self.left = self.mean_gap * 0.5;
    }
}
