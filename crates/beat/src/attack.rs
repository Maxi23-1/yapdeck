//! Finds the exact moment at which the sounds on the beat begin. All beats are laid on top of each
//! other, so that what they share stands out.

use crate::{filter::Biquad, Frame, RATE};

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

/// How far the beats are from where the sounds begin, in seconds. Nothing if that is not clear.
pub fn shift(times: &[f64], frames: i64, read: &impl Fn(i64, &mut [Frame])) -> Option<f64> {
    let every = times.len().div_ceil(MOST).max(1);
    let step = |time: f64| (time * RATE as f64 / STEP as f64).round() as i64;
    let last = frames / STEP as i64;
    let starts: Vec<i64> = times
        .iter()
        .step_by(every)
        .map(|time| step(*time) - (REACH + SETTLE) as i64)
        .filter(|start| *start > -(SETTLE as i64) && start + (LENGTH as i64) < last)
        .collect();
    // Rounding to steps is fair on average, but the rest is known.
    let rest: f64 = times
        .iter()
        .step_by(every)
        .map(|time| step(*time) as f64 * STEP as f64 / RATE as f64 - time)
        .sum::<f64>()
        / times.len().div_ceil(every).max(1) as f64;
    if starts.len() < 4 {
        return None;
    }

    let rate = RATE as f32;
    let bands = [
        ([Biquad::high(rate, 40.0), Biquad::low(rate, 180.0)], 1.0),
        ([Biquad::high(rate, 300.0), Biquad::low(rate, 2500.0)], 1.0),
        (
            [
                Biquad::high(rate, 4000.0),
                Biquad::raw([1.0, 0.0, 0.0], [0.0; 2]),
            ],
            0.7,
        ),
    ];
    let mut energy: [Vec<f32>; 3] =
        std::array::from_fn(|_| Vec::with_capacity(starts.len() * LENGTH));
    let mut buffer = vec![[0.0; 2]; LENGTH * STEP];
    for start in &starts {
        read(start * STEP as i64, &mut buffer);
        for ((filters, _), energy) in bands.iter().zip(&mut energy) {
            let mut filters = *filters;
            for part in buffer.chunks(STEP) {
                let mut sum = 0.0;
                for [left, right] in part {
                    let y = filters[0].next((left + right) / 2.0);
                    sum += filters[1].next(y).powi(2);
                }
                energy.push(sum / STEP as f32);
            }
        }
    }

    let mut total = [0.0f32; 2 * REACH];
    for ((_, weight), energy) in bands.iter().zip(&energy) {
        let mut sorted: Vec<f32> = energy.clone();
        let place = sorted.len() * 99 / 100;
        let loud = *sorted.select_nth_unstable_by(place, f32::total_cmp).1;
        let rises: Vec<[f32; 2 * REACH]> = energy
            .chunks(LENGTH)
            .map(|beat| rise(beat, 1e-3 * loud + 1e-12))
            .collect();
        let tops: Vec<f32> = rises
            .iter()
            .map(|rise| rise.iter().copied().fold(0.0, f32::max))
            .collect();
        let mut sorted = tops.clone();
        sorted.sort_by(f32::total_cmp);
        let enough = 0.3 * sorted[sorted.len() * 9 / 10];
        let mut mean = [0.0f32; 2 * REACH];
        for (rise, _) in rises.iter().zip(&tops).filter(|(_, top)| **top > enough) {
            mean.iter_mut()
                .zip(rise)
                .for_each(|(sum, x)| *sum += x / rises.len() as f32);
        }
        let mut sorted = mean;
        sorted.sort_by(f32::total_cmp);
        let scale = weight / (sorted[REACH] + 0.05);
        total
            .iter_mut()
            .zip(&mean)
            .for_each(|(sum, x)| *sum += x * scale);
    }
    foot(&total).map(|at| (at - REACH as f64) * STEP as f64 / RATE as f64 - 0.0005 + rest)
}

/// How much louder each step is than a little before.
fn rise(beat: &[f32], floor: f32) -> [f32; 2 * REACH] {
    let level = |n: usize| {
        let part = &beat[n + 1 - RISE..=n];
        (part.iter().sum::<f32>() / RISE as f32 + floor).ln()
    };
    std::array::from_fn(|n| (level(SETTLE + n) - level(SETTLE + n - RISE)).max(0.0))
}

/// Where the highest hill begins.
fn foot(total: &[f32; 2 * REACH]) -> Option<f64> {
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
    Some(at as f64 - f64::from(part))
}
