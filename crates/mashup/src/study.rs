//! What has to be known about a song and its parts before anything can be planned. It is worked out
//! once, and is small enough to be kept.

use crate::{Frame, Source, RATE};
use realfft::RealFftPlanner;
use serde::{Deserialize, Serialize};
use std::{
    f32::consts::PI,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    thread,
};
use yapdeck_dsp::{Filter, Shape};
use yapdeck_studio::Pcm;

/// Frames that a level is measured over, and how many of those make a second.
const STEP: usize = 480;
const STEPS: f64 = 100.0;
/// Features are kept for every half beat, so that they serve at half and at double tempo too.
pub const TICKS: usize = 2;

pub const VOICE: usize = 0;
pub const DRUMS: usize = 1;
pub const BASS: usize = 2;
pub const REST: usize = 3;

/// Edges of the bands that levels are measured in: bass, body, presence, air.
const EDGES: [f32; 3] = [200.0, 1000.0, 4000.0];

pub type Notes = [f32; 12];

/// Half a beat of a song.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tick {
    /// Mean power of each part as the ear hears it.
    pub loud: [f32; 4],
    /// Mean power of each part in each band.
    pub band: [[f32; 4]; 4],
    /// How much each note sounds, in the voice, the bass and the rest.
    pub notes: [Notes; 3],
    /// Hits of kick, snare and hat, on the tick and half way to the next.
    pub hits: [[f32; 2]; 3],
}

/// Something that is sung in one breath.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// Seconds.
    pub from: f64,
    pub to: f64,
    /// LUFS
    pub loud: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    /// Exactly where every beat is struck, in seconds.
    pub beats: Vec<f64>,
    pub ticks: Vec<Tick>,
    pub lines: Vec<Line>,
    /// Whether somebody sings enough to carry a mashup.
    pub sings: bool,
    /// Level that the voice reaches when it is loud, as mean power.
    pub voice_top: f32,
    /// Loudness of drums, bass and rest together, in LUFS.
    pub music: f32,
    /// A clean hit of the snare, in seconds.
    pub snare: Option<f64>,
    /// How far the beats are from a steady pulse, in milliseconds.
    pub sway: f32,
    /// Without its parts, a song is all in [`REST`].
    pub split: bool,
}

pub fn db(power: f32) -> f32 {
    10.0 * power.max(1e-10).log10()
}

/// LUFS of a mean power behind the ear's filter, both sides added.
pub fn lufs(power: f32) -> f32 {
    db(power) - 0.691
}

/// Level curves of one part.
#[derive(Default)]
struct Curves {
    loud: Vec<f32>,
    band: Vec<[f32; 4]>,
    notes: Vec<Notes>,
    /// Power of the kick's and the snare's band in every thousandth of a second.
    fine: Vec<[f32; 2]>,
}

/// Every how many seconds there is a row of notes.
const NOTES_STEP: f64 = 1024.0 * 4.0 / 48_000.0;

fn ear() -> [Filter; 2] {
    [
        Filter::new(
            Shape::HighShelf,
            RATE,
            1500.0,
            std::f32::consts::FRAC_1_SQRT_2,
            4.0,
        ),
        Filter::new(Shape::HighPass, RATE, 38.0, 0.5, 0.0),
    ]
}

/// Notes of a part, from its sound at a quarter of the rate.
struct Tuner {
    fft: std::sync::Arc<dyn realfft::RealToComplex<f32>>,
    window: Vec<f32>,
    /// Bin, note and weight.
    bins: Vec<(usize, usize, f32)>,
}

impl Tuner {
    const SIZE: usize = 8192;

    fn new(cents: f32, low: f32, high: f32) -> Self {
        let bins = (1..Self::SIZE / 2)
            .filter_map(|bin| {
                let hertz = bin as f32 * RATE / 4.0 / Self::SIZE as f32;
                if !(low..high).contains(&hertz) {
                    return None;
                }
                let place = 69.0 + 12.0 * (hertz / 440.0).log2() - cents / 100.0;
                let off = place - place.round();
                let weight = (1.0 - 2.0 * off.abs()).max(0.0) * (PI * off).cos().powi(2);
                // Octaves count alike, although the higher ones have more bins.
                let weight = weight / hertz.sqrt();
                Some((bin, place.round() as usize % 12, weight))
            })
            .filter(|bin| bin.2 > 0.0)
            .collect();
        Self {
            fft: RealFftPlanner::new().plan_fft_forward(Self::SIZE),
            window: (0..Self::SIZE)
                .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / Self::SIZE as f32).cos())
                .collect(),
            bins,
        }
    }

    fn listen(&self, sound: &[f32]) -> Vec<Notes> {
        let mut input = self.fft.make_input_vec();
        let mut output = self.fft.make_output_vec();
        (0..sound.len().div_ceil(1024))
            .map(|row| {
                let from = (row * 1024) as isize - Self::SIZE as isize / 2;
                for (n, x) in input.iter_mut().enumerate() {
                    let at = usize::try_from(from + n as isize).ok();
                    *x = at.and_then(|at| sound.get(at)).unwrap_or(&0.0) * self.window[n];
                }
                let mut notes = [0.0; 12];
                if self.fft.process(&mut input, &mut output).is_ok() {
                    for (bin, note, weight) in &self.bins {
                        notes[*note] += output[*bin].norm() * weight;
                    }
                }
                notes
            })
            .collect()
    }
}

/// Makes a quarter of the rate, with what does not fit there taken out first.
struct Quarter {
    filters: [Filter; 4],
    count: usize,
}

impl Quarter {
    fn new() -> Self {
        let [a, b] = Filter::BUTTERWORTH_4;
        let filter = |q| Filter::new(Shape::LowPass, RATE, 3500.0, q, 0.0);
        Self {
            filters: [filter(a), filter(b), filter(a), filter(b)],
            count: 0,
        }
    }

    fn push(&mut self, x: f32, out: &mut Vec<f32>) {
        let y = self.filters.iter_mut().fold(x, |x, filter| filter.next(x));
        if self.count % 4 == 0 {
            out.push(y);
        }
        self.count += 1;
    }
}

/// Nothing if `go_on`, which gets the frames that were heard since it was last asked, says no.
fn listen(
    pcm: &Pcm,
    part: usize,
    cents: f32,
    go_on: &(dyn Fn(usize) -> bool + Sync),
) -> Option<Curves> {
    let mut curves = Curves::default();
    let mut ears = [ear(), ear()];
    let split = |shape, at: usize| Filter::new(shape, RATE, EDGES[at], 0.707, 0.0);
    let mut lows: [Filter; 3] = [0, 1, 2].map(|at| split(Shape::LowPass, at));
    let mut highs: [Filter; 3] = [0, 1, 2].map(|at| split(Shape::HighPass, at));
    let mut kick = [
        Filter::new(Shape::HighPass, RATE, 40.0, 0.707, 0.0),
        Filter::new(Shape::LowPass, RATE, 180.0, 0.707, 0.0),
    ];
    let mut snare = [
        Filter::new(Shape::HighPass, RATE, 300.0, 0.707, 0.0),
        Filter::new(Shape::LowPass, RATE, 5000.0, 0.707, 0.0),
    ];
    let mut quarter = Quarter::new();
    let mut slow = Vec::new();

    let mut block = vec![[0.0; 2]; STEP * 100];
    let mut at = 0;
    while at < pcm.frames() {
        if !go_on(block.len()) {
            return None;
        }
        pcm.read(at, &mut block);
        at += block.len() as i64;
        for step in block.chunks(STEP) {
            let mut loud = 0.0;
            let mut band = [0.0; 4];
            for part_of in step.chunks(STEP / 10) {
                let mut fine = [0.0; 2];
                for frame in part_of {
                    for (side, ear) in ears.iter_mut().enumerate() {
                        let once = ear[0].next(frame[side]);
                        let heard = ear[1].next(once);
                        loud += heard * heard;
                    }
                    let mono = (frame[0] + frame[1]) * 0.5;
                    let bass = lows[0].next(mono);
                    let above = highs[0].next(mono);
                    let body = lows[1].next(above);
                    let above = highs[1].next(above);
                    let presence = lows[2].next(above);
                    let air = highs[2].next(above);
                    for (sum, x) in band.iter_mut().zip([bass, body, presence, air]) {
                        *sum += x * x;
                    }
                    if part == DRUMS {
                        let low = kick.iter_mut().fold(mono, |x, filter| filter.next(x));
                        let mid = snare.iter_mut().fold(mono, |x, filter| filter.next(x));
                        fine[0] += low * low;
                        fine[1] += mid * mid;
                    } else {
                        quarter.push(mono, &mut slow);
                    }
                }
                if part == DRUMS {
                    curves.fine.push(fine.map(|x| x / (STEP / 10) as f32));
                }
            }
            curves.loud.push(loud / STEP as f32);
            curves.band.push(band.map(|x| x / STEP as f32));
        }
    }
    if part != DRUMS {
        let (low, high) = if part == BASS {
            (45.0, 500.0)
        } else {
            (110.0, 2000.0)
        };
        curves.notes = Tuner::new(cents, low, high).listen(&slow);
    }
    Some(curves)
}

/// Where the beats are struck: moves each one to the attack that belongs to it, and lets its
/// neighbours have a say, so that the pulse stays even. Also says how far they are from even.
fn strike(beats: &[f64], fine: &[[f32; 2]]) -> (Vec<f64>, f32) {
    const REACH: isize = 28;
    let rises = |band: usize| -> Vec<f32> {
        let mut levels: Vec<f32> = fine.iter().map(|x| x[band]).collect();
        let place = (levels.len() * 99 / 100).min(levels.len().saturating_sub(1));
        let top = *levels.select_nth_unstable_by(place, f32::total_cmp).1;
        let level = |at: usize| {
            let from = at.saturating_sub(2);
            let mean = fine[from..=at].iter().map(|x| x[band]).sum::<f32>() / 3.0;
            (mean + 1e-3 * top + 1e-12).ln()
        };
        (0..fine.len())
            .map(|at| (level(at) - level(at.saturating_sub(3))).max(0.0))
            .collect()
    };
    if fine.len() < 1000 || beats.len() < 16 {
        return (beats.to_vec(), 0.0);
    }
    let (kick, snare) = (rises(0), rises(1));
    let rise = |at: isize| {
        let at = at.clamp(0, fine.len() as isize - 1) as usize;
        kick[at] + snare[at]
    };
    // How far each attack is from its beat, in milliseconds, and how clear it is.
    let found: Vec<(f64, f64)> = beats
        .iter()
        .map(|beat| {
            let beat = beat * 1000.0;
            let centre = beat.round() as isize;
            let (top, best) = (-REACH..=REACH)
                .map(|off| (centre + off, rise(centre + off)))
                .fold((centre, 0.0), |best, x| if x.1 > best.1 { x } else { best });
            let mut at = top;
            while at > top - 12 && rise(at - 1) > best * 0.35 {
                at -= 1;
            }
            (at as f64 - beat, f64::from(best))
        })
        .collect();
    let mut sizes: Vec<f64> = found.iter().map(|x| x.1).collect();
    sizes.sort_by(f64::total_cmp);
    let clear = sizes[sizes.len() * 9 / 10] * 0.3;
    if clear < 0.2 {
        return (beats.to_vec(), 0.0);
    }

    // Most hits are close together. Ghost notes and early cymbals are not.
    let crowd = |at: f64| -> f64 {
        let near = found
            .iter()
            .filter(|x| x.1 >= clear && (x.0 - at).abs() < 5.0);
        near.map(|x| x.1.min(clear * 2.0)).sum()
    };
    let usual = (-REACH..=REACH)
        .map(|at| at as f64)
        .max_by(|a, b| crowd(*a).total_cmp(&crowd(*b)))
        .unwrap_or(0.0);

    // A line through the neighbourhood of each beat, which those far from it hardly pull.
    let smooth = |width: f64| -> Vec<f64> {
        let mut path = vec![usual; beats.len()];
        for spread in [8.0, 6.0, 4.0, 4.0] {
            let last = path.clone();
            for (k, value) in path.iter_mut().enumerate() {
                let near = (width * 2.5) as usize;
                let (mut n, mut x, mut y, mut xx, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
                for i in k.saturating_sub(near)..(k + near + 1).min(beats.len()) {
                    let (off, size) = found[i];
                    if size < clear {
                        continue;
                    }
                    let away = i as f64 - k as f64;
                    let wrong = (off - last[i]) / spread;
                    let weight = size.min(clear * 2.0) * (-0.5 * (away / width).powi(2)).exp()
                        / (1.0 + wrong * wrong);
                    n += weight;
                    x += weight * away;
                    y += weight * off;
                    xx += weight * away * away;
                    xy += weight * away * off;
                }
                let spread = n * xx - x * x;
                if n > 1e-6 && spread > 1e-6 {
                    *value = (y * xx - x * xy) / spread;
                } else if n > 1e-6 {
                    *value = y / n;
                }
            }
        }
        path
    };
    let near = smooth(7.0);
    let wide = smooth(beats.len() as f64);
    let mut apart: Vec<f64> = near.iter().zip(&wide).map(|(a, b)| (a - b).abs()).collect();
    apart.sort_by(f64::total_cmp);
    let sway = apart[apart.len() * 9 / 10];
    // Machines keep time better than any measurement.
    let path = if sway < 5.0 { wide } else { near };
    let mut struck: Vec<f64> = beats
        .iter()
        .zip(path)
        .map(|(beat, off)| beat + off / 1000.0)
        .collect();
    for k in 1..struck.len() {
        struck[k] = struck[k].max(struck[k - 1] + 0.1);
    }
    (struck, sway as f32)
}

fn place(sorted: &mut [f32], share: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let at = ((sorted.len() - 1) as f32 * share) as usize;
    *sorted.select_nth_unstable_by(at, f32::total_cmp).1
}

/// Finds what is sung in one breath, from the level in every step.
fn lines(loud: &[f32], beat: f64) -> (Vec<Line>, f32) {
    // A window of 50 ms.
    let level: Vec<f32> = (0..loud.len())
        .map(|at| {
            let part = &loud[at.saturating_sub(2)..(at + 3).min(loud.len())];
            db(part.iter().sum::<f32>() / part.len() as f32)
        })
        .collect();
    let mut heard: Vec<f32> = level.iter().copied().filter(|x| *x > -55.0).collect();
    if heard.len() < 100 {
        return (Vec::new(), 1e-10);
    }
    let top = place(&mut heard, 0.95);
    let floor = (top - 17.0).max(-50.0);

    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (at, level) in level.iter().enumerate() {
        if *level <= floor {
            continue;
        }
        match runs.last_mut() {
            Some(run) if at - run.1 <= 22 => run.1 = at + 1,
            _ => runs.push((at, at + 1)),
        }
    }
    // Rap hardly stops, but it does breathe: long runs are cut where the voice dips.
    let longest = (beat * 7.0 * STEPS) as usize;
    let mut cut: Vec<(usize, usize)> = Vec::new();
    let mut open = runs;
    open.reverse();
    while let Some((from, to)) = open.pop() {
        if to - from > longest {
            let inside = from + 60..to - 60;
            let dip = |at: usize| level[at - 3..at + 4].iter().sum::<f32>() / 7.0;
            let best = inside.min_by(|a, b| dip(*a).total_cmp(&dip(*b)));
            if let Some(at) = best.filter(|at| dip(*at) < top - 11.0) {
                open.push((at + 1, to));
                open.push((from, at - 1));
                continue;
            }
        }
        cut.push((from, to));
    }
    let lines = cut
        .into_iter()
        .filter(|(from, to)| to - from >= 14)
        .map(|(from, to)| {
            let power = loud[from..to].iter().sum::<f32>() / (to - from) as f32;
            Line {
                from: from as f64 / STEPS,
                to: to as f64 / STEPS,
                loud: lufs(power),
            }
        })
        .collect();
    (lines, 10f32.powf(top / 10.0))
}

/// The snare that is loudest compared to the kick that sounds with it.
fn snare(beats: &[f64], fine: &[[f32; 2]]) -> Option<f64> {
    let mut best = (0.0, None);
    for beat in beats {
        let at = (beat * 1000.0) as usize;
        let Some(hit) = fine.get(at..at + 90) else {
            break;
        };
        let before = fine.get(at.saturating_sub(30)..at.saturating_sub(5))?;
        let sum = |part: &[[f32; 2]], band: usize| {
            part.iter().map(|x| x[band]).sum::<f32>() / part.len().max(1) as f32
        };
        let score = sum(hit, 1).sqrt() * sum(hit, 1)
            / (sum(hit, 1) + 2.0 * sum(hit, 0) + 6.0 * sum(before, 1) + 1e-6);
        if score > best.0 {
            best = (score, Some(*beat));
        }
    }
    best.1.filter(|_| best.0 > 0.01)
}

pub fn study(source: &Source, keep_on: &(dyn Fn(f32) -> bool + Sync)) -> Option<Details> {
    let song = &source.song;
    let split = source.stems.is_some();
    let parts: Vec<(usize, &Pcm)> = match &source.stems {
        Some(stems) => stems
            .iter()
            .enumerate()
            .map(|(part, pcm)| (part, &**pcm))
            .collect(),
        // Its drums are heard best in the whole song.
        None => vec![(DRUMS, &source.pcm), (REST, &source.pcm)],
    };
    let mut curves: [Curves; 4] = Default::default();
    let all = parts.len() as f32 * source.pcm.frames().max(1) as f32;
    let heard = AtomicUsize::new(0);
    let go_on = |frames: usize| {
        let heard = heard.fetch_add(frames, Relaxed) as f32;
        keep_on(0.95 * (heard / all).min(1.0))
    };
    for pair in parts.chunks(2) {
        let heard: Option<Vec<(usize, Curves)>> = thread::scope(|scope| {
            let threads: Vec<_> = pair
                .iter()
                .map(|(part, pcm)| {
                    let go_on = &go_on;
                    scope.spawn(move || {
                        yapdeck_dsp::flush_denormals();
                        Some((*part, listen(pcm, *part, song.tuning, go_on)?))
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|thread| thread.join().ok()?)
                .collect()
        });
        for (part, heard) in heard? {
            curves[part] = heard;
        }
    }

    // Without drums, the beat is in whatever is plucked and struck.
    let level = |part: usize| curves[part].loud.iter().sum::<f32>();
    if split && level(DRUMS) < 0.01 * (level(BASS) + level(REST)) {
        let all = listen(&source.pcm, DRUMS, song.tuning, &|_| keep_on(0.95))?;
        curves[DRUMS].fine = all.fine;
    }

    let given: Vec<f64> = song.beats.iter().map(|beat| f64::from(*beat)).collect();
    let (beats, sway) = strike(&given, &curves[DRUMS].fine);
    let snare = snare(&beats, &curves[DRUMS].fine);
    if !split {
        curves[DRUMS].loud.clear();
    }

    let beat = 60.0 / f64::from(song.bpm.max(1.0));
    let (lines, voice_top) = lines(&curves[VOICE].loud, beat);
    let sung: f64 = lines.iter().map(|line| line.to - line.from).sum();
    // Quiet stretches do not count, as when loudness is measured.
    let mut music: Vec<f32> = (0..curves[REST].loud.len())
        .map(|at| {
            [DRUMS, BASS, REST]
                .iter()
                .map(|p| curves[*p].loud.get(at).unwrap_or(&0.0))
                .sum()
        })
        .collect();
    let gate = place(&mut music, 0.9) * 0.05;
    // Some singers stand far behind their music, but what leaks into their part when nobody sings is
    // much quieter still.
    const QUIET: f32 = 11.0;
    let loudest = place(&mut music, 0.95);
    let sings = sung > 0.12 * song.duration && db(voice_top) > db(loudest) - QUIET;
    let loud: Vec<f32> = music.into_iter().filter(|x| *x > gate).collect();
    let music = lufs(loud.iter().sum::<f32>() / loud.len().max(1) as f32);

    let ticks = ticks(&beats, &curves);
    Some(Details {
        beats,
        ticks,
        lines,
        sings,
        voice_top,
        music,
        snare,
        sway,
        split,
    })
}

fn ticks(beats: &[f64], curves: &[Curves; 4]) -> Vec<Tick> {
    let moments: Vec<f64> = beats
        .windows(2)
        .flat_map(|pair| {
            (0..TICKS).map(|n| pair[0] + (pair[1] - pair[0]) * n as f64 / TICKS as f64)
        })
        .chain(beats.last().copied())
        .collect();
    let mean = |values: &[f32], from: f64, to: f64| {
        let from = ((from * STEPS).round().max(0.0) as usize).min(values.len());
        let to = ((to * STEPS).round() as usize).clamp(from, values.len());
        values[from..to].iter().sum::<f32>() / (to - from).max(1) as f32
    };
    let empty = Curves::default();
    moments
        .windows(2)
        .map(|pair| {
            let (from, to) = (pair[0], pair[1]);
            let mut tick = Tick::default();
            for (part, curves) in curves.iter().enumerate() {
                tick.loud[part] = mean(&curves.loud, from, to);
                let steps = (from * STEPS).max(0.0) as usize..(to * STEPS).max(0.0) as usize;
                if let Some(band) = curves.band.get(steps.clone()).filter(|x| !x.is_empty()) {
                    for row in band {
                        for (sum, x) in tick.band[part].iter_mut().zip(row) {
                            *sum += x / band.len() as f32;
                        }
                    }
                }
            }
            for (at, part) in [VOICE, BASS, REST].into_iter().enumerate() {
                let curves = curves.get(part).unwrap_or(&empty);
                let rows = (from / NOTES_STEP).max(0.0) as usize..(to / NOTES_STEP).ceil() as usize;
                for row in rows.filter_map(|row| curves.notes.get(row)) {
                    tick.notes[at]
                        .iter_mut()
                        .zip(row)
                        .for_each(|(sum, x)| *sum += x);
                }
            }
            let level = |from: f64, to: f64, band: usize| {
                let from = (from * STEPS).round().max(0.0) as usize;
                let to = (to * STEPS).round().max(0.0) as usize;
                let rows = curves[DRUMS].band.get(from..to).unwrap_or(&[]);
                rows.iter().map(|row| row[band].sqrt()).sum::<f32>() / rows.len().max(1) as f32
            };
            for (hits, band) in tick.hits.iter_mut().zip([0, 2, 3]) {
                for (half, hit) in hits.iter_mut().enumerate() {
                    let at = from + (to - from) * half as f64 / 2.0;
                    let before = level(at - 0.05, at - 0.01, band);
                    *hit = (level(at - 0.01, at + 0.05, band) - before).max(0.0);
                }
            }
            tick
        })
        .collect()
}

/// Reads a stretch of a recording that may begin before it does.
pub fn read(pcm: &Pcm, from: i64, frames: usize) -> Vec<Frame> {
    let mut audio = vec![[0.0; 2]; frames];
    pcm.read(from, &mut audio);
    audio
}
