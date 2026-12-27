//! Sounds that no song brings along: what rises before a drop, what hits on it, and echoes.

use crate::{
    plan::{Effect, Plan},
    study::read,
    Frame, Source, RATE,
};
use std::{collections::HashMap, f32::consts::TAU, sync::Arc};
use yapdeck_dsp::{Filter, Shape};
use yapdeck_studio::Pcm;

struct White(u32);

impl White {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// All effects of a mashup, each with the frame it begins at. `voices` are the finished lanes of
/// the singers, by their song.
pub fn make(
    plan: &Plan,
    sources: [&Source; 2],
    voices: &HashMap<usize, Arc<Pcm>>,
) -> Vec<(i64, Vec<Frame>)> {
    let beat = plan.beat() * f64::from(RATE);
    let mut made: Vec<(i64, Vec<Frame>)> = plan
        .effects
        .iter()
        .enumerate()
        .filter_map(|(n, effect)| {
            let mut white = White(0x9e37_79b9 ^ (n as u32 * 7919 + 1));
            match *effect {
                Effect::Riser { at, beats } => {
                    let sound = noise(&mut white, (beats * beat) as usize, true);
                    Some((((at - beats) * beat) as i64, sound))
                }
                Effect::Fall { at, beats } => Some((
                    (at * beat) as i64,
                    noise(&mut white, (beats * beat) as usize, false),
                )),
                Effect::Impact { at, deep } => Some(((at * beat) as i64, impact(&mut white, deep))),
                Effect::Echo {
                    song,
                    at,
                    beats,
                    level,
                } => {
                    let from = (at * beat) as i64;
                    let word = read(voices.get(&song)?, from, (beats * beat) as usize);
                    Some((from, echo(word, beat * 0.75, level)))
                }
                Effect::Roll {
                    song,
                    from,
                    at,
                    beats,
                } => {
                    let stems = sources[song].stems.as_ref()?;
                    let hit = read(&stems[1], (from * f64::from(RATE)) as i64 - 48, 7200);
                    Some((((at - beats) * beat) as i64, roll(&hit, beats, beat)))
                }
            }
        })
        .collect();
    made.sort_by_key(|sound| sound.0);
    made
}

/// Noise that opens up towards its end, or the other way round.
fn noise(white: &mut White, frames: usize, up: bool) -> Vec<Frame> {
    let mut low = [Filter::new(Shape::LowPass, RATE, 1000.0, 1.1, 0.0); 2];
    let mut high = [Filter::new(Shape::HighPass, RATE, 300.0, 0.8, 0.0); 2];
    let mut sound = vec![[0.0; 2]; frames];
    let pieces = frames.div_ceil(64) as f32;
    for (n, piece) in sound.chunks_mut(64).enumerate() {
        let t = n as f32 / pieces;
        let way = if up { t } else { 1.0 - t };
        for side in 0..2 {
            low[side].set(Shape::LowPass, RATE, 900.0 * 11f32.powf(way), 1.1, 0.0);
            high[side].set(Shape::HighPass, RATE, 300.0 * 9f32.powf(way), 0.8, 0.0);
        }
        // What falls begins at once, and what rises ends at once.
        let level = way * way * if up { 0.16 } else { 0.07 };
        for frame in piece {
            for (side, x) in frame.iter_mut().enumerate() {
                *x = high[side].next(low[side].next(white.next())) * level;
            }
        }
    }
    edges(&mut sound, 48, 480);
    sound
}

/// A splash, and below it a tone that drops if there is room for it.
fn impact(white: &mut White, deep: bool) -> Vec<Frame> {
    let mut high = [Filter::new(Shape::HighPass, RATE, 3500.0, 0.707, 0.0); 2];
    let frames = (RATE * 2.2) as usize;
    let mut turn = 0.0f32;
    let mut sound: Vec<Frame> = (0..frames)
        .map(|n| {
            let t = n as f32 / RATE;
            let splash = 0.09 * (-t / 0.5).exp();
            turn += (36.0 + 34.0 * (-t / 0.09).exp()) / RATE;
            let tone = if deep {
                (turn * TAU).sin() * 0.2 * (-t / 0.35).exp()
            } else {
                0.0
            };
            [0, 1].map(|side: usize| high[side].next(white.next()) * splash + tone)
        })
        .collect();
    edges(&mut sound, 24, 4800);
    sound
}

fn echo(mut word: Vec<Frame>, delay: f64, level: f32) -> Vec<Frame> {
    const REPEATS: usize = 5;
    let delay = delay as usize;
    edges(&mut word, 960, 1440);
    let mut sound = vec![[0.0; 2]; word.len() + delay * REPEATS];
    let mut gain = 10f32.powf(level / 20.0);
    for repeat in 1..=REPEATS {
        // Every repeat is thinner than the one before, and changes sides.
        for side in 0..2 {
            let mut high = Filter::new(Shape::HighPass, RATE, 350.0, 0.707, 0.0);
            let mut low = Filter::new(Shape::LowPass, RATE, 4500.0, 0.707, 0.0);
            for frame in &mut word {
                frame[side] = low.next(high.next(frame[side]));
            }
        }
        let lean = if repeat % 2 == 0 {
            [1.0, 0.45]
        } else {
            [0.45, 1.0]
        };
        for (sum, frame) in sound[delay * repeat..].iter_mut().zip(&word) {
            sum[0] += frame[0] * gain * lean[0];
            sum[1] += frame[1] * gain * lean[1];
        }
        gain *= 0.58;
    }
    sound
}

/// Quarters, then eighths, then sixteenths, always louder.
fn roll(hit: &[Frame], beats: f64, beat: f64) -> Vec<Frame> {
    let mut hit = hit.to_vec();
    edges(&mut hit, 24, 3600);
    let peak = hit
        .iter()
        .flatten()
        .fold(1e-4f32, |peak, x| peak.max(x.abs()));
    let mut sound = vec![[0.0; 2]; (beats * beat) as usize + hit.len()];
    let mut at = 0.0;
    while at < beats - 0.01 {
        let left = beats - at;
        let way = (at / beats) as f32;
        let level = 0.09 * 10f32.powf(way * 9.0 / 20.0) / peak;
        for (sum, frame) in sound[(at * beat) as usize..].iter_mut().zip(&hit) {
            sum[0] += frame[0] * level;
            sum[1] += frame[1] * level;
        }
        at += match left {
            left if left > 4.01 => 1.0,
            left if left > 2.01 => 0.5,
            _ => 0.25,
        };
    }
    sound
}

fn edges(sound: &mut [Frame], rise: usize, fall: usize) {
    let count = sound.len();
    for (n, frame) in sound.iter_mut().enumerate() {
        let gain = (n as f32 / rise as f32)
            .min((count - 1 - n) as f32 / fall as f32)
            .min(1.0);
        *frame = frame.map(|x| x * gain);
    }
}
