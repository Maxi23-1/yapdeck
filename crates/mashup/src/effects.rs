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
/// the singers, by their song. `None` if `go_on`, which gets the share that is done, says no.
pub fn make(
    plan: &Plan,
    sources: &[Source],
    voices: &HashMap<usize, Vec<Arc<Pcm>>>,
    mut go_on: impl FnMut(f32) -> bool,
) -> Option<Vec<(i64, Vec<Frame>)>> {
    let pulse = plan.pulse();
    let frame = |beat: f64| (pulse.time(beat) * f64::from(RATE)) as i64;
    // A tone that belongs to the key, somewhere between 200 and 400 Hz.
    let tonic = plan.key.map_or(0.0, |key| f32::from(key.tonic) / 12.0);
    let hertz = 207.65 * 2f32.powf((tonic + 1.0 / 3.0).fract());
    let make = |n: usize, effect: &Effect| -> Option<(i64, Vec<Frame>)> {
        let mut white = White(0x9e37_79b9 ^ (n as u32 * 7919 + 1));
        let (from, mut sound, level) = match *effect {
            Effect::Riser { at, beats, level } => {
                let from = frame(at - beats);
                let count = (frame(at) - from).max(0) as usize;
                let mut sound = noise(&mut white, count, true);
                climb(&mut sound, hertz);
                (from, sound, level)
            }
            Effect::Fall { at, beats } => {
                let count = (frame(at + beats) - frame(at)).max(0) as usize;
                (frame(at), noise(&mut white, count, false), 0.0)
            }
            Effect::Impact { at, deep, level } => (frame(at), impact(&mut white, deep), level),
            Effect::Echo {
                song,
                at,
                beats,
                level,
            } => {
                let beat = pulse.length(at) * f64::from(RATE);
                let long = (beats * beat) as usize;
                let mut word: Vec<Frame> = vec![[0.0; 2]; long];
                for lane in voices.get(&song)? {
                    for (sum, frame) in word.iter_mut().zip(read(lane, frame(at), long)) {
                        sum[0] += frame[0];
                        sum[1] += frame[1];
                    }
                }
                (frame(at), echo(word, beat * 0.75, level), 0.0)
            }
            Effect::Roll {
                song,
                from,
                at,
                beats,
                level,
            } => {
                let stems = sources[song].stems.as_ref()?;
                let hit = read(&stems[1], (from * f64::from(RATE)) as i64 - 48, 7200);
                // The tempo may change on the way.
                let start = frame(at - beats);
                let place = |beat: f64| (frame(at - beats + beat) - start).max(0) as usize;
                (start, roll(&hit, beats, place), level)
            }
            Effect::Swell {
                song,
                from,
                at,
                beats,
                level,
            } => {
                let start = frame(at - beats);
                let count = (frame(at) - start).max(0) as usize;
                let source = &sources[song];
                let pcm = source.stems.as_ref().map_or(&source.pcm, |stems| &stems[3]);
                let ratio = 2f32.powf(plan.songs[song].pitch / 12.0);
                let long = (count as f32 * ratio) as usize + 2;
                let chord = read(pcm, (from * f64::from(RATE)) as i64, long);
                (start, swell(&chord, count, ratio), level)
            }
            Effect::Sub { at, beats, level } => {
                let count = (frame(at + beats) - frame(at)).max(0) as usize;
                (frame(at), sub(count), level)
            }
        };
        let gain = 10f32.powf(level / 20.0);
        for frame in &mut sound {
            *frame = frame.map(|x| x * gain);
        }
        Some((from, sound))
    };
    let mut made = Vec::new();
    for (n, effect) in plan.effects.iter().enumerate() {
        made.extend(make(n, effect));
        if !go_on((n + 1) as f32 / plan.effects.len() as f32) {
            return None;
        }
    }
    made.sort_by_key(|sound| sound.0);
    Some(made)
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
        let level = way * way * if up { 0.2 } else { 0.09 };
        for frame in piece {
            for (side, x) in frame.iter_mut().enumerate() {
                *x = high[side].next(low[side].next(white.next())) * level;
            }
        }
    }
    edges(&mut sound, 48, 480);
    sound
}

/// Adds a tone that climbs two octaves, trembling faster and faster.
fn climb(sound: &mut [Frame], hertz: f32) {
    let count = sound.len() as f32;
    let mut turns = [0.0f32; 3];
    let mut tremble = 0.0f32;
    for (n, frame) in sound.iter_mut().enumerate() {
        let t = n as f32 / count;
        let now = hertz * 4f32.powf(t * t);
        for (turn, off) in turns.iter_mut().zip([0.996, 1.0, 1.004]) {
            *turn = (*turn + now * off / RATE).fract();
        }
        tremble = (tremble + (3.0 + 13.0 * t) / RATE).fract();
        let level = 0.045 * t * t * (0.65 + 0.35 * (tremble * TAU).sin());
        let wave = |turn: f32| (turn * TAU).sin() + 0.35 * (2.0 * turn * TAU).sin();
        let [a, b, c] = turns.map(wave);
        frame[0] += (a + 0.6 * b) * level;
        frame[1] += (c + 0.6 * b) * level;
    }
}

/// A splash, and below it a tone that drops if there is room for it.
fn impact(white: &mut White, deep: bool) -> Vec<Frame> {
    let mut high = [Filter::new(Shape::HighPass, RATE, 3500.0, 0.707, 0.0); 2];
    let frames = (RATE * 2.6) as usize;
    let mut turn = 0.0f32;
    let mut sound: Vec<Frame> = (0..frames)
        .map(|n| {
            let t = n as f32 / RATE;
            let splash = 0.08 * (-t / 0.7).exp() + 0.1 * (-t / 0.06).exp();
            turn += (36.0 + 44.0 * (-t / 0.08).exp()) / RATE;
            let tone = if deep {
                // A little bent, so that small speakers have something of it too.
                ((turn * TAU).sin() * 1.6).tanh() * 0.3 * (-t / 0.4).exp()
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

/// Quarters, then eighths, then sixteenths and even shorter ones, always louder and a little
/// higher.
fn roll(hit: &[Frame], beats: f64, place: impl Fn(f64) -> usize) -> Vec<Frame> {
    let mut hit = hit.to_vec();
    edges(&mut hit, 24, 3600);
    let peak = hit
        .iter()
        .flatten()
        .fold(1e-4f32, |peak, x| peak.max(x.abs()));
    let mut sound = vec![[0.0; 2]; place(beats) + hit.len()];
    let mut at = 0.0;
    while at < beats - 0.01 {
        let left = beats - at;
        let way = (at / beats) as f32;
        let level = 0.13 * 10f32.powf(way * 11.0 / 20.0) / peak;
        let speed = 1.0 + 0.3 * (way - 0.4).max(0.0);
        for (n, sum) in sound[place(at)..].iter_mut().enumerate() {
            let place = n as f32 * speed;
            let (whole, t) = (place as usize, place.fract());
            let Some(pair) = hit.get(whole..whole + 2) else {
                break;
            };
            for side in 0..2 {
                sum[side] += (pair[0][side] * (1.0 - t) + pair[1][side] * t) * level;
            }
        }
        at += match left {
            left if left > 8.01 => 1.0,
            left if left > 4.01 => 0.5,
            left if left > 1.01 => 0.25,
            _ => 0.125,
        };
    }
    sound
}

/// A chord backwards, out of nothing.
fn swell(chord: &[Frame], frames: usize, ratio: f32) -> Vec<Frame> {
    let mut thin = [Filter::new(Shape::HighPass, RATE, 220.0, 0.707, 0.0); 2];
    let mut sound: Vec<Frame> = (0..frames)
        .map(|n| {
            let place = (frames - 1 - n) as f32 * ratio;
            let (whole, t) = (place as usize, place.fract());
            let way = n as f32 / frames as f32;
            let pair = chord.get(whole..whole + 2).unwrap_or(&[[0.0; 2]; 2]);
            [0, 1].map(|side: usize| {
                let x = pair[0][side] * (1.0 - t) + pair[1][side] * t;
                thin[side].next(x) * way * way
            })
        })
        .collect();
    // Songs are loud or quiet, but this should always be the same.
    let peak = sound
        .iter()
        .flatten()
        .fold(0.02f32, |peak, x| peak.max(x.abs()));
    for frame in &mut sound {
        *frame = frame.map(|x| x * 0.3 / peak);
    }
    edges(&mut sound, 480, 240);
    sound
}

/// A note that falls below everything else.
fn sub(frames: usize) -> Vec<Frame> {
    let mut turn = 0.0f32;
    let mut sound: Vec<Frame> = (0..frames)
        .map(|n| {
            let left = 1.0 - n as f32 / frames as f32;
            turn = (turn + (34.0 + 66.0 * left * left) / RATE).fract();
            [((turn * TAU).sin() * 1.5).tanh() * 0.24; 2]
        })
        .collect();
    edges(&mut sound, 720, 1440);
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
