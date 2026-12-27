//! Keeps the size of a voice while its pitch moves.

use realfft::{num_complex::Complex32, ComplexToReal, RealFftPlanner, RealToComplex};
use std::{f32::consts::PI, sync::Arc};

/// Seconds. Whatever repeats more slowly in the spectrum is the shape of the mouth, and the rest is
/// the pitch.
const SMOOTH: f32 = 0.0016;
/// Nothing is made louder or quieter than this, as the logarithm of a power: 18 dB.
const MOST: f32 = 4.1;

pub struct Formants {
    to_waves: Arc<dyn ComplexToReal<f32>>,
    to_shape: Arc<dyn RealToComplex<f32>>,
    shape: Vec<Complex32>,
    waves: Vec<f32>,
    scratch: Vec<Complex32>,
    keep: usize,
    pub gains: Vec<f32>,
}

impl Formants {
    pub fn new(planner: &mut RealFftPlanner<f32>, block: usize, rate: f32) -> Self {
        let to_waves = planner.plan_fft_inverse(block);
        let to_shape = planner.plan_fft_forward(block);
        let scratch = to_waves.get_scratch_len().max(to_shape.get_scratch_len());
        Self {
            shape: to_waves.make_input_vec(),
            waves: to_waves.make_output_vec(),
            scratch: vec![Complex32::default(); scratch],
            keep: (SMOOTH * rate) as usize,
            gains: vec![1.0; block / 2 + 1],
            to_waves,
            to_shape,
        }
    }

    /// Works out the gain of each bin of a spectrum that was moved up by `ratio`, from its powers.
    pub fn listen(&mut self, powers: &[f32], ratio: f32) {
        let least = powers.iter().copied().fold(0.0, f32::max) * 1e-7 + 1e-12;
        for (slot, power) in self.shape.iter_mut().zip(powers) {
            *slot = Complex32::new((power + least).ln(), 0.0);
        }
        // They only fail with buffers of a wrong size.
        let _ =
            self.to_waves
                .process_with_scratch(&mut self.shape, &mut self.waves, &mut self.scratch);
        let length = self.waves.len();
        let scale = 1.0 / length as f32;
        for (n, wave) in self.waves.iter_mut().enumerate() {
            let away = n.min(length - n) as f32 / self.keep as f32;
            *wave *= if away < 1.0 {
                (0.5 + 0.5 * (PI * away).cos()) * scale
            } else {
                0.0
            };
        }
        let _ =
            self.to_shape
                .process_with_scratch(&mut self.waves, &mut self.shape, &mut self.scratch);
        let last = self.shape.len() - 1;
        for (k, gain) in self.gains.iter_mut().enumerate() {
            let at = (k as f32 * ratio).min(last as f32);
            let below = at as usize;
            let (a, b) = (self.shape[below].re, self.shape[(below + 1).min(last)].re);
            let wanted = a + (b - a) * at.fract();
            *gain = (0.5 * (wanted - self.shape[k].re).clamp(-MOST, MOST)).exp();
        }
    }
}
