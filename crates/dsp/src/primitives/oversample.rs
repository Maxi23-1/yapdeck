use std::f32::consts::PI;

use super::dot;

const TAPS: usize = 32;

/// Runs a nonlinearity at twice the sample rate so that its harmonics do not fold back.
#[derive(Clone)]
pub(crate) struct Oversampler {
    /// Odd-phase half of a half-band low-pass; the even phase is a plain delay.
    kernel: [f32; TAPS],
    up: [f32; 2 * TAPS],
    down_even: [f32; 2 * TAPS],
    down_odd: [f32; 2 * TAPS],
    write: usize,
}

impl Oversampler {
    /// Delay in samples at the base rate.
    pub const LATENCY: usize = TAPS - 1;

    pub fn new() -> Self {
        let mut kernel = [0.0; TAPS];
        for (i, k) in kernel.iter_mut().enumerate() {
            let t = i as f32 - (TAPS as f32 - 1.0) / 2.0;
            let window = 0.42 + 0.5 * (PI * t / 16.5).cos() + 0.08 * (2.0 * PI * t / 16.5).cos();
            *k = (PI * t).sin() / (PI * t) * window;
        }
        let sum: f32 = kernel.iter().sum();
        kernel.iter_mut().for_each(|k| *k /= sum);
        Self {
            kernel,
            up: [0.0; 2 * TAPS],
            down_even: [0.0; 2 * TAPS],
            down_odd: [0.0; 2 * TAPS],
            write: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    #[inline]
    pub fn next(&mut self, x: f32, mut shape: impl FnMut(f32) -> f32) -> f32 {
        let w = self.write;
        self.write = (w + 1) % TAPS;
        // Every history is stored twice so the newest TAPS samples are always contiguous.
        let put = |history: &mut [f32; 2 * TAPS], v: f32| {
            history[w] = v;
            history[w + TAPS] = v;
        };
        put(&mut self.up, x);
        let window = |history: &[f32; 2 * TAPS]| -> [f32; TAPS] {
            history[w + 1..w + 1 + TAPS].try_into().unwrap_or([0.0; TAPS])
        };
        let recent = window(&self.up);
        let half_way = dot(&recent, &self.kernel);
        let (even, odd) = (shape(recent[TAPS / 2 - 1]), shape(half_way));
        put(&mut self.down_even, even);
        put(&mut self.down_odd, odd);
        0.5 * (window(&self.down_even)[TAPS / 2] + dot(&window(&self.down_odd), &self.kernel))
    }
}
