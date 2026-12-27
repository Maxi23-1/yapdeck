//! The live effect chain: parameter smoothing, bypass crossfades and the final safety limiter.

use crate::catalog::{EffectSpec, Scale};
use crate::config::EffectConfig;
use crate::effects::{self, Context, Effect, CONTROL_BLOCK};
use crate::primitives::{flush_denormals, Limiter};

const PARAM_SMOOTHING_S: f32 = 0.025;
const FADE_S: f32 = 0.012;
const OUTPUT_CEILING: f32 = 0.98;

/// A live mono chain at a fixed sample rate.
pub struct Chain {
    slots: Vec<Slot>,
    limiter: Limiter,
    /// Samples left until the next control tick. Ticks are counted across calls, so the result does
    /// not depend on how the host slices its blocks.
    until_tick: usize,
}

impl Chain {
    /// Builds the chain. Allocates, so never call it on the audio thread.
    pub fn new(sample_rate: f32, chain: &[EffectConfig]) -> Self {
        Self::for_channel(sample_rate, chain, 0)
    }

    /// One chain for each ear.
    pub fn stereo(sample_rate: f32, chain: &[EffectConfig]) -> [Self; 2] {
        [0, 1].map(|channel| Self::for_channel(sample_rate, chain, channel))
    }

    /// Like [`Chain::new`], with modulation and reverb decorrelated between channels.
    pub(crate) fn for_channel(sample_rate: f32, chain: &[EffectConfig], channel: usize) -> Self {
        let context = Context { sample_rate, channel };
        Self {
            slots: chain.iter().map(|config| Slot::new(&context, config)).collect(),
            limiter: Limiter::new(sample_rate, OUTPUT_CEILING),
            until_tick: 0,
        }
    }

    /// Processes audio in place. Real-time safe, any length.
    pub fn process(&mut self, block: &mut [f32]) {
        let _flush = flush_denormals();
        for x in block.iter_mut() {
            *x = if x.is_finite() { x.clamp(-8.0, 8.0) } else { 0.0 };
        }
        let mut rest = block;
        while !rest.is_empty() {
            if self.until_tick == 0 {
                self.slots.iter_mut().for_each(Slot::tick);
                self.until_tick = CONTROL_BLOCK;
            }
            let (head, tail) = rest.split_at_mut(self.until_tick.min(rest.len()));
            for slot in &mut self.slots {
                slot.process(head);
            }
            self.limiter.process(head);
            self.until_tick -= head.len();
            rest = tail;
        }
    }

    /// Changes a parameter smoothly. Real-time safe; unknown names are ignored.
    pub fn set_param(&mut self, effect: usize, param: &str, value: f32) {
        if let Some(slot) = self.slots.get_mut(effect) {
            slot.set_param(param, value);
        }
    }

    /// Turns an effect on or off with a short crossfade. Real-time safe.
    pub fn set_enabled(&mut self, effect: usize, on: bool) {
        if let Some(slot) = self.slots.get_mut(effect) {
            slot.enabled = on;
        }
    }

    /// Delay added by the enabled effects, in samples.
    pub fn latency(&self) -> usize {
        self.slots.iter().map(Slot::latency).sum()
    }
}

struct Slot {
    /// `None` for a kind this version does not know: it stays in place, silent about itself.
    unit: Option<Unit>,
    enabled: bool,
    fade: f32,
    fade_step: f32,
    /// The effect was off and still holds old audio; it is reset at the next control tick.
    stale: bool,
    /// Samples to keep feeding a freshly reset effect before its output is worth hearing.
    warm_up: usize,
    /// Fades the input of a freshly reset effect in, so its delays never see a sudden start.
    feed: f32,
}

struct Unit {
    effect: Box<dyn Effect>,
    spec: &'static EffectSpec,
    targets: Vec<f32>,
    current: Vec<f32>,
    smoothing: f32,
}

impl Slot {
    fn new(context: &Context, config: &EffectConfig) -> Self {
        let unit = effects::build(&config.kind, context).map(|(spec, mut effect)| {
            let targets: Vec<f32> = spec
                .params
                .iter()
                .map(|p| config.params.get(p.id).map_or(p.default, |&v| p.sanitize(v)))
                .collect();
            effect.configure(&targets);
            effect.reset();
            Unit {
                effect,
                spec,
                current: targets.clone(),
                targets,
                smoothing: 1.0
                    - (-(CONTROL_BLOCK as f32) / (PARAM_SMOOTHING_S * context.sample_rate)).exp(),
            }
        });
        Self {
            unit,
            enabled: config.enabled,
            fade: if config.enabled { 1.0 } else { 0.0 },
            fade_step: 1.0 / (FADE_S * context.sample_rate),
            stale: !config.enabled,
            warm_up: 0,
            feed: 1.0,
        }
    }

    fn set_param(&mut self, id: &str, value: f32) {
        let Some(unit) = &mut self.unit else { return };
        if let Some(i) = unit.spec.params.iter().position(|p| p.id == id) {
            unit.targets[i] = unit.spec.params[i].sanitize(value);
        }
    }

    fn latency(&self) -> usize {
        match &self.unit {
            Some(unit) if self.enabled => unit.effect.latency(),
            _ => 0,
        }
    }

    /// Runs once per control block: moves parameters towards their targets.
    fn tick(&mut self) {
        let Some(unit) = &mut self.unit else { return };
        if unit.glide(self.stale) {
            unit.effect.configure(&unit.current);
        }
        if self.stale && self.enabled {
            unit.effect.reset();
            self.stale = false;
            self.warm_up = unit.effect.latency();
            self.feed = 0.0;
        }
    }

    fn process(&mut self, block: &mut [f32]) {
        let Some(unit) = &mut self.unit else { return };
        // A choice cannot be smoothed, so the effect fades out, switches, and fades back in.
        let audible = self.enabled && !unit.choice_pending();
        if self.stale {
            return;
        }
        if audible && self.fade == 1.0 && self.feed == 1.0 {
            unit.effect.process(block);
        } else {
            let mut wet = [0.0; CONTROL_BLOCK];
            let wet = &mut wet[..block.len()];
            for (wet, &dry) in wet.iter_mut().zip(block.iter()) {
                self.feed = (self.feed + self.fade_step).min(1.0);
                *wet = dry * self.feed;
            }
            unit.effect.process(wet);
            let waiting = self.warm_up.min(block.len());
            self.warm_up -= waiting;
            let step = if audible { self.fade_step } else { -self.fade_step };
            for (dry, &wet) in block.iter_mut().zip(wet.iter()).skip(waiting) {
                self.fade = (self.fade + step).clamp(0.0, 1.0);
                *dry += (wet - *dry) * self.fade;
            }
            self.stale = !audible && self.fade == 0.0;
        }
        if block.iter().any(|x| !x.is_finite()) {
            block.fill(0.0);
            unit.effect.reset();
        }
    }
}

impl Unit {
    fn choice_pending(&self) -> bool {
        self.spec
            .params
            .iter()
            .zip(self.targets.iter().zip(&self.current))
            .any(|(p, (target, current))| p.is_choice() && target != current)
    }

    /// Returns whether anything changed.
    fn glide(&mut self, silent: bool) -> bool {
        let mut changed = false;
        for (i, spec) in self.spec.params.iter().enumerate() {
            let (target, current) = (self.targets[i], &mut self.current[i]);
            if *current == target || (spec.is_choice() && !silent) {
                continue;
            }
            changed = true;
            let close = (spec.max - spec.min) * 1e-4;
            *current = if silent || (target - *current).abs() <= close {
                target
            } else if spec.scale == Scale::Log {
                *current * (target / *current).powf(self.smoothing)
            } else {
                *current + (target - *current) * self.smoothing
            };
        }
        changed
    }
}
