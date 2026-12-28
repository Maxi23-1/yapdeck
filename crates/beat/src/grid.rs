//! Where the beats are. First they are followed one by one, then a straight line is put through them
//! if there is one, because most music is made with a machine that keeps time perfectly.

use crate::{
    attack::{Attacks, Shift},
    hear::{Heard, Rise, PACE},
    tempo::{Tempogram, SLOWEST},
    Frame,
};
use realfft::num_complex::Complex64;
use std::f64::consts::TAU;

const STEP: f64 = 1.0 / PACE as f64;
/// Beats this close to a line belong to it.
const CLOSE: f64 = 0.02;
/// Share of the beats that have to be on a line before it is believed.
const STRAIGHT: f32 = 0.7;
/// Share from which hits between the beats count too.
const ENOUGH: f32 = 0.35;
/// Rises are heard this much after a sound begins. Measured with drums.
const LATE: f64 = 0.008;

#[derive(Debug, Default)]
pub struct Beats {
    /// Seconds.
    pub times: Vec<f64>,
    pub bpm: f64,
    pub sure: f32,
}

/// A beat that was heard, and how strongly.
#[derive(Clone, Copy)]
struct Hit {
    time: f64,
    weight: f64,
}

/// `time = first + period * n`
#[derive(Clone, Copy, Debug)]
struct Line {
    first: f64,
    period: f64,
}

impl Line {
    fn off(&self, time: f64) -> f64 {
        let beat = ((time - self.first) / self.period).round();
        time - self.first - self.period * beat
    }
}

pub fn find(heard: &Heard, even: &Rise, frames: i64, read: &impl Fn(i64, &mut [Frame])) -> Beats {
    let steps = even.all.len();
    // Less than a few beats are none.
    if steps < 3 * PACE {
        return Beats::default();
    }
    let gram = Tempogram::new(even);
    let (tempo, clear) = gram.best();
    let mix: Vec<f32> = even
        .low
        .iter()
        .zip(&even.middle)
        .zip(&even.high)
        .map(|((low, middle), high)| low + 0.8 * middle + 0.5 * high)
        .collect();
    let soft = blur(&mix, 2.0);

    let period = 60.0 / f64::from(tempo);
    let hits = follow(&soft, |_| tempo);
    if hits.len() < 4 {
        return Beats::default();
    }
    let (line, mut sure) = straight(&hits, &mix, &soft, period);
    let mut times;
    let is_straight = sure >= STRAIGHT;
    if is_straight {
        let mut line = Line {
            first: line.first.rem_euclid(line.period),
            ..line
        };
        if is_off_beat(
            even,
            |n| line.first + line.period * n as f64,
            heard.duration,
            line.period,
        ) {
            line.first += line.period / 2.0;
        }
        times = all_beats(line, heard.duration);
    } else {
        let path = gram.path();
        let hits = follow(&soft, |step| path[gram.look_at(step)]);
        let (smooth, steady) = calm(&hits);
        sure = sure.max(steady * 0.8);
        times = smooth;
        let gap = median(times.windows(2).map(|pair| pair[1] - pair[0]).collect());
        if is_off_beat(
            even,
            |n| times.get(n).copied().unwrap_or(f64::MAX),
            heard.duration,
            gap,
        ) {
            times = times
                .windows(2)
                .map(|pair| (pair[0] + pair[1]) / 2.0)
                .collect();
        }
        fill_ends(&mut times, heard.duration);
    }
    if times.len() < 4 || !is_music(heard, sure, clear) {
        return Beats::default();
    }

    let attacks = Attacks::new(&times, frames, read);
    let whole = attacks.shift(0..attacks.len());
    let by = whole.map_or(-LATE, |shift| shift.by);
    let middle = heard.duration / 2.0;
    let slope = if is_straight {
        lean(&attacks, by, middle)
    } else {
        Lean::default()
    };
    let moved = |time: f64| time + by + slope.by + slope.per_second * (time - middle);
    times.iter_mut().for_each(|time| *time = moved(*time));
    times.retain(|time| (0.0..heard.duration).contains(time));
    let bpm = if is_straight {
        60.0 / (line.period * (1.0 + slope.per_second))
    } else {
        60.0 / median(times.windows(2).map(|pair| pair[1] - pair[0]).collect())
    };
    let (bpm, times) = round_tempo(bpm, times, is_straight);
    Beats {
        times,
        bpm,
        sure: sure.clamp(0.0, 1.0),
    }
}

/// What is left to correct on a line, in seconds and against the middle of the song.
#[derive(Clone, Copy, Debug, Default)]
struct Lean {
    by: f64,
    per_second: f64,
}

/// A line through rises of 10 ms leaves a few milliseconds at the ends of a song. The exact attacks
/// in parts of it show how many.
fn lean(attacks: &Attacks, by: f64, middle: f64) -> Lean {
    const PART: usize = 32;
    const PARTS: usize = 12;
    /// Seconds that parts may disagree by.
    const NEAR: f64 = 0.012;
    const FAIR: f64 = 0.0025;
    let size = (attacks.len() / PARTS).max(PART);
    let parts: Vec<Shift> = (0..attacks.len() / size)
        .filter_map(|n| attacks.shift(n * size..(n + 1) * size))
        .filter(|part| (part.by - by).abs() < NEAR)
        .collect();
    if parts.len() < 3 {
        return Lean::default();
    }
    let mut lean = Lean {
        by: median(parts.iter().map(|part| part.by - by).collect()),
        per_second: 0.0,
    };
    let off =
        |lean: Lean, part: &Shift| part.by - by - lean.by - lean.per_second * (part.time - middle);
    for _ in 0..10 {
        let [mut w, mut wx, mut wy, mut wxx, mut wxy] = [0.0; 5];
        for part in &parts {
            let weight = part.clear / (1.0 + (off(lean, part) / 0.001).powi(2));
            let (x, y) = (part.time - middle, part.by - by);
            w += weight;
            wx += weight * x;
            wy += weight * y;
            wxx += weight * x * x;
            wxy += weight * x * y;
        }
        let below = w * wxx - wx * wx;
        if below < 1e-9 {
            return Lean::default();
        }
        let per_second = (w * wxy - wx * wy) / below;
        lean = Lean {
            by: (wy - per_second * wx) / w,
            per_second,
        };
    }
    let rest = median(parts.iter().map(|part| off(lean, part).abs()).collect());
    if rest < FAIR && (lean.per_second * middle).abs() < NEAR {
        lean
    } else {
        Lean::default()
    }
}

fn is_music(heard: &Heard, sure: f32, clear: f32) -> bool {
    // A tone that just stays there rises a little too.
    const FAINT: f32 = 0.04;
    let mut rises = heard.rise.all.clone();
    let place = rises.len() * 49 / 50;
    let strong = *rises.select_nth_unstable_by(place, f32::total_cmp).1;
    strong > FAINT && (sure > 0.35 || clear > 0.08)
}

/// Songs are made at whole tempi. If this is as good as one, it is one.
fn round_tempo(bpm: f64, mut times: Vec<f64>, is_straight: bool) -> (f64, Vec<f64>) {
    let whole = bpm.round();
    let (Some(first), Some(last)) = (times.first(), times.last()) else {
        return (bpm, times);
    };
    let drift = (last - first) * (bpm / whole - 1.0).abs();
    if !is_straight || (bpm - whole).abs() > 0.02 || drift > 0.006 {
        return (bpm, times);
    }
    // The middle stays, so the ends move as little as possible.
    let middle = (first + last) / 2.0;
    for time in &mut times {
        *time = middle + (*time - middle) * bpm / whole;
    }
    (whole, times)
}

fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.5;
    }
    let middle = values.len() / 2;
    *values.select_nth_unstable_by(middle, f64::total_cmp).1
}

fn blur(values: &[f32], width: f32) -> Vec<f32> {
    let reach = (3.0 * width) as usize;
    let weights: Vec<f32> = (0..=2 * reach)
        .map(|n| (-0.5 * ((n as f32 - reach as f32) / width).powi(2)).exp())
        .collect();
    let sum: f32 = weights.iter().sum();
    (0..values.len())
        .map(|n| {
            let pairs = weights.iter().enumerate();
            let part =
                pairs.filter_map(|(k, w)| Some(values.get((n + k).checked_sub(reach)?)? * w));
            part.sum::<f32>() / sum
        })
        .collect()
}

/// Finds the chain of rises that is strongest and most even (Ellis 2007). The tempo may change on
/// the way.
fn follow(soft: &[f32], tempo_at: impl Fn(usize) -> f32) -> Vec<Hit> {
    const STIFF: f64 = 100.0;
    let count = soft.len() as f64;
    let mean = soft.iter().map(|x| f64::from(*x)).sum::<f64>() / count;
    let spread = soft
        .iter()
        .map(|x| (f64::from(*x) - mean).powi(2))
        .sum::<f64>()
        / count;
    let scale = 1.0 / (spread.sqrt() + 1e-9);
    let logs: Vec<f64> = (0..(120 * PACE) / SLOWEST as usize + 2)
        .map(|n| (n as f64).ln())
        .collect();

    let mut score: Vec<f64> = Vec::with_capacity(soft.len());
    let mut before = vec![usize::MAX; soft.len()];
    let mut gap = 0.0;
    for (n, x) in soft.iter().enumerate() {
        gap = 60.0 * PACE as f64 / f64::from(tempo_at(n));
        let log = gap.ln();
        let mut best = 0.0;
        for back in ((gap / 2.0) as usize).max(1)..=((gap * 2.0) as usize).min(n) {
            let value = score[n - back] - STIFF * (logs[back] - log).powi(2);
            if value > best {
                best = value;
                before[n] = n - back;
            }
        }
        score.push(f64::from(*x) * scale + best);
    }
    let last = soft.len().saturating_sub(1 + gap as usize);
    let end = (last..soft.len()).max_by(|a, b| score[*a].total_cmp(&score[*b]));
    let mut chain = Vec::new();
    let mut at = end;
    while let Some(n) = at {
        chain.push(n);
        at = Some(before[n]).filter(|n| *n != usize::MAX);
    }
    chain.reverse();
    chain.into_iter().filter_map(|n| sharpen(soft, n)).collect()
}

/// The top of the rise near a step, between the steps.
fn sharpen(soft: &[f32], near: usize) -> Option<Hit> {
    let (from, to) = (
        near.saturating_sub(3).max(1),
        (near + 5).min(soft.len() - 1),
    );
    let top = (from..to).max_by(|a, b| soft[*a].total_cmp(&soft[*b]))?;
    let [a, b, c] = [soft[top - 1], soft[top], soft[top + 1]].map(f64::from);
    let bend = a - 2.0 * b + c;
    let off = if bend < 0.0 {
        (0.5 * (a - c) / bend).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    (b > 0.0).then_some(Hit {
        time: (top as f64 + off) * STEP,
        weight: b,
    })
}

/// The best straight line through the hits, and the share of them that is on it. In quiet parts the
/// hits are often between two beats, which speaks for the line as well if there is enough else.
fn straight(hits: &[Hit], mix: &[f32], soft: &[f32], period: f64) -> (Line, f32) {
    let usual = median(
        hits.windows(2)
            .map(|pair| pair[1].time - pair[0].time)
            .collect(),
    );
    let overall = (hits[hits.len() - 1].time - hits[0].time) / (hits.len() - 1) as f64;
    let mut seeds = vec![pulse(mix, period), usual, overall];
    let bpm = 60.0 / usual;
    let whole = (bpm * 0.985).ceil() as i32..=(bpm * 1.015) as i32;
    seeds.extend(whole.map(|bpm| 60.0 / f64::from(bpm)));

    let mut best = (
        Line {
            first: 0.0,
            period: usual,
        },
        0.0f32,
    );
    for seed in seeds {
        let line = fit(
            hits,
            Line {
                first: phase(soft, seed),
                period: seed,
            },
        );
        let all: f64 = hits.iter().map(|hit| hit.weight).sum();
        let close = hits.iter().filter(|hit| line.off(hit.time).abs() < CLOSE);
        let share = (close.map(|hit| hit.weight).sum::<f64>() / all) as f32;
        let halves = Line {
            period: line.period / 2.0,
            ..line
        };
        let close = hits.iter().filter(|hit| halves.off(hit.time).abs() < CLOSE);
        let either = (close.map(|hit| hit.weight).sum::<f64>() / all) as f32;
        let share = if share > ENOUGH {
            share.max(0.95 * either)
        } else {
            share
        };
        if (line.period / usual - 1.0).abs() < 0.03 && share > best.1 + 0.01 {
            best = (line, share);
        }
    }
    best
}

/// Weighted least squares. What is far away counts less and less.
fn fit(hits: &[Hit], mut line: Line) -> Line {
    for _ in 0..8 {
        let off = median(hits.iter().map(|hit| line.off(hit.time).abs()).collect());
        let scale = (1.5 * off).max(0.006);
        let [mut w, mut wn, mut wt, mut wnn, mut wnt] = [0.0; 5];
        for hit in hits {
            let n = ((hit.time - line.first) / line.period).round();
            let weight = hit.weight / (1.0 + (line.off(hit.time) / scale).powi(2));
            w += weight;
            wn += weight * n;
            wt += weight * hit.time;
            wnn += weight * n * n;
            wnt += weight * n * hit.time;
        }
        let below = w * wnn - wn * wn;
        if below.abs() < 1e-9 {
            break;
        }
        let period = (w * wnt - wn * wt) / below;
        if !(0.1..3.0).contains(&period) {
            break;
        }
        line = Line {
            first: (wt - period * wn) / w,
            period,
        };
    }
    line
}

/// Where in a period the rises are.
fn phase(soft: &[f32], period: f64) -> f64 {
    let turn = Complex64::from_polar(1.0, -TAU * STEP / period);
    let (mut at, mut sum) = (Complex64::new(1.0, 0.0), Complex64::default());
    for (n, x) in soft.iter().enumerate() {
        if n % 4096 == 0 {
            at = Complex64::from_polar(1.0, -TAU * STEP / period * n as f64);
        }
        sum += at * f64::from(*x);
        at *= turn;
    }
    -sum.arg() / TAU * period
}

/// Makes the period much more exact, from how the beat and its parts go on through the whole song.
fn pulse(mix: &[f32], period: f64) -> f64 {
    const TIMES: usize = 4;
    const PART: usize = 25;
    // Longer than this says nothing new.
    let mix = &mix[..mix.len().min(600 * PACE)];
    let seconds = mix.len() as f64 * STEP;
    let middle = 1.0 / period;
    let mean = mix.iter().map(|x| f64::from(*x)).sum::<f64>() / mix.len() as f64;
    // Turned back by the middle frequency almost nothing moves any more, so a few sums are enough.
    let slow: Vec<Vec<Complex64>> = (1..=TIMES)
        .map(|times| {
            let speed = -TAU * middle * times as f64 * STEP;
            let part = |(k, part): (usize, &[f32])| {
                let one = |(n, x): (usize, &f32)| {
                    Complex64::from_polar(f64::from(*x) - mean, speed * (k * PART + n) as f64)
                };
                part.iter().enumerate().map(one).sum()
            };
            mix.chunks(PART).enumerate().map(part).collect()
        })
        .collect();
    let step = 0.03 / seconds;
    let reach = (0.03 * middle / step) as i32;
    let strength = |n: i32| -> f64 {
        let one = |(times, sums): (usize, &Vec<Complex64>)| {
            let speed = -TAU * f64::from(n) * step * (times + 1) as f64 * STEP * PART as f64;
            let turn = Complex64::from_polar(1.0, speed);
            let start = Complex64::new(1.0, 0.0);
            let add = |(at, sum): (Complex64, Complex64), x: &Complex64| (at * turn, sum + at * x);
            sums.iter()
                .fold((start, Complex64::default()), add)
                .1
                .norm()
        };
        slow.iter().enumerate().map(one).sum()
    };
    let all: Vec<f64> = (-reach..=reach).map(strength).collect();
    let top = (0..all.len())
        .max_by(|a, b| all[*a].total_cmp(&all[*b]))
        .unwrap_or(0);
    let mut off = 0.0;
    if top > 0 && top + 1 < all.len() {
        let (a, b, c) = (all[top - 1], all[top], all[top + 1]);
        let bend = a - 2.0 * b + c;
        if bend < 0.0 {
            off = 0.5 * (a - c) / bend;
        }
    }
    1.0 / (middle + (top as f64 - f64::from(reach) + off) * step)
}

/// Snares are on the beat and almost never between two beats. The bass is a much worse sign.
fn is_off_beat(even: &Rise, beat: impl Fn(usize) -> f64, duration: f64, period: f64) -> bool {
    let strength = |curve: &[f32], shift: f64| {
        let (mut sum, mut count) = (0.0, 1e-6);
        for time in (0..)
            .map(|n| beat(n) + shift)
            .take_while(|time| *time < duration - 0.05)
        {
            let at = (time * PACE as f64).round().max(1.0) as usize;
            let around = &curve[(at - 1).min(curve.len())..(at + 2).min(curve.len())];
            sum += around.iter().copied().fold(0.0, f32::max);
            count += 1.0;
        }
        sum / count
    };
    let vote = |curve: &[f32], weight: f32| {
        let soft = blur(curve, 1.0);
        let (on, off) = (strength(&soft, 0.0), strength(&soft, period / 2.0));
        weight * ((off + 0.02) / (on + 0.02)).ln()
    };
    vote(&even.middle, 3.0) + vote(&even.low, 0.5) + vote(&even.high, 0.3) > 0.1
}

fn all_beats(line: Line, duration: f64) -> Vec<f64> {
    // One before the start, it may move in when the beats are made exact.
    let first = line.first - (line.first / line.period).ceil() * line.period;
    let count = ((duration - first) / line.period) as usize + 2;
    (0..count).map(|n| first + n as f64 * line.period).collect()
}

/// Real players are never exact, but they are smooth. Takes the jitter out of what was heard, and
/// tells how much of it was close to that.
fn calm(hits: &[Hit]) -> (Vec<f64>, f32) {
    const STIFF: f64 = 10.0;
    let count = hits.len();
    if count < 8 {
        return (hits.iter().map(|hit| hit.time).collect(), 0.0);
    }
    let most = hits.iter().map(|hit| hit.weight).fold(0.0, f64::max);
    let trust: Vec<f64> = hits
        .iter()
        .map(|hit| (hit.weight / most).max(0.1))
        .collect();
    // The smallest sum of squared errors plus squared changes of tempo: a system with five diagonals.
    let mut rows = vec![[0.0f64; 3]; count];
    let mut right: Vec<f64> = hits
        .iter()
        .zip(&trust)
        .map(|(hit, g)| hit.time * g)
        .collect();
    for (row, g) in rows.iter_mut().zip(&trust) {
        row[0] = *g;
    }
    for n in 1..count - 1 {
        for (a, one) in [(n - 1, 1.0), (n, -2.0), (n + 1, 1.0)] {
            for (b, other) in [(n - 1, 1.0), (n, -2.0), (n + 1, 1.0)] {
                if b >= a {
                    rows[a][b - a] += STIFF * one * other;
                }
            }
        }
    }
    for n in 0..count {
        let row = rows[n];
        for k in 1..3.min(count - n) {
            let share = row[k] / row[0];
            for m in k..3 {
                rows[n + k][m - k] -= share * row[m];
            }
            right[n + k] -= share * right[n];
        }
    }
    for n in (0..count).rev() {
        for k in 1..3.min(count - n) {
            right[n] -= rows[n][k] * right[n + k];
        }
        right[n] /= rows[n][0];
    }
    let all: f64 = hits.iter().map(|hit| hit.weight).sum();
    let near = hits
        .iter()
        .zip(&right)
        .filter(|(hit, time)| (hit.time - *time).abs() < CLOSE);
    let share = near.map(|(hit, _)| hit.weight).sum::<f64>() / all;
    (right, share as f32)
}

/// The beat goes on before the first and after the last one that was heard.
fn fill_ends(times: &mut Vec<f64>, duration: f64) {
    if times.len() < 5 {
        return;
    }
    let first = (times[4] - times[0]) / 4.0;
    let last = (times[times.len() - 1] - times[times.len() - 5]) / 4.0;
    let mut early: Vec<f64> = (1..)
        .map(|n| times[0] - first * f64::from(n))
        .take_while(|time| *time > -first)
        .collect();
    early.reverse();
    let end = times[times.len() - 1];
    let late = (1..)
        .map(|n| end + last * f64::from(n))
        .take_while(|time| *time < duration);
    times.extend(late);
    times.splice(..0, early);
}

/// Which beat of the first four opens a bar.
pub fn downbeat(heard: &Heard, even: &Rise, times: &[f64]) -> usize {
    if times.len() < 8 {
        return 0;
    }
    let bar = Bar::new(heard, even, times);
    (0..4)
        .max_by(|a, b| bar.score(*a).total_cmp(&bar.score(*b)))
        .unwrap_or(0)
}

/// What tells the first beat of a bar from the others.
struct Bar {
    kick: [f32; 4],
    /// Harmony changes with the bar more than within it.
    change: [f32; 4],
    /// So does everything else, every now and then.
    turn: [f32; 4],
    snare: [f32; 4],
}

impl Bar {
    fn new(heard: &Heard, even: &Rise, times: &[f64]) -> Self {
        let hit = |curve: &[f32]| -> Vec<f32> {
            let one = |time: &f64| {
                let at = (time * PACE as f64).round().max(0.0) as usize;
                let range = at.saturating_sub(3).min(curve.len())..(at + 4).min(curve.len());
                curve[range].iter().copied().fold(0.0, f32::max)
            };
            times.iter().map(one).collect()
        };
        let looks: Vec<(Vec<f32>, Vec<f32>)> = times
            .windows(2)
            .map(|pair| {
                let colour = heard.colour_between(pair[0], pair[1]);
                let late = heard.colour_between(pair[0] + 0.03, pair[1]);
                let range = heard.bands.partition_point(|hertz| *hertz <= 50.0)
                    ..heard.bands.partition_point(|hertz| *hertz < 1200.0);
                (colour, unit(&late[range]))
            })
            .collect();
        let count = looks.len();
        let mut change = vec![0.0; count];
        let mut turn = vec![0.0; count];
        for n in 1..count {
            let before = average(looks[n.saturating_sub(2)..n].iter().map(|look| &look.1));
            let after = average(looks[n..(n + 2).min(count)].iter().map(|look| &look.1));
            change[n] = 1.0 - cosine(&before, &after);
        }
        for n in 4..count.saturating_sub(4) {
            let before = average(looks[n - 4..n].iter().map(|look| &look.0));
            let after = average(looks[n..n + 4].iter().map(|look| &look.0));
            let apart = before.iter().zip(&after).map(|(a, b)| (a - b).abs());
            turn[n] = apart.sum::<f32>() / before.len() as f32;
        }
        Self {
            kick: contrast(&hit(&even.low)),
            change: contrast(&change),
            turn: contrast(&turn),
            snare: contrast(&hit(&even.middle)),
        }
    }

    fn score(&self, first: usize) -> f32 {
        let snare = |n: usize| self.snare[(first + n) % 4];
        let back = (snare(1) + snare(3) - snare(0) - snare(2)) / 2.0;
        0.5 * self.kick[first] + 2.0 * self.change[first] + self.turn[first] + 0.7 * back
    }
}

/// How much each place in the bar stands out.
fn contrast(values: &[f32]) -> [f32; 4] {
    let count = values.len() as f32;
    let mean = values.iter().sum::<f32>() / count;
    let spread = values.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / count;
    let places: [f32; 4] = std::array::from_fn(|place| {
        let mine = values.iter().skip(place).step_by(4);
        mine.clone().sum::<f32>() / mine.count().max(1) as f32
    });
    let middle = places.iter().sum::<f32>() / 4.0;
    places.map(|x| (x - middle) / (spread.sqrt() + 1e-6))
}

pub fn average<'a>(rows: impl Iterator<Item = &'a Vec<f32>>) -> Vec<f32> {
    let mut count = 0.0;
    let mut sum = Vec::new();
    for row in rows {
        sum.resize(row.len(), 0.0);
        sum.iter_mut().zip(row).for_each(|(sum, x)| *sum += x);
        count += 1.0;
    }
    sum.iter_mut().for_each(|x: &mut f32| *x /= count);
    sum
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(1e-9)
}

/// Without its mean, and as long as 1.
fn unit(values: &[f32]) -> Vec<f32> {
    let mean = values.iter().sum::<f32>() / values.len().max(1) as f32;
    let size = values
        .iter()
        .map(|x| (x - mean).powi(2))
        .sum::<f32>()
        .sqrt();
    values.iter().map(|x| (x - mean) / (size + 1e-6)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_ignores_what_is_not_on_it() {
        let hits: Vec<Hit> = (0..200)
            .map(|n| {
                let wrong = if n % 7 == 3 { 0.09 } else { 0.0 };
                Hit {
                    time: 0.3 + f64::from(n) * 0.47 + wrong,
                    weight: 1.0,
                }
            })
            .collect();
        let line = fit(
            &hits,
            Line {
                first: 0.29,
                period: 0.4702,
            },
        );
        assert!(
            (line.period - 0.47).abs() < 1e-5 && line.off(0.3).abs() < 1e-3,
            "{line:?}"
        );
    }

    #[test]
    fn calm_beats_keep_a_slow_change_and_lose_the_jitter() {
        let real: Vec<f64> = (0..100)
            .map(|n| f64::from(n) * 0.5 + f64::from(n * n) * 2e-4)
            .collect();
        let jitter = |n: usize| 0.008 * ((n * 7919) % 13) as f64 / 6.0 - 0.008;
        let hits: Vec<Hit> = real
            .iter()
            .enumerate()
            .map(|(n, time)| Hit {
                time: time + jitter(n),
                weight: 1.0,
            })
            .collect();
        let (smooth, share) = calm(&hits);
        let error = |times: &mut dyn Iterator<Item = f64>| {
            times
                .zip(&real)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt()
        };
        let before = error(&mut hits.iter().map(|hit| hit.time));
        let after = error(&mut smooth.iter().copied());
        assert!(
            after < 0.6 * before && share > 0.95,
            "{before} {after} {share}"
        );
    }

    #[test]
    fn the_beat_goes_on_at_both_ends() {
        let mut times: Vec<f64> = (0..10).map(|n| 2.1 + f64::from(n) * 0.5).collect();
        fill_ends(&mut times, 10.0);
        assert!(
            (times[0] - -0.4).abs() < 1e-9 && times.len() == 21,
            "{times:?}"
        );
        assert!(times
            .windows(2)
            .all(|pair| (pair[1] - pair[0] - 0.5).abs() < 1e-9));
    }
}
