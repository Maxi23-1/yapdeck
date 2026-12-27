//! How loud each part of a song is at every moment, so that whoever mixes knows where somebody
//! sings and where the drums are missing. Also takes a snare out of the song.

use crate::{tape::PARTS, Frame, Track, RATE};
use std::{array::from_fn, sync::Arc};

/// Frames behind each number.
const STEP: usize = 2048;
/// Voice, drums, bass, the rest, and all of it.
const LANES: usize = PARTS + 1;
/// Not a part, but all of them.
pub const WHOLE: usize = PARTS;

/// Share of the way that a filter at 170 Hz goes in a frame.
const DEEP: f32 = 0.022;

pub const VOICE: usize = 0;
pub const DRUMS: usize = 1;
pub const BASS: usize = 2;
pub const REST: usize = 3;

pub struct Study {
    /// Everything up to each step added up, so that any stretch can be looked up at once.
    sums: Vec<[f32; LANES]>,
    /// How loud each is where it is clearly there.
    tops: [f32; LANES],
    /// One of the song's own, at half of full scale.
    pub snare: Option<Arc<[Frame]>>,
}

impl Study {
    /// Reads the whole song once.
    pub fn of(track: &Track) -> Self {
        let levels = match track.stems.get() {
            Some(_) => of_parts(track),
            None => of_bands(track),
        };
        let tops = from_fn(|lane| {
            let mut sorted: Vec<f32> = levels.iter().map(|step| step[lane]).collect();
            sorted.sort_unstable_by(f32::total_cmp);
            sorted.get(sorted.len() * 85 / 100).copied().unwrap_or(0.0)
        });
        let mut sum = [0.0; LANES];
        let mut sums = vec![sum];
        sums.extend(levels.iter().map(|step| {
            sum = from_fn(|lane| sum[lane] + step[lane]);
            sum
        }));
        Self {
            sums,
            tops,
            snare: snare(track),
        }
    }

    fn mean(&self, lane: usize, from: f64, to: f64) -> f32 {
        let last = self.sums.len() - 1;
        let step = |at: f64| (at * f64::from(RATE) / STEP as f64).round().max(0.0) as usize;
        let from = step(from).min(last);
        let to = step(to).clamp(from, last).max((from + 1).min(last));
        if to <= from {
            return 0.0;
        }
        (self.sums[to][lane] - self.sums[from][lane]) / (to - from) as f32
    }

    /// Average level of a part between two moments, in seconds.
    pub fn level(&self, part: usize, from: f64, to: f64) -> f32 {
        self.mean(part, from, to)
    }

    pub fn loudness(&self, from: f64, to: f64) -> f32 {
        self.mean(WHOLE, from, to)
    }

    /// How much of a part there is, against the moments in which it is clearly there. A part that
    /// the song does not have is never there.
    pub fn presence(&self, part: usize, from: f64, to: f64) -> f32 {
        // Traces of other instruments end up in the voice of a song in which nobody sings.
        let least = if part == VOICE { 0.12 } else { 0.06 };
        let top = self.tops[part];
        if top < self.tops[WHOLE] * least || top < 1e-3 {
            return 0.0;
        }
        (self.mean(part, from, to) / top).min(1.2)
    }
}

fn steps(track: &Track) -> impl Iterator<Item = i64> {
    (0..track.pcm.frames()).step_by(STEP)
}

fn level(power: f32, track: &Track) -> f32 {
    (power / (2 * STEP) as f32).sqrt() * track.gain
}

fn of_parts(track: &Track) -> Vec<[f32; LANES]> {
    let Some(stems) = track.stems.get() else {
        return Vec::new();
    };
    let mut rest = vec![[0.0; 2]; STEP];
    let mut part = vec![[0.0; 2]; STEP];
    let mut low = [[0.0f32; 2]; 2];
    let power = |audio: &[Frame]| audio.iter().flatten().map(|x| x * x).sum::<f32>();
    let step = |at| {
        track.pcm.read(at, &mut rest);
        let mut powers = [0.0; LANES];
        powers[WHOLE] = power(&rest);
        for (lane, stem) in stems.iter().enumerate().take(REST) {
            stem.read(at, &mut part);
            for (rest, part) in rest.iter_mut().zip(&part) {
                *rest = [rest[0] - part[0], rest[1] - part[1]];
            }
            if lane == BASS {
                // High notes of a synthesizer end up there too, but nobody dances to them.
                for (side, x) in part
                    .iter_mut()
                    .flat_map(|frame| frame.iter_mut().enumerate())
                {
                    low[0][side] += (*x - low[0][side]) * DEEP;
                    low[1][side] += (low[0][side] - low[1][side]) * DEEP;
                    *x = low[1][side];
                }
            }
            powers[lane] = power(&part);
        }
        powers[REST] = power(&rest);
        powers.map(|power| level(power, track))
    };
    steps(track).map(step).collect()
}

/// Without the parts, the bass is what is low, the drums are what is high, and somebody sings in
/// the middle if it sounded like that when the song was listened to.
fn of_bands(track: &Track) -> Vec<[f32; LANES]> {
    let mut audio = vec![[0.0; 2]; STEP];
    let (mut low, mut body) = (0.0, 0.0);
    let step = |at| {
        track.pcm.read(at, &mut audio);
        let mut powers = [0.0; LANES];
        for frame in &audio {
            let x = (frame[0] + frame[1]) / 2.0;
            low += (x - low) * 0.026;
            body += (x - body) * 0.28;
            let bands = [body - low, x - body, low, body - low, x];
            for (power, x) in powers.iter_mut().zip(bands) {
                *power += 2.0 * x * x;
            }
        }
        let mut levels = powers.map(|power| level(power, track));
        levels[VOICE] *= track.sung_at(at as f64 / f64::from(RATE));
        levels
    };
    steps(track).map(step).collect()
}

/// The brightest strong hit on a second or fourth beat, without the kick under it.
fn snare(track: &Track) -> Option<Arc<[Frame]>> {
    const LENGTH: usize = 9600;
    const EARLY: i64 = 480;
    let drums = &track.stems.get()?[DRUMS];
    let grid = track.grid();
    if grid.is_empty() {
        return None;
    }
    let mut heard = vec![[0.0; 2]; LENGTH];
    let read = |at: f64, heard: &mut [Frame]| {
        drums.read((at * f64::from(RATE)) as i64 - EARLY, heard);
        // Everything below a snare goes.
        let mut low = [[0.0f32; 2]; 2];
        for frame in heard {
            for (side, x) in frame.iter_mut().enumerate() {
                for stage in &mut low {
                    stage[side] += (*x - stage[side]) * 0.024;
                    *x -= stage[side];
                }
            }
        }
    };
    let strongest = track.sections.iter().map(|s| s.energy).fold(0.0, f32::max);
    let strong = track
        .sections
        .iter()
        .filter(|section| section.energy >= strongest * 0.8);
    let mut best = (0.0, None);
    for section in strong.take(4) {
        let from = grid.beat_at(section.from).round();
        for bar in 0..6 {
            for beat in [1.0, 3.0] {
                let at = grid.time_of(from + f64::from(bar) * 4.0 + beat);
                read(at, &mut heard);
                let (mut all, mut edges, mut last) = (0.0, 0.0, 0.0);
                for frame in &heard[..LENGTH / 2] {
                    let x = frame[0] + frame[1];
                    all += x * x;
                    edges += (x - last) * (x - last);
                    last = x;
                }
                let brightness = edges / (all + 1e-9);
                let score = all.sqrt() * brightness.min(0.5);
                if score > best.0 {
                    best = (score, Some(at));
                }
            }
        }
    }
    read(best.1?, &mut heard);
    let peak = heard.iter().flatten().fold(0.0f32, |a, x| a.max(x.abs()));
    if peak < 0.02 {
        return None;
    }
    let onset = heard
        .iter()
        .position(|frame| frame[0].abs().max(frame[1].abs()) > peak * 0.35)?;
    let hit = &heard[onset.saturating_sub(48)..];
    let hit = &hit[..hit.len().min(7680)];
    let count = hit.len() as f32;
    let shaped = hit.iter().enumerate().map(|(n, frame)| {
        let rise = (n as f32 / 32.0).min(1.0);
        let fall = ((count - n as f32) / 2400.0).min(1.0);
        frame.map(|x| x * rise * fall * 0.5 / peak)
    });
    Some(shaped.collect())
}
