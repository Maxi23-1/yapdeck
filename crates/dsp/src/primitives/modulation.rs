use std::f32::consts::TAU;

use crate::effects::CONTROL_BLOCK;

/// Interpolates a control-rate value over one control block, for gains and mixes.
#[derive(Clone, Copy, Default)]
pub(crate) struct Ramp {
    value: f32,
    target: f32,
    step: f32,
    left: usize,
}

impl Ramp {
    pub fn new(value: f32) -> Self {
        Self { value, target: value, ..Self::default() }
    }

    pub fn set(&mut self, target: f32) {
        self.target = target;
        self.step = (target - self.value) / CONTROL_BLOCK as f32;
        self.left = CONTROL_BLOCK;
    }

    /// Jumps to the target.
    pub fn finish(&mut self) {
        self.value = self.target;
        self.left = 0;
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn is_silent(&self) -> bool {
        self.value == 0.0 && self.target == 0.0
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        if self.left > 0 {
            self.left -= 1;
            self.value = if self.left == 0 { self.target } else { self.value + self.step };
        }
        self.value
    }
}

/// Phase accumulator; the phase runs from 0 to 1.
#[derive(Clone, Copy, Default)]
pub(crate) struct Lfo {
    pub phase: f32,
    step: f32,
}

impl Lfo {
    pub fn at(phase: f32) -> Self {
        Self { phase, step: 0.0 }
    }

    pub fn set(&mut self, sample_rate: f32, hz: f32) {
        self.step = hz / sample_rate;
    }

    /// Advances and returns the phase.
    #[inline]
    pub fn advance(&mut self) -> f32 {
        self.phase += self.step;
        self.phase -= self.phase.floor();
        self.phase
    }

    /// The current sine value; then moves on by a whole block.
    pub fn sine_over(&mut self, samples: usize) -> f32 {
        let value = (self.phase * TAU).sin();
        self.phase = (self.phase + self.step * samples as f32).fract();
        value
    }

    #[inline]
    pub fn sine(&mut self) -> f32 {
        (self.advance() * TAU).sin()
    }

    #[inline]
    pub fn triangle(&mut self) -> f32 {
        4.0 * (self.advance() - 0.5).abs() - 1.0
    }
}

/// Small fast random generator (xorshift32).
#[derive(Clone, Copy)]
pub(crate) struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }

    /// Uniform in 0..1.
    #[inline]
    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    /// Uniform in -1..1.
    #[inline]
    pub fn white(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
}
