//! Finds the exact moment at which the sounds on the beat begin. Many beats are laid on top of each
//! other, so that what they share stands out.

use crate::{filter::Biquad, Frame, RATE};
use std::ops::Range;

/// Half a millisecond.
const STEP: usize = RATE / 2000;
/// Steps before and after the beat.
const REACH: usize = 90;
/// Steps over which the sound has to rise.
const RISE: usize = 6;
/// Steps for the filters to settle.
const SETTLE: usize = 120;
const LENGTH: usize = 2 * REACH + SETTLE;
/// More beats than this say nothing new.
const MOST: usize = 1200;

type Hill = [f32; 2 * REACH];

/// How suddenly it gets louder around each beat.
pub struct Attacks {
    /// When the beats are thought to be, and by how much that was rounded.
    beats: Vec<(f64, f64)>,
    /// For each of three bands.
    rises: [Vec<Hill>; 3],
}

/// Where the sounds begin on some of the beats.
#[derive(Clone, Copy, Debug)]
pub struct Shift {
    /// Mean time of those beats.
    pub time: f64,
    /// Seconds from where they were thought to be.
    pub by: f64,
    /// How much it stands out.
    pub clear: f64,
}

impl Attacks {
    pub fn new(times: &[f64], frames: i64, read: &impl Fn(i64, &mut [Frame])) -> Self {
        let every = times.len().div_ceil(MOST).max(1);
        let last = frames / STEP as i64;
        let (mut beats, mut starts) = (Vec::new(), Vec::new());
        for time in times.iter().step_by(every) {
            let step = (time * RATE as f64 / STEP as f64).round();
            let start = step as i64 - (REACH + SETTLE) as i64;
            if start > -(SETTLE as i64) && start + (LENGTH as i64) < last {
                beats.push((*time, step * STEP as f64 / RATE as f64 - time));
                starts.push(start);
            }
        }

        let rate = RATE as f32;
        let all = Biquad::raw([1.0, 0.0, 0.0], [0.0; 2]);
        let bands = [
            [Biquad::high(rate, 40.0), Biquad::low(rate, 180.0)],
            [Biquad::high(rate, 300.0), Biquad::low(rate, 2500.0)],
            [Biquad::high(rate, 4000.0), all],
        ];
        let mut powers: [Vec<f32>; 3] =
            std::array::from_fn(|_| Vec::with_capacity(starts.len() * LENGTH));
        let mut buffer = vec![[0.0; 2]; LENGTH * STEP];
        for start in &starts {
            read(start * STEP as i64, &mut buffer);
            for (filters, powers) in bands.iter().zip(&mut powers) {
                let mut filters = *filters;
                for part in buffer.chunks(STEP) {
                    let mut sum = 0.0;
                    for [left, right] in part {
                        let y = filters[0].next((left + right) / 2.0);
                        sum += filters[1].next(y).powi(2);
                    }
                    powers.push(sum / STEP as f32);
                }
            }
        }
        let rises = powers.map(|powers| {
            if powers.is_empty() {
                return Vec::new();
            }
            let mut sorted = powers.clone();
            let place = sorted.len() * 99 / 100;
            let loud = *sorted.select_nth_unstable_by(place, f32::total_cmp).1;
            let floor = 1e-3 * loud + 1e-12;
            powers
                .chunks(LENGTH)
                .map(|beat| rise(beat, floor))
                .collect()
        });
        Self { beats, rises }
    }

    pub fn len(&self) -> usize {
        self.beats.len()
    }

    /// Nothing if it is not clear.
    pub fn shift(&self, part: Range<usize>) -> Option<Shift> {
        const WEIGHTS: [f32; 3] = [1.0, 1.0, 0.7];
        let beats = &self.beats[part.clone()];
        if beats.len() < 4 {
            return None;
        }
        let mut total = [0.0f32; 2 * REACH];
        for (rises, weight) in self.rises.iter().zip(WEIGHTS) {
            let rises = &rises[part.clone()];
            let top = |hill: &Hill| hill.iter().copied().fold(0.0, f32::max);
            let mut tops: Vec<f32> = rises.iter().map(top).collect();
            tops.sort_by(f32::total_cmp);
            let enough = 0.3 * tops[tops.len() * 9 / 10];
            let mut mean = [0.0f32; 2 * REACH];
            for hill in rises.iter().filter(|hill| top(hill) > enough) {
                let share = hill.iter().map(|x| x / rises.len() as f32);
                mean.iter_mut().zip(share).for_each(|(sum, x)| *sum += x);
            }
            let mut sorted = mean;
            sorted.sort_by(f32::total_cmp);
            let scale = weight / (sorted[REACH] + 0.05);
            total
                .iter_mut()
                .zip(&mean)
                .for_each(|(sum, x)| *sum += x * scale);
        }
        let (at, clear) = foot(&total)?;
        let count = beats.len() as f64;
        // Rounding to steps is fair on average, but the rest is known.
        let rest = beats.iter().map(|beat| beat.1).sum::<f64>() / count;
        Some(Shift {
            time: beats.iter().map(|beat| beat.0).sum::<f64>() / count,
            by: (at - REACH as f64) * STEP as f64 / RATE as f64 - 0.0005 + rest,
            clear,
        })
    }
}

/// How much louder each step is than a little before.
fn rise(beat: &[f32], floor: f32) -> Hill {
    let level = |n: usize| {
        let part = &beat[n + 1 - RISE..=n];
        (part.iter().sum::<f32>() / RISE as f32 + floor).ln()
    };
    std::array::from_fn(|n| (level(SETTLE + n) - level(SETTLE + n - RISE)).max(0.0))
}

/// Where the highest hill begins, and how high it is above the ground.
fn foot(total: &Hill) -> Option<(f64, f64)> {
    let mut sorted = *total;
    sorted.sort_by(f32::total_cmp);
    let ground = sorted[REACH / 2];
    let top = (24..120).max_by(|a, b| total[*a].total_cmp(&total[*b]))?;
    if total[top] < 1.6 * ground + 0.2 {
        return None;
    }
    let edge = ground + 0.35 * (total[top] - ground);
    let at = (1..=top).rev().find(|n| total[n - 1] <= edge)?;
    let part = (total[at] - edge) / (total[at] - total[at - 1] + 1e-9);
    Some((at as f64 - f64::from(part), f64::from(total[top] - ground)))
}
