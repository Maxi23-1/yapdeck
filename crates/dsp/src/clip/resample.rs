use std::f64::consts::PI;

/// Zero crossings on each side of the kernel.
const REACH: f64 = 24.0;
const PHASES: usize = 512;

/// Plays `input` `ratio` times faster with a windowed-sinc filter that also removes what would
/// alias.
pub(super) fn resample(input: &[f32], ratio: f32) -> Vec<f32> {
    let ratio = f64::from(ratio);
    let cutoff = (1.0 / ratio).min(1.0) * 0.97;
    let half = (REACH / cutoff).ceil() as usize;
    let taps = 2 * half;
    let mut table = vec![0.0f32; (PHASES + 1) * taps];
    for (phase, kernel) in table.chunks_exact_mut(taps).enumerate() {
        let offset = phase as f64 / PHASES as f64;
        for (i, k) in kernel.iter_mut().enumerate() {
            let t = i as f64 - (half as f64 - 1.0) - offset;
            let sinc =
                if t.abs() < 1e-9 { 1.0 } else { (PI * cutoff * t).sin() / (PI * cutoff * t) };
            let w = (t / half as f64).clamp(-1.0, 1.0);
            let window = 0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos();
            *k = (cutoff * sinc * window) as f32;
        }
    }

    let length = (input.len() as f64 / ratio).round() as usize;
    let mut padded = vec![0.0; half];
    padded.extend_from_slice(input);
    padded.resize(input.len() + taps + 2, 0.0);
    (0..length)
        .map(|n| {
            let position = n as f64 * ratio;
            let whole = position as usize;
            let phase = (position - whole as f64) * PHASES as f64;
            let (index, t) = (phase as usize, phase.fract() as f32);
            let a = &table[index * taps..(index + 1) * taps];
            let b = &table[(index + 1) * taps..(index + 2) * taps];
            // `padded` is shifted by `half`, so the kernel centre lands on `whole`.
            let samples = &padded[(whole + 1).min(input.len())..];
            let mut sum = 0.0;
            for ((x, a), b) in samples.iter().zip(a).zip(b) {
                sum += x * (a + (b - a) * t);
            }
            sum
        })
        .collect()
}
