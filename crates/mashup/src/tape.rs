//! Cuts stretches out of a song and lays them on a lane, beat on beat, in the new tempo and pitch.

use crate::{
    plan::{Clip, Curve, Lane, Stem, Way},
    pulse::Pulse,
    study::read,
    view::View,
    Frame, RATE,
};
use std::f64::consts::PI;
use yapdeck_stretch::{warp_while, Knot, Pitch, Shape};
use yapdeck_studio::Pcm;

/// How far drums may simply be played faster or slower, as the logarithm of the speed. A drum that
/// is a little deeper is not noticed, one that is smeared is.
const PLAIN: f64 = 0.13;
/// The same for everything else: five hundredths of a semitone.
const NOTHING: f64 = 0.003;
/// How fast a record is pulled back on average, against its own speed.
const SPIN: f64 = 2.5;
/// Seconds of the song around a stretch, so that its edges are settled.
const MARGIN: f64 = 0.5;

/// A curve that is read from left to right.
pub struct Reader<'a> {
    curve: &'a Curve,
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(curve: &'a Curve) -> Self {
        Self { curve, at: 0 }
    }

    pub fn value(&mut self, beat: f64) -> f32 {
        while self
            .curve
            .get(self.at + 1)
            .is_some_and(|next| next.0 <= beat)
        {
            self.at += 1;
        }
        let Some(a) = self.curve.get(self.at) else {
            return 0.0;
        };
        match self.curve.get(self.at + 1) {
            Some(b) if beat > a.0 && b.0 > a.0 => {
                a.1 + (b.1 - a.1) * ((beat - a.0) / (b.0 - a.0)) as f32
            }
            _ => a.1,
        }
    }
}

/// Reads between the samples.
struct Between {
    table: Vec<f32>,
}

impl Between {
    const TAPS: usize = 32;
    const PLACES: usize = 256;

    fn new(speed: f64) -> Self {
        // What would not fit after speeding up is taken out.
        let edge = (0.98 / speed).min(0.98);
        let half = Self::TAPS as f64 / 2.0;
        let table = (0..=Self::PLACES)
            .flat_map(|place| {
                let off = place as f64 / Self::PLACES as f64;
                let row: Vec<f64> = (0..Self::TAPS)
                    .map(|tap| {
                        let x = tap as f64 - (half - 1.0) - off;
                        let sinc = if x.abs() < 1e-9 {
                            edge
                        } else {
                            (PI * x * edge).sin() / (PI * x)
                        };
                        let t = (x / half).clamp(-1.0, 1.0);
                        sinc * (0.42 + 0.5 * (PI * t).cos() + 0.08 * (2.0 * PI * t).cos())
                    })
                    .collect();
                let sum: f64 = row.iter().sum();
                row.into_iter().map(move |x| (x / sum) as f32)
            })
            .collect();
        Self { table }
    }

    fn read(&self, audio: &[Frame], at: f64) -> Frame {
        let whole = at.floor();
        let from = whole as isize - (Self::TAPS as isize / 2 - 1);
        let Ok(from) = usize::try_from(from) else {
            return [0.0; 2];
        };
        let Some(audio) = audio.get(from..from + Self::TAPS) else {
            return [0.0; 2];
        };
        let place = (at - whole) * Self::PLACES as f64;
        let (row, t) = (place as usize, (place - place.floor()) as f32);
        let a = &self.table[row * Self::TAPS..][..Self::TAPS];
        let b = &self.table[(row + 1).min(Self::PLACES) * Self::TAPS..][..Self::TAPS];
        let mut sum = [0.0; 2];
        for ((frame, a), b) in audio.iter().zip(a).zip(b) {
            let weight = a + (b - a) * t;
            sum[0] += frame[0] * weight;
            sum[1] += frame[1] * weight;
        }
        sum
    }
}

/// Whether a stretch can simply be played, or has to be stretched.
pub fn is_plain(speed: f64, stem: Stem, pitch: f32) -> bool {
    let limit = if stem == Stem::Drums { PLAIN } else { NOTHING };
    speed.ln().abs() < limit && (stem == Stem::Drums || pitch.abs() < 0.02)
}

/// How a clip is played.
pub struct Playing<'a> {
    pub pcm: &'a Pcm,
    pub view: &'a View<'a>,
    pub stem: Stem,
    /// Semitones.
    pub pitch: f32,
    pub pulse: &'a Pulse,
}

/// The sound of a clip, and the frame of the mashup it begins at. Nothing if `go_on`, which gets
/// the share that is done, says no.
fn cut(
    playing: &Playing,
    clip: &Clip,
    go_on: &mut dyn FnMut(f32) -> bool,
) -> Option<(i64, Vec<Frame>)> {
    let Playing {
        pcm,
        view,
        stem,
        pitch,
        pulse,
    } = *playing;
    let rate = f64::from(RATE);
    let map: Vec<Knot> = if clip.way == Way::Tied {
        // Every beat of the song, and where it belongs in the mashup.
        let first = clip.from.floor() as i64 + 1;
        let last = (clip.from + clip.beats).ceil() as i64;
        let inner = (first..last)
            .map(|k| k as f64)
            .filter(|k| *k - clip.from > 0.05 && clip.from + clip.beats - k > 0.05);
        std::iter::once(clip.from)
            .chain(inner)
            .chain([clip.from + clip.beats])
            .map(|k| {
                let at = pulse.time(clip.at + k - clip.from);
                (view.time(k) * rate, at * rate)
            })
            .collect()
    } else {
        let (from, at) = (view.time(clip.from) * rate, pulse.time(clip.at) * rate);
        let long = pulse.time(clip.at + clip.beats) * rate - at;
        vec![(from, at), (from + long, at + long)]
    };
    let (start, end) = (map[0], map[map.len() - 1]);
    let speed = (end.0 - start.0) / (end.1 - start.1);

    // A record that is pulled back plays what was heard before.
    let back = if clip.way == Way::Spin {
        (end.1 - start.1) * SPIN
    } else {
        0.0
    };
    let from = (start.0 - back - MARGIN * rate).floor() as i64;
    let length = (end.0 - start.0 + back + 2.0 * MARGIN * rate) as usize;
    let audio = read(pcm, from, length);
    let map: Vec<Knot> = map
        .iter()
        .map(|knot| (knot.0 - from as f64, knot.1 - start.1))
        .collect();
    let count = (end.1 - start.1).round() as usize;

    let mut sound = if matches!(clip.way, Way::Back | Way::Spin) {
        let is_spin = clip.way == Way::Spin;
        let between = Between::new(if is_spin { 1.6 * SPIN } else { 1.0 });
        let long = (map[1].0 - map[0].0).max(1.0);
        (0..count)
            .map(|n| {
                let t = n as f64 / count as f64;
                let gone = if is_spin {
                    // Twice as fast as on average at first, and hardly at all in the end.
                    -SPIN * count as f64 * (2.0 * t - t * t)
                } else {
                    long * (1.0 - t)
                };
                between.read(&audio, map[0].0 + gone)
            })
            .collect()
    } else if clip.way == Way::Stops {
        let between = Between::new(1.0);
        let pitch = if stem == Stem::Drums { 0.0 } else { pitch };
        let ratio = 2f64.powf(f64::from(pitch) / 12.0);
        (0..count)
            .map(|n| {
                let t = n as f64;
                let gone = ratio * (t - t * t / (2.0 * count as f64));
                between.read(&audio, map[0].0 + gone)
            })
            .collect()
    } else if is_plain(speed, stem, pitch) {
        let between = Between::new(speed);
        let mut sound = Vec::with_capacity(count);
        for pair in map.windows(2) {
            let step = (pair[1].0 - pair[0].0) / (pair[1].1 - pair[0].1);
            while sound.len() < count && (sound.len() as f64) < pair[1].1 {
                let at = pair[0].0 + (sound.len() as f64 - pair[0].1) * step;
                sound.push(between.read(&audio, at));
            }
        }
        sound.resize(count, [0.0; 2]);
        sound
    } else {
        let pitch = if stem == Stem::Drums {
            Pitch {
                semitones: (12.0 * speed.log2()).clamp(-1.5, 1.5) as f32,
                keep_formants: false,
            }
        } else {
            Pitch {
                semitones: pitch,
                keep_formants: stem == Stem::Voice && pitch.abs() > 0.4,
            }
        };
        let shape = Shape::fine(RATE);
        let sound = warp_while(audio.as_flattened(), 2, &map, pitch, shape, go_on)?;
        sound.as_chunks::<2>().0.to_vec()
    };

    let beat = pulse.length(clip.at);
    let frames = |beats: f64| ((beats * beat * rate) as usize).min(sound.len());
    let (rise, fall) = (frames(clip.fade_in), frames(clip.fade_out));
    // Both sides of a join together keep their level.
    let ease = |t: f32| (t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin();
    for (n, frame) in sound.iter_mut().take(rise).enumerate() {
        let gain = ease(n as f32 / rise as f32);
        *frame = frame.map(|x| x * gain);
    }
    for (n, frame) in sound.iter_mut().rev().take(fall).enumerate() {
        let gain = ease(n as f32 / fall as f32);
        *frame = frame.map(|x| x * gain);
    }
    Some((start.1.round() as i64, sound))
}

/// Lays the clips of a lane one after the other and hands over what is complete, in order and
/// without gaps, until `frames` are done. Only what overlaps is kept in memory. False if `go_on`,
/// which gets the share of a clip that was made since it was last asked, said no.
pub fn lay(
    playing: &Playing,
    lane: &Lane,
    frames: i64,
    mut go_on: impl FnMut(&Clip, f32) -> bool,
    mut each: impl FnMut(&mut [Frame]) -> std::io::Result<bool>,
) -> std::io::Result<bool> {
    const PIECE: usize = 9600;
    let mut waiting: Vec<Frame> = Vec::new();
    let mut done: i64 = 0;
    let mut hand_over = |waiting: &mut Vec<Frame>, done: &mut i64, until: i64| {
        let count = (until - *done).max(0) as usize;
        if waiting.len() < count {
            waiting.resize(count, [0.0; 2]);
        }
        for piece in waiting[..count].chunks_mut(PIECE) {
            if !each(piece)? {
                return Ok(false);
            }
        }
        waiting.drain(..count);
        *done += count as i64;
        std::io::Result::Ok(true)
    };
    for clip in &lane.clips {
        let mut told = 0.0;
        let mut asked = |share: f32| {
            let more = share - told;
            told = share;
            go_on(clip, more)
        };
        let Some((at, sound)) = cut(playing, clip, &mut asked) else {
            return Ok(false);
        };
        if !asked(1.0) {
            return Ok(false);
        }
        // What is before this clip will not change any more.
        let until = at.clamp(done, frames.max(done));
        if !hand_over(&mut waiting, &mut done, until)? {
            return Ok(false);
        }
        let skip = (done - at).max(0) as usize;
        let offset = (at - done).max(0) as usize;
        let sound = &sound[skip.min(sound.len())..];
        if waiting.len() < offset + sound.len() {
            waiting.resize(offset + sound.len(), [0.0; 2]);
        }
        for (sum, frame) in waiting[offset..].iter_mut().zip(sound) {
            sum[0] += frame[0];
            sum[1] += frame[1];
        }
    }
    hand_over(&mut waiting, &mut done, frames)
}
