//! Loudness normalisation (ITU-R BS.1770).

use crate::primitives::{db_to_gain, Filter, Limiter, Shape};

const TARGET_LUFS: f32 = -16.0;
/// A little under -1 dBFS, to leave room for the peaks between samples.
const CEILING: f32 = 0.88;
const BLOCK_S: f32 = 0.4;

pub(super) fn master(audio: &mut Vec<f32>, rate: f32) {
    let source = audio.clone();
    let mut gain = db_to_gain(TARGET_LUFS - integrated(&source, rate));
    // The limiter takes some loudness away again; a few rounds make up for it.
    for _ in 0..4 {
        *audio = source.iter().map(|x| x * gain).collect();
        Limiter::new(rate, CEILING).process(audio);
        gain *= db_to_gain((TARGET_LUFS - integrated(audio, rate)).clamp(-6.0, 6.0));
    }
}

fn integrated(audio: &[f32], rate: f32) -> f32 {
    let mut shelf = Filter::new(Shape::HighShelf, rate, 1_500.0, Filter::BUTTERWORTH_2, 4.0);
    let mut low_cut = Filter::new(Shape::HighPass, rate, 38.0, 0.5, 0.0);
    let squares: Vec<f32> = audio.iter().map(|&x| low_cut.next(shelf.next(x)).powi(2)).collect();
    let block = ((BLOCK_S * rate) as usize).min(squares.len()).max(1);
    let powers: Vec<f32> = squares
        .windows(block)
        .step_by((block / 4).max(1))
        .map(|w| w.iter().sum::<f32>() / block as f32)
        .collect();
    let lufs = |power: f32| -0.691 + 10.0 * power.max(1e-10).log10();
    let gated = |gate: f32| {
        let kept: Vec<f32> = powers.iter().copied().filter(|&p| lufs(p) > gate).collect();
        lufs(kept.iter().sum::<f32>() / kept.len().max(1) as f32)
    };
    gated((gated(-70.0) - 10.0).max(-70.0))
}
