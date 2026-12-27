//! Splits a song into its parts and tells what each one is. Parts begin where many things change at
//! once, and last a round number of bars.

use crate::{
    grid::cosine,
    hear::{between, Heard, PACE, SHADES},
    tone::notes_between,
    Label, Section,
};

/// Length of a bar without beats, in seconds.
const FREE_BAR: f64 = 2.0;
/// No part is longer, in bars.
const LONGEST: usize = 32;
const TIMBRE: usize = 12;
/// Notes and timbre, which stay the same when a part comes back, then loudness and levels.
const ALIKE: usize = 12 + TIMBRE;
const FEATURES: usize = ALIKE + 5;

struct Bar {
    from: f64,
    to: f64,
    /// Each feature against the whole song.
    features: [f32; FEATURES],
    /// dB
    loud: f32,
    low: f32,
    /// How much happens.
    busy: f32,
    sung: f32,
    energy: f32,
}

/// A stretch of bars that belongs together.
struct Part {
    from: usize,
    to: usize,
    energy: f32,
    voice: f32,
    label: Label,
}

/// Bars open on every fourth beat from `downbeat`.
pub fn find(
    heard: &Heard,
    cents: f32,
    times: &[f64],
    downbeat: usize,
    start: f64,
    end: f64,
) -> Vec<Section> {
    let edges = edges(times, downbeat, start, end);
    if edges.len() < 2 {
        return Vec::new();
    }
    let mut bars = listen(heard, cents, &edges);
    weigh(&mut bars);
    let cuts = cut(&bars);
    let mut parts: Vec<Part> = cuts
        .windows(2)
        .map(|pair| {
            let mine = &bars[pair[0]..pair[1]];
            let mean =
                |value: fn(&Bar) -> f32| mine.iter().map(value).sum::<f32>() / mine.len() as f32;
            Part {
                from: pair[0],
                to: pair[1],
                energy: mean(|bar| bar.energy),
                voice: mean(|bar| bar.sung),
                label: Label::Verse,
            }
        })
        .collect();
    // A single loud bar is not what the others are measured against.
    let longest = parts
        .iter()
        .map(|part| part.to - part.from)
        .max()
        .unwrap_or(0);
    let long = parts
        .iter()
        .filter(|part| part.to - part.from >= longest.min(4));
    let most = long.map(|part| part.energy).fold(1e-6, f32::max);
    for part in &mut parts {
        part.energy = (part.energy / most).min(1.0);
    }
    if !times.is_empty() && parts.len() > 2 {
        name(&mut parts, &bars);
    }
    parts
        .iter()
        .map(|part| Section {
            from: bars[part.from].from,
            to: bars[part.to - 1].to,
            energy: part.energy,
            voice: part.voice,
            label: part.label,
        })
        .collect()
}

/// Where bars begin, and where the last one ends.
fn edges(times: &[f64], downbeat: usize, start: f64, end: f64) -> Vec<f64> {
    let mut edges: Vec<f64> = if times.is_empty() {
        let count = ((end - start) / FREE_BAR).floor().max(1.0) as usize;
        (0..count).map(|n| start + n as f64 * FREE_BAR).collect()
    } else {
        let mut bars: Vec<f64> = times.iter().skip(downbeat).step_by(4).copied().collect();
        // Bars in which nothing is heard yet, or no more, are not part of the song.
        let bar = (times[times.len() - 1] - times[0]) / (times.len() - 1) as f64 * 4.0;
        let first = bars
            .iter()
            .filter(|time| **time + bar * 0.75 < start)
            .count();
        bars.drain(..first.min(bars.len()));
        while bars.last().is_some_and(|last| *last > end - bar * 0.5) {
            bars.pop();
        }
        bars
    };
    if edges.last().is_some_and(|last| end > *last) {
        edges.push(end);
    }
    edges
}

fn listen(heard: &Heard, cents: f32, edges: &[f64]) -> Vec<Bar> {
    let step = 1.0 / PACE as f64;
    let mean = |values: &[f32], from: f64, to: f64| {
        let range = between(from, to, step, values.len());
        let count = range.len().max(1) as f32;
        values[range].iter().sum::<f32>() / count
    };
    let low = heard.bands.partition_point(|hertz| *hertz < 220.0);
    let high = heard.bands.partition_point(|hertz| *hertz < 1760.0);
    let voice = sung(heard);
    edges
        .windows(2)
        .map(|pair| {
            let (from, to) = (pair[0], pair[1]);
            let colour: Vec<f32> = heard
                .colour_between(from, to)
                .iter()
                .map(|level| level / SHADES)
                .collect();
            let level = |bands: &[f32]| bands.iter().sum::<f32>() / bands.len().max(1) as f32;
            let levels = [
                level(&colour[..low]),
                level(&colour[low..high]),
                level(&colour[high..]),
            ];
            let loud = 10.0 * (mean(&heard.power, from, to) + 1e-9).log10();
            let busy = mean(&heard.rise.all, from, to);

            let mut features = [0.0; FEATURES];
            let notes = notes_between(heard, cents, from, to);
            let size = notes.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
            features
                .iter_mut()
                .zip(&notes)
                .for_each(|(slot, x)| *slot = x / size);
            // The outline of the spectrum, as a few smooth waves.
            for (n, slot) in features[12..ALIKE].iter_mut().enumerate() {
                let speed = std::f32::consts::PI * (n + 1) as f32 / colour.len() as f32;
                let wave = |(k, x): (usize, &f32)| x * (speed * (k as f32 + 0.5)).cos();
                *slot = colour.iter().enumerate().map(wave).sum();
            }
            features[ALIKE..].copy_from_slice(&[loud, busy, levels[0], levels[1], levels[2]]);
            let sung = mean(&voice, from, to);
            Bar {
                from,
                to,
                features,
                loud,
                low: levels[0],
                busy,
                sung,
                energy: 0.0,
            }
        })
        .collect()
}

/// For each step, 1 if somebody seems to sing. Voices are in the middle and made of tones, while
/// what plays along is spread to the sides.
fn sung(heard: &Heard) -> Vec<f32> {
    const AROUND: usize = PACE / 2;
    let count = heard
        .middle
        .len()
        .min(heard.side.len())
        .min(heard.hiss.len());
    let (middle, side): (f32, f32) = (
        heard.middle.iter().sum::<f32>(),
        heard.side.iter().sum::<f32>(),
    );
    if side < middle * 1e-4 {
        // Mono does not tell.
        return vec![0.3; count];
    }
    let quiet = middle / count.max(1) as f32 * 0.03;
    let mut out = Vec::with_capacity(count);
    for from in (0..count).step_by(AROUND) {
        let range = from..(from + AROUND).min(count);
        let mean = |values: &[f32]| values[range.clone()].iter().sum::<f32>() / range.len() as f32;
        let steps = range.clone().map(|n| {
            let ratio = (heard.middle[n] + 1e-10) / (heard.side[n] + 1e-10);
            ((10.0 * ratio.log10() - 3.0) / 12.0).clamp(0.0, 1.0)
        });
        let centre = steps.sum::<f32>() / range.len() as f32;
        let is_sung = mean(&heard.middle) > quiet && centre * (1.0 - mean(&heard.hiss)) > 0.5;
        out.extend(range.clone().map(|_| f32::from(u8::from(is_sung))));
    }
    out
}

/// Brings the features to the same scale, and finds the energy of each bar.
fn weigh(bars: &mut [Bar]) {
    let count = bars.len() as f32;
    for n in 0..FEATURES {
        let mean = bars.iter().map(|bar| bar.features[n]).sum::<f32>() / count;
        let spread = bars
            .iter()
            .map(|bar| (bar.features[n] - mean).powi(2))
            .sum::<f32>()
            / count;
        let weight = match n {
            0..12 => 0.35,
            12..ALIKE => 1.0,
            // Loudness and how much happens tell parts apart better than anything else.
            24..26 => 2.0,
            _ => 0.7,
        };
        let scale = weight / spread.sqrt().max(1e-3);
        bars.iter_mut()
            .for_each(|bar| bar.features[n] = (bar.features[n] - mean) * scale);
    }
    // Each against the strongest bars. Differences too small to be heard are not blown up.
    let scaled = |value: fn(&Bar) -> f32, least: f32| -> Vec<f32> {
        let mut sorted: Vec<f32> = bars.iter().map(value).collect();
        sorted.sort_by(f32::total_cmp);
        let at = |share: f32| sorted[((sorted.len() - 1) as f32 * share) as usize];
        let (top, bottom) = (at(0.95), at(0.05));
        let bottom = bottom.min(top - least).max(top - 2.5 * least);
        bars.iter()
            .map(|bar| ((value(bar) - bottom) / (top - bottom)).clamp(0.0, 1.0))
            .collect()
    };
    let loud = scaled(|bar| bar.loud, 10.0);
    let low = scaled(|bar| bar.low, 1.5);
    let most = bars.iter().map(|bar| bar.busy).fold(1e-6, f32::max);
    let busy = scaled(|bar| bar.busy, most * 0.6);
    for (n, bar) in bars.iter_mut().enumerate() {
        bar.energy = 0.5 * loud[n] + 0.25 * low[n] + 0.25 * busy[n];
    }
}

/// How well a length fits, in bars. Music is made in groups of four and eight.
fn length_bonus(bars: usize) -> f32 {
    match bars {
        4 => -0.6,
        8 => -0.15,
        12 => -0.4,
        16 => -0.05,
        24 => -0.3,
        32 => -0.2,
        6 | 10 | 14 | 20 | 28 => -0.95,
        1..=3 => -2.5,
        _ => -1.5,
    }
}

/// The bars at which parts begin, and the end.
fn cut(bars: &[Bar]) -> Vec<usize> {
    let count = bars.len();
    let news = news(bars);
    // The best way to cut everything before a bar, and where its last part begins.
    let mut best = vec![(0.0f32, 0usize); count + 1];
    for end in 1..=count {
        let options = (end.saturating_sub(LONGEST)..end).map(|from| {
            // Songs may begin and end anywhere.
            let is_loose = from == 0 || end == count;
            let bonus = length_bonus(end - from);
            let bonus = if is_loose { bonus.max(-0.65) } else { bonus };
            (
                best[from].0 + bonus + news.get(end).copied().unwrap_or(0.0),
                from,
            )
        });
        best[end] = options
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or_default();
    }
    let mut cuts = vec![count];
    while let Some(&at) = cuts.last().filter(|at| **at > 0) {
        cuts.push(best[at].1);
    }
    cuts.reverse();
    cuts
}

/// How much is new at the beginning of each bar: before and after it the bars are like each other,
/// but not across it (Foote 2000).
fn news(bars: &[Bar]) -> Vec<f32> {
    let count = bars.len();
    let around = |at: usize, reach: usize| -> f32 {
        let (from, to) = (at.saturating_sub(reach), (at + reach).min(count));
        if at - from < 2 || to - at < 2 {
            return 0.0;
        }
        let near = |bar: usize| {
            let far = if bar < at { at - 1 - bar } else { bar - at } as f32;
            (-0.5 * (far / (reach as f32 / 2.0)).powi(2)).exp()
        };
        // Alike before, after and across, with their weights.
        let mut sums = [[0.0f32; 2]; 3];
        for a in from..to {
            for b in a + 1..to {
                let kind = usize::from(b >= at) + usize::from(a < at && b >= at);
                let weight = near(a) * near(b);
                sums[kind][0] += weight * cosine(&bars[a].features, &bars[b].features);
                sums[kind][1] += weight;
            }
        }
        let [before, after, across] = sums.map(|[sum, weight]| sum / weight.max(1e-6));
        before + after - 2.0 * across
    };
    let mut news: Vec<f32> = (0..count)
        .map(|at| {
            if at == 0 {
                0.0
            } else {
                0.5 * around(at, 4) + 0.5 * around(at, 8)
            }
        })
        .collect();
    let mut sorted = news.clone();
    sorted.sort_by(f32::total_cmp);
    let top = sorted[(count - 1) * 95 / 100].max(0.3);
    for (at, value) in news.iter_mut().enumerate() {
        *value /= top;
        if at >= 2 && at + 2 <= count {
            // The bass or the drums come in or go away.
            let mean = |value: fn(&Bar) -> f32, from: usize| {
                (value(&bars[from]) + value(&bars[from + 1])) / 2.0
            };
            let bass = mean(|bar| bar.low, at) - mean(|bar| bar.low, at - 2);
            let drums = (mean(|bar| bar.busy, at) + 1e-3) / (mean(|bar| bar.busy, at - 2) + 1e-3);
            if bass.abs() > 1.0 || !(0.5..2.0).contains(&drums) {
                *value += 0.4;
            }
        }
    }
    news
}

/// Whether two parts are the same music: the best fit along whole bars, four at a time.
fn likeness(bars: &[Bar], a: &Part, b: &Part) -> f32 {
    let (a, b) = if a.to - a.from <= b.to - b.from {
        (a, b)
    } else {
        (b, a)
    };
    let length = a.to - a.from;
    let shifts = (0..=(b.to - b.from - length)).step_by(4);
    let fit = |shift: usize| {
        let pairs = (0..length).map(|n| {
            let (a, b) = (
                &bars[a.from + n].features,
                &bars[b.from + shift + n].features,
            );
            cosine(&a[..ALIKE], &b[..ALIKE])
        });
        pairs.sum::<f32>() / length as f32
    };
    shifts.map(fit).fold(-1.0, f32::max)
}

fn name(parts: &mut [Part], bars: &[Bar]) {
    let count = parts.len();
    let share = |part: &Part| (part.to - part.from) as f32 / bars.len() as f32;
    // How much of the song sounds like this part. A chorus comes back.
    let returns: Vec<f32> = (0..count)
        .map(|a| {
            // Only near ones in a mix of hours.
            let near = a.saturating_sub(40)..(a + 40).min(count);
            let others = near.filter(|b| *b != a && likeness(bars, &parts[a], &parts[*b]) > 0.6);
            others.map(|b| share(&parts[b])).sum::<f32>()
        })
        .collect();
    let most = returns.iter().copied().fold(1e-6, f32::max);
    let score = |n: usize| {
        let part = &parts[n];
        let lift = if n > 0 {
            (part.energy - parts[n - 1].energy).clamp(0.0, 0.4)
        } else {
            0.0
        };
        let is_short = part.to - part.from < 4;
        part.energy + 0.15 * returns[n] / most + 0.1 * part.voice + 0.4 * lift
            - if is_short { 0.5 } else { 0.0 }
    };
    let scores: Vec<f32> = (0..count).map(score).collect();
    let top = scores.iter().copied().fold(f32::MIN, f32::max);
    let energies: Vec<f32> = parts.iter().map(|part| part.energy).collect();
    for (n, part) in parts.iter_mut().enumerate() {
        // What leads to something clearly stronger is not it yet.
        let beside = [n.checked_sub(1), Some(n + 1)].into_iter().flatten();
        let is_outdone = beside
            .filter_map(|n| energies.get(n))
            .any(|energy| *energy > 1.15 * part.energy);
        if part.energy >= 0.8 && scores[n] >= top - 0.17 && !is_outdone {
            part.label = Label::Peak;
        }
    }
    // A chorus of two parts is one all the way.
    for n in 0..count {
        let beside = [n.checked_sub(1), Some(n + 1)].into_iter().flatten();
        let goes_on = beside
            .filter_map(|n| parts.get(n))
            .any(|other| other.label == Label::Peak && energies[n] > 0.92 * other.energy);
        let is_outdone = energies
            .get(n + 1)
            .is_some_and(|next| *next > 1.15 * energies[n]);
        if goes_on && !is_outdone {
            parts[n].label = Label::Peak;
        }
    }
    let is_open = |part: &Part| part.label != Label::Peak && part.energy < 0.62;
    // The way in and the way out, never most of the song.
    let quarter = (bars.len() / 4).clamp(4, 32);
    for part in parts.iter_mut() {
        if !is_open(part) || part.to > quarter {
            break;
        }
        part.label = Label::Intro;
    }
    for part in parts.iter_mut().rev() {
        if !is_open(part) || part.label == Label::Intro || bars.len() - part.from > quarter {
            break;
        }
        part.label = Label::Outro;
    }
    for n in 0..count {
        if parts[n].label != Label::Verse {
            continue;
        }
        let mine = &bars[parts[n].from..parts[n].to];
        let half = mine.len() / 2;
        let mean = |bars: &[Bar], value: fn(&Bar) -> f32| {
            bars.iter().map(value).sum::<f32>() / bars.len().max(1) as f32
        };
        let grows = half > 0
            && (mean(&mine[half..], |bar| bar.busy) > 1.15 * mean(&mine[..half], |bar| bar.busy)
                || mean(&mine[half..], |bar| bar.loud) > mean(&mine[..half], |bar| bar.loud) + 1.0);
        let lost_bass = n > 0
            && mean(mine, |bar| bar.low) + 0.5 < {
                let before = &bars[parts[n - 1].from..parts[n - 1].to];
                mean(before, |bar| bar.low)
            };
        let leads = parts
            .get(n + 1)
            .is_some_and(|next| next.label == Label::Peak && next.energy > parts[n].energy * 1.1);
        if leads && mine.len() <= 8 && (grows || lost_bass) {
            parts[n].label = Label::Build;
        } else if parts[n].energy < 0.5 {
            parts[n].label = Label::Break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(kind: f32, energy: f32) -> Bar {
        let mut features = [0.0; FEATURES];
        features[0] = kind;
        features[1] = 1.0 - kind;
        features[ALIKE] = energy;
        Bar {
            from: 0.0,
            to: 0.0,
            features,
            loud: energy * 10.0,
            low: energy,
            busy: energy,
            sung: 0.0,
            energy,
        }
    }

    #[test]
    fn cuts_where_the_music_changes() {
        let mut bars = Vec::new();
        for (length, kind, energy) in [
            (8, 0.0, 0.2),
            (16, 0.3, 0.6),
            (8, 1.0, 1.0),
            (16, 0.3, 0.6),
            (8, 1.0, 1.0),
        ] {
            bars.extend((0..length).map(|_| bar(kind, energy)));
        }
        weigh(&mut bars);
        assert_eq!(cut(&bars), [0, 8, 24, 32, 48, 56]);
    }

    #[test]
    fn bars_begin_on_downbeats_and_only_where_there_is_sound() {
        let times: Vec<f64> = (0..41).map(|n| f64::from(n) * 0.5).collect();
        let edges = edges(&times, 1, 4.6, 17.0);
        assert_eq!(edges, [4.5, 6.5, 8.5, 10.5, 12.5, 14.5, 17.0]);
        assert_eq!(super::edges(&[], 0, 0.0, 1.0), [0.0, 1.0]);
    }
}
