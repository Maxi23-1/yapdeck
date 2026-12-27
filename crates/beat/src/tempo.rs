//! How fast a song is. Its rises are compared with themselves a little later: where the two fit,
//! there is a beat.

use crate::hear::{Rise, PACE};
use realfft::{num_complex::Complex32, RealFftPlanner};

pub const SLOWEST: f32 = 60.0;
const FASTEST: f32 = 200.0;
const TEMPI: usize = 700;

/// Steps that are compared at once, how far apart those looks are, and how late the later sound may be.
const WINDOW: usize = 12 * PACE;
const HOP: usize = 2 * PACE;
const LAGS: usize = 8 * PACE;

/// Beats, bars and pairs of bars.
const MULTIPLES: [(f32, f32); 5] = [(1.0, 1.0), (2.0, 1.0), (3.0, 0.5), (4.0, 1.0), (8.0, 0.5)];
/// What most people would call the tempo, and how far from it is still likely, in octaves.
const USUAL: f32 = 130.0;
const SPREAD: f32 = 0.8;

fn tempo(index: usize) -> f32 {
    SLOWEST * (FASTEST / SLOWEST).powf(index as f32 / (TEMPI - 1) as f32)
}

/// Mean of what is up to `half` steps away. Outside there is nothing.
fn smooth(values: &[f32], half: usize) -> Vec<f32> {
    let mut sums = Vec::with_capacity(values.len() + 1);
    sums.push(0.0f64);
    for value in values {
        sums.push(sums[sums.len() - 1] + f64::from(*value));
    }
    (0..values.len())
        .map(|n| {
            let (from, to) = (n.saturating_sub(half), (n + half + 1).min(values.len()));
            ((sums[to] - sums[from]) / (2 * half + 1) as f64) as f32
        })
        .collect()
}

/// Leaves only what stands out, equally strong in quiet and in loud parts.
pub fn even_out(rise: &[f32]) -> Vec<f32> {
    let mean = smooth(rise, PACE / 2);
    let mut out: Vec<f32> = rise
        .iter()
        .zip(&mean)
        .map(|(x, m)| (x - m).max(0.0))
        .collect();
    let squares: Vec<f32> = out.iter().map(|x| x * x).collect();
    let around: Vec<f32> = smooth(&squares, 4 * PACE)
        .iter()
        .map(|x| x.max(0.0).sqrt())
        .collect();
    let most = around.iter().copied().fold(0.0, f32::max);
    for (x, level) in out.iter_mut().zip(&around) {
        *x /= level + 0.1 * most + 1e-9;
    }
    out
}

/// How much each tempo fits, one row for each look at the song.
pub struct Tempogram {
    rows: Vec<Vec<f32>>,
}

impl Tempogram {
    pub fn new(even: &Rise) -> Self {
        let size = 2000;
        let mut planner = RealFftPlanner::<f32>::new();
        let (forward, back) = (
            planner.plan_fft_forward(size),
            planner.plan_fft_inverse(size),
        );
        let mut input = forward.make_input_vec();
        let mut spectrum = forward.make_output_vec();
        let lags: Vec<f32> = (0..TEMPI).map(|n| 60.0 * PACE as f32 / tempo(n)).collect();
        let steps = even.all.len();
        let looks = steps.saturating_sub(WINDOW) / HOP + 1;
        let rows = (0..looks)
            .map(|look| {
                let mut row = vec![0.0f32; TEMPI];
                for curve in [&even.all, &even.low, &even.middle, &even.high] {
                    let part = &curve[look * HOP..(look * HOP + WINDOW).min(steps)];
                    let mean = part.iter().sum::<f32>() / WINDOW as f32;
                    input.fill(0.0);
                    input[..WINDOW].fill(-mean);
                    input.iter_mut().zip(part).for_each(|(slot, x)| *slot += x);
                    // Neither can fail, the buffers were made for them.
                    let _ = forward.process(&mut input, &mut spectrum);
                    for bin in &mut spectrum {
                        *bin = Complex32::new(bin.norm_sqr(), 0.0);
                    }
                    let _ = back.process(&mut spectrum, &mut input);
                    if input[0] <= 1e-3 {
                        continue;
                    }
                    let alike = |lag: f32| {
                        let (at, part) = (lag as usize, lag.fract());
                        let one = |lag: usize| {
                            input[lag] / input[0] * WINDOW as f32 / (WINDOW - lag) as f32
                        };
                        one(at) * (1.0 - part) + one(at + 1) * part
                    };
                    for (sum, lag) in row.iter_mut().zip(&lags) {
                        for (times, weight) in MULTIPLES {
                            if lag * times < (LAGS - 1) as f32 {
                                *sum += weight * alike(lag * times);
                            }
                        }
                    }
                }
                row
            })
            .collect();
        Self { rows }
    }

    fn likely(row: &[f32]) -> Vec<f32> {
        let weigh = |(n, fit): (usize, &f32)| {
            let far = (tempo(n) / USUAL).log2() / SPREAD;
            fit.max(0.0) * (-0.5 * far * far).exp()
        };
        row.iter().enumerate().map(weigh).collect()
    }

    /// The tempo of the whole song, and how clear it is.
    pub fn best(&self) -> (f32, f32) {
        let mut mean = vec![0.0f32; TEMPI];
        for row in &self.rows {
            mean.iter_mut()
                .zip(row)
                .for_each(|(sum, x)| *sum += x / self.rows.len() as f32);
        }
        let fits = Self::likely(&mean);
        let best = (0..TEMPI)
            .max_by(|a, b| fits[*a].total_cmp(&fits[*b]))
            .unwrap_or(0);
        // All four curves and all multiples would add up to 16.
        (tempo(best), fits[best] / 16.0)
    }

    /// The tempo at each look, for songs that change it. It moves slowly or jumps, but does not flicker.
    pub fn path(&self) -> Vec<f32> {
        const REACH: usize = 6;
        const SLIDE: f32 = 0.03;
        const JUMP: f32 = 1.5;
        let mut score = vec![0.0f32; TEMPI];
        let mut from: Vec<Vec<u16>> = Vec::with_capacity(self.rows.len());
        for look in 0..self.rows.len() {
            let mut mean = vec![0.0f32; TEMPI];
            for row in &self.rows[look.saturating_sub(3)..(look + 4).min(self.rows.len())] {
                mean.iter_mut().zip(row).for_each(|(sum, x)| *sum += x);
            }
            let fits = Self::likely(&mean);
            let most = fits.iter().copied().fold(1e-6, f32::max);
            let top = (0..TEMPI)
                .max_by(|a, b| score[*a].total_cmp(&score[*b]))
                .unwrap_or(0);
            let mut origins = vec![0u16; TEMPI];
            let next = (0..TEMPI)
                .map(|n| {
                    let mut best = (score[top] - JUMP, top);
                    let near = n.saturating_sub(REACH)..(n + REACH + 1).min(TEMPI);
                    for (k, score) in near.clone().zip(&score[near]) {
                        let value = score - SLIDE * k.abs_diff(n) as f32;
                        if value > best.0 {
                            best = (value, k);
                        }
                    }
                    origins[n] = best.1 as u16;
                    best.0 + fits[n] / most
                })
                .collect();
            score = next;
            from.push(origins);
        }
        let mut at = (0..TEMPI)
            .max_by(|a, b| score[*a].total_cmp(&score[*b]))
            .unwrap_or(0);
        let mut path: Vec<f32> = from
            .iter()
            .rev()
            .map(|origins| {
                let here = tempo(at);
                at = usize::from(origins[at]);
                here
            })
            .collect();
        path.reverse();
        path
    }

    /// Which look is about a step of the song.
    pub fn look_at(&self, step: usize) -> usize {
        (step.saturating_sub(WINDOW / 2) / HOP).min(self.rows.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clicks(times: impl Iterator<Item = f32>, seconds: usize) -> Rise {
        let mut all = vec![0.0; seconds * PACE];
        for time in times {
            if let Some(slot) = all.get_mut((time * PACE as f32).round() as usize) {
                *slot = 1.0;
            }
        }
        Rise {
            low: all.clone(),
            middle: all.clone(),
            high: all.clone(),
            all,
        }
    }

    #[test]
    fn finds_the_tempo_of_clicks() {
        for bpm in [92.0, 120.0, 128.0, 140.0] {
            let beats = clicks((0..400).map(|n| n as f32 * 60.0 / bpm), 40);
            let (found, clear) = Tempogram::new(&beats).best();
            assert!((found / bpm - 1.0).abs() < 0.02, "{found} for {bpm}");
            assert!(clear > 0.4, "{clear}");
        }
    }

    #[test]
    fn follows_a_song_that_changes() {
        let slow = (0..100).map(|n| n as f32 * 0.6);
        let fast = (0..150).map(|n| 60.0 + n as f32 * 0.45);
        let gram = Tempogram::new(&clicks(slow.chain(fast), 125));
        let path = gram.path();
        assert!((path[gram.look_at(30 * PACE)] - 100.0).abs() < 3.0);
        assert!((path[gram.look_at(95 * PACE)] - 133.3).abs() < 4.0);
    }
}
