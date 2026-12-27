//! What the network sees and says: spectra of 11 seconds at 44.1 kHz.

use crate::Frame;
use realfft::{num_complex::Complex, ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

/// Frames at 44.1 kHz that go through the network at once.
pub const SIZE: usize = 485_100;
/// The network also separates "other", but [`crate::Splitter`] works out the rest by itself.
pub const VOICES: usize = 3;

const FFT: usize = 4096;
const HOP: usize = 1024;
const HALF: usize = FFT / 2;
const BINS: usize = HALF + 1;
const COLUMNS: usize = 476;
/// SCNet was trained with spectra of this scale, and without a window.
const SCALE: f32 = 1.0 / 64.0;
/// The song and silence up to a whole number of hops, with half a transform on each side.
const PADDED: usize = (COLUMNS - 1) * HOP + FFT;

/// `[4, BINS, COLUMNS]`: left real, left imaginary, right real, right imaginary.
pub const INPUT: usize = 4 * BINS * COLUMNS;
/// The same for drums, bass, other and voice.
pub const OUTPUT: usize = 4 * INPUT;
/// Where voice, drums and bass are in there.
const ORDER: [usize; VOICES] = [3, 0, 1];

pub struct Spectra {
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    wave: Vec<f32>,
    bins: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    padded: Vec<f32>,
}

impl Spectra {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::new();
        let forward = planner.plan_fft_forward(FFT);
        let inverse = planner.plan_fft_inverse(FFT);
        let scratch = forward.get_scratch_len().max(inverse.get_scratch_len());
        Self {
            wave: forward.make_input_vec(),
            bins: forward.make_output_vec(),
            scratch: vec![Complex::default(); scratch],
            padded: vec![0.0; PADDED],
            forward,
            inverse,
        }
    }

    /// `song` has [`SIZE`] frames, `input` [`INPUT`] numbers.
    pub fn analyse(&mut self, song: &[Frame], input: &mut [f32]) {
        let channels = input.as_chunks_mut::<{ INPUT / 2 }>().0;
        for (channel, planes) in channels.iter_mut().enumerate() {
            let (real, imaginary) = planes.split_at_mut(BINS * COLUMNS);
            self.padded.fill(0.0);
            for (sample, frame) in self.padded[HALF..].iter_mut().zip(song) {
                *sample = frame[channel];
            }
            for i in 1..=HALF {
                self.padded[HALF - i] = self.padded[HALF + i];
                self.padded[PADDED - HALF - 1 + i] = self.padded[PADDED - HALF - 1 - i];
            }
            for column in 0..COLUMNS {
                self.wave
                    .copy_from_slice(&self.padded[column * HOP..][..FFT]);
                self.forward
                    .process_with_scratch(&mut self.wave, &mut self.bins, &mut self.scratch)
                    .expect("the buffers have the length that the transform asked for");
                for (bin, value) in self.bins.iter().enumerate() {
                    real[bin * COLUMNS + column] = value.re * SCALE;
                    imaginary[bin * COLUMNS + column] = value.im * SCALE;
                }
            }
        }
    }

    /// Turns what the network said about one of voice, drums and bass into sound.
    pub fn compose(&mut self, output: &[f32], voice: usize, song: &mut [Frame]) {
        let output = &output[ORDER[voice] * INPUT..][..INPUT];
        let channels = output.as_chunks::<{ INPUT / 2 }>().0;
        for (channel, planes) in channels.iter().enumerate() {
            let (real, imaginary) = planes.split_at(BINS * COLUMNS);
            self.padded.fill(0.0);
            for column in 0..COLUMNS {
                for (bin, value) in self.bins.iter_mut().enumerate() {
                    let at = bin * COLUMNS + column;
                    *value = Complex::new(real[at], imaginary[at]);
                }
                // These two are real for every sound, and the transform insists.
                self.bins[0].im = 0.0;
                self.bins[HALF].im = 0.0;
                self.inverse
                    .process_with_scratch(&mut self.bins, &mut self.wave, &mut self.scratch)
                    .expect("the buffers have the length that the transform asked for");
                for (sum, sample) in self.padded[column * HOP..].iter_mut().zip(&self.wave) {
                    *sum += sample;
                }
            }
            for (i, (frame, sum)) in song.iter_mut().zip(&self.padded[HALF..]).enumerate() {
                frame[channel] = sum / (SCALE * (FFT * covering(HALF + i)) as f32);
            }
        }
    }
}

/// How many columns contain this place.
fn covering(at: usize) -> usize {
    let last = (at / HOP).min(COLUMNS - 1);
    let first = (at + 1).saturating_sub(FFT).div_ceil(HOP);
    last - first + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_survives_its_spectra() {
        let wave = |n: usize, hz: f32| (n as f32 * hz / 44_100.0 * std::f32::consts::TAU).sin();
        let song: Vec<Frame> = (0..SIZE)
            .map(|n| [wave(n, 440.0) * 0.5, wave(n, 97.0) * 0.3 + 0.1])
            .collect();
        let mut spectra = Spectra::new();
        let mut input = vec![0.0; INPUT];
        spectra.analyse(&song, &mut input);
        let mut output = vec![0.0; OUTPUT];
        for (voice, from) in ORDER.into_iter().enumerate() {
            let gain = (voice + 1) as f32;
            for (out, value) in output[from * INPUT..].iter_mut().zip(&input) {
                *out = value * gain;
            }
        }
        let mut back = vec![[0.0; 2]; SIZE];
        for voice in 0..VOICES {
            spectra.compose(&output, voice, &mut back);
            for (back, song) in back.iter().flatten().zip(song.iter().flatten()) {
                assert!((back - song * (voice + 1) as f32).abs() < 1e-5);
            }
        }
    }
}
