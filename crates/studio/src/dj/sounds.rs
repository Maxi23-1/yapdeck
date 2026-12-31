//! Recordings that no song brings along: what rises before a big moment, what hits on it, songs
//! that slow down like a tape, and stretches that glide from one tempo to another.

use super::whole;
use crate::{render, Frame, Live, PartOf, Pcm, Project, Region, Store, Writer, RATE};
use std::{
    f32::consts::TAU,
    hash::{DefaultHasher, Hasher},
    io,
    sync::Arc,
};
use yapdeck_dsp::{Filter, Shape};
use yapdeck_stretch::{warp, Knot, Pitch, Shape as Grain};

const HERTZ: f32 = RATE as f32;

/// What happens to the record while a project is played from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Steady,
    /// Slower and slower, down to nothing.
    Stops,
    /// Thrown backwards from its end, until it stops.
    Back,
}

/// Says how a recording is made. The same one always makes the same sound.
#[derive(Clone, Debug, PartialEq)]
pub enum Recipe {
    /// Grows until its end, in seconds.
    Riser { seconds: f64 },
    /// The other way round, to land on.
    Fall { seconds: f64 },
    /// A snare that gets faster and louder. A beat takes `beat` seconds.
    Roll { beats: f64, beat: f64 },
    /// A deep hit with a cymbal.
    Impact { deep: bool },
    /// A heart that beats faster and faster.
    Heart { beats: f64, beat: f64 },
    /// A siren that wails faster and faster.
    Siren { beats: f64, beat: f64 },
    /// Hats and claps over the first bars after a drop, which fade away.
    Groove { beats: f64, beat: f64 },
    /// A stretch of a recording whose speed goes from one to another.
    Glide {
        media: String,
        /// Where it was cut from, if that is a part of a song.
        part: Option<PartOf>,
        /// Moments of the recording, in seconds.
        from: f64,
        to: f64,
        speeds: (f64, f64),
        pitch: f64,
    },
    /// What a small project of its own sounds like.
    Bounce {
        key: &'static str,
        project: Box<Project>,
        turn: Turn,
    },
}

impl Recipe {
    /// What all recordings made here are called at the start.
    pub const PREFIX: &'static str = "fx-";

    /// What it is, as a word for names.
    pub fn key(&self) -> &'static str {
        match self {
            Self::Riser { .. } => "riser",
            Self::Fall { .. } => "fall",
            Self::Roll { .. } => "roll",
            Self::Impact { .. } => "impact",
            Self::Groove { .. } => "groove",
            Self::Heart { .. } => "heart",
            Self::Siren { .. } => "siren",
            Self::Glide { .. } => "glide",
            Self::Bounce { key, .. } => key,
        }
    }

    pub fn id(&self) -> String {
        let mut hasher = DefaultHasher::new();
        hasher.write(format!("{self:?}").as_bytes());
        let prefix = match self {
            // A part of a song, not an effect.
            Self::Glide { .. } => "",
            _ => Self::PREFIX,
        };
        format!("{prefix}{}-{:016x}", self.key(), hasher.finish())
    }

    pub fn part(&self) -> Option<PartOf> {
        match self {
            Self::Glide { part, .. } => part.clone(),
            _ => None,
        }
    }

    pub fn seconds(&self) -> f64 {
        whole(match self {
            Self::Riser { seconds } | Self::Fall { seconds } => *seconds,
            Self::Roll { beats, beat }
            | Self::Groove { beats, beat }
            | Self::Heart { beats, beat }
            | Self::Siren { beats, beat } => beats * beat,
            Self::Impact { deep } => {
                if *deep {
                    3.2
                } else {
                    1.6
                }
            }
            Self::Glide {
                from, to, speeds, ..
            } => 2.0 * (to - from) / (speeds.0 + speeds.1),
            Self::Bounce { project, .. } => project.length(),
        })
    }

    /// Recordings that have to be there first: their names, speeds and pitches.
    pub fn needs(&self) -> Vec<(String, f64, f64)> {
        match self {
            Self::Glide { media, .. } => vec![(media.clone(), 1.0, 0.0)],
            Self::Bounce { project, .. } => {
                let clips = project.tracks.iter().flat_map(|track| &track.clips);
                clips
                    .map(|clip| (clip.media.clone(), clip.speed, clip.pitch))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Slow for long ones. Everything it needs has to be in the store.
    pub fn make(&self, store: &Arc<Store>, out: &mut Writer) -> io::Result<()> {
        let frames = (self.seconds() * RATE).round() as usize;
        let sound = match self {
            Self::Riser { .. } => riser(frames),
            Self::Fall { .. } => fall(frames),
            Self::Roll { beats, beat } => roll(frames, *beats, *beat),
            Self::Impact { deep } => impact(frames, *deep),
            Self::Groove { beats, beat } => groove(frames, *beats, *beat),
            Self::Heart { beats, beat } => heart(frames, *beats, *beat),
            Self::Siren { beats, .. } => siren(frames, *beats),
            Self::Glide {
                media,
                from,
                to,
                speeds,
                pitch,
                ..
            } => {
                let pcm = store
                    .get(media)
                    .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
                glide(&pcm, (*from, *to), *speeds, *pitch, frames)
            }
            Self::Bounce { project, turn, .. } => {
                let live = Arc::new(Live::new((**project).clone(), store.clone()));
                let region = Region {
                    from: 0.0,
                    to: self.seconds(),
                    looped: false,
                };
                let mut sound = Vec::with_capacity(frames);
                render(live, Some(region), |block| {
                    sound.extend_from_slice(block);
                    Ok(())
                })?;
                sound.resize(frames, [0.0; 2]);
                match turn {
                    Turn::Steady => sound,
                    Turn::Stops => stopped(&sound),
                    Turn::Back => thrown(&sound),
                }
            }
        };
        out.push(&sound)
    }
}

struct White(u32);

impl White {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Fades both ends, in frames.
fn edges(sound: &mut [Frame], rise: usize, fall: usize) {
    let count = sound.len();
    for (n, frame) in sound.iter_mut().enumerate() {
        let gain = (n as f32 / rise as f32)
            .min((count - 1 - n) as f32 / fall as f32)
            .min(1.0);
        *frame = frame.map(|x| x * gain);
    }
}

/// Noise through a window that moves up as `way` goes from 0 to 1.
fn wind(
    seed: u32,
    frames: usize,
    level: impl Fn(f32) -> f32,
    way: impl Fn(f32) -> f32,
) -> Vec<Frame> {
    let mut white = White(seed);
    let blank = Filter::default();
    let (mut low, mut high) = ([[blank; 2]; 2], [blank; 2]);
    let mut sound = vec![[0.0; 2]; frames];
    let pieces = frames.div_ceil(64).max(1) as f32;
    for (n, piece) in sound.chunks_mut(64).enumerate() {
        let t = n as f32 / pieces;
        let way = way(t);
        for side in 0..2 {
            // A little apart, which makes it wide.
            let hertz = 700.0 * 18f32.powf(way) * [0.94, 1.06][side];
            low[side][0].set(Shape::LowPass, HERTZ, hertz, 1.6, 0.0);
            low[side][1].set(Shape::LowPass, HERTZ, hertz, 0.7, 0.0);
            high[side].set(Shape::HighPass, HERTZ, 250.0 * 10f32.powf(way), 0.8, 0.0);
        }
        let level = level(t);
        for frame in piece {
            for (side, x) in frame.iter_mut().enumerate() {
                let y = low[side].iter_mut().fold(white.next(), |x, f| f.next(x));
                *x = high[side].next(y) * level;
            }
        }
    }
    sound
}

fn riser(frames: usize) -> Vec<Frame> {
    let mut sound = wind(0x9e37_79b9, frames, |t| 0.05 + 0.4 * t * t, |t| t);
    // Below the noise a chord slides up by an octave and trembles faster and faster.
    let mut turns = [0.0f32; 6];
    let mut tremble = 0.0f32;
    let mut soft = [Filter::default(); 2];
    let total = frames.max(1) as f32;
    for (n, frame) in sound.iter_mut().enumerate() {
        let t = n as f32 / total;
        if n % 64 == 0 {
            for filter in &mut soft {
                filter.set(Shape::LowPass, HERTZ, 500.0 * 12f32.powf(t), 0.9, 0.0);
            }
        }
        tremble += (3.0 + 13.0 * t * t) / HERTZ;
        let gate = 0.62 + 0.38 * (tremble * TAU).cos();
        let base = 110.0 * 2f32.powf(t * 2.0);
        let mut pair = [0.0; 2];
        for (voice, turn) in turns.iter_mut().enumerate() {
            let apart = 1.0 + (voice as f32 - 2.5) * 0.0035;
            let step = base * apart * if voice % 3 == 2 { 1.5 } else { 1.0 } / HERTZ;
            *turn = (*turn + step).fract();
            pair[voice % 2] += *turn * 2.0 - 1.0;
        }
        let level = 0.075 * t.powf(1.4) * gate;
        for (side, x) in frame.iter_mut().enumerate() {
            *x = *x * (0.8 + 0.2 * gate) + soft[side].next(pair[side]) * level;
        }
    }
    edges(&mut sound, 480, 240);
    sound
}

fn fall(frames: usize) -> Vec<Frame> {
    let mut sound = wind(
        0x51f1_5e4d,
        frames,
        |t| 0.2 * (1.0 - t).powi(2),
        |t| 0.9 * (1.0 - t),
    );
    edges(&mut sound, 48, 480);
    sound
}

/// One hit of a snare: a short tone and a burst of noise.
fn snare(white: &mut White, level: f32) -> Vec<Frame> {
    let mut high = [Filter::new(Shape::HighPass, HERTZ, 1400.0, 0.8, 0.0); 2];
    let (mut low, mut top) = (0.0f32, 0.0f32);
    let mut sound: Vec<Frame> = (0..7200)
        .map(|n| {
            let t = n as f32 / HERTZ;
            low += (185.0 + 90.0 * (-t / 0.012).exp()) / HERTZ;
            top += 331.0 / HERTZ;
            let tone = ((low * TAU).sin() + 0.5 * (top * TAU).sin()) * 0.45 * (-t / 0.05).exp();
            let burst = 0.75 * (-t / 0.055).exp() + 0.2 * (-t / 0.012).exp();
            [0, 1].map(|side: usize| (high[side].next(white.next()) * burst + tone) * level)
        })
        .collect();
    edges(&mut sound, 24, 1200);
    sound
}

fn clap(white: &mut White, level: f32) -> Vec<Frame> {
    let mut band = [Filter::new(Shape::HighPass, HERTZ, 900.0, 0.9, 0.0); 2];
    let mut soft = [Filter::new(Shape::LowPass, HERTZ, 6500.0, 0.7, 0.0); 2];
    let mut sound: Vec<Frame> = (0..9600)
        .map(|n| {
            let t = n as f32 / HERTZ;
            // A few hands, never quite together.
            let hands = [0.0, 0.009, 0.019]
                .iter()
                .filter(|at| t >= **at)
                .map(|at| (-(t - at) / 0.005).exp())
                .fold(0.0, f32::max);
            let level = level
                * (hands
                    + if t > 0.019 {
                        0.4 * (-(t - 0.019) / 0.06).exp()
                    } else {
                        0.0
                    });
            [0, 1].map(|side: usize| soft[side].next(band[side].next(white.next())) * level)
        })
        .collect();
    edges(&mut sound, 12, 1200);
    sound
}

fn hat(white: &mut White, level: f32, ring: f32) -> Vec<Frame> {
    let mut high = [Filter::new(Shape::HighPass, HERTZ, 7500.0, 0.8, 0.0); 2];
    let mut sound: Vec<Frame> = (0..(ring * 5.0 * HERTZ) as usize)
        .map(|n| {
            let level = level * (-(n as f32 / HERTZ) / ring).exp();
            [0, 1].map(|side: usize| high[side].next(white.next()) * level)
        })
        .collect();
    edges(&mut sound, 12, 240);
    sound
}

fn add(sound: &mut [Frame], at: f64, hit: &[Frame], level: f32) {
    let from = (at * RATE).round() as usize;
    for (sum, frame) in sound.iter_mut().skip(from).zip(hit) {
        sum[0] += frame[0] * level;
        sum[1] += frame[1] * level;
    }
}

/// How long it is until the next hit, with `left` beats to go: quarters, eighths, sixteenths.
pub fn step(left: f64) -> f64 {
    match left {
        left if left > 4.01 => 1.0,
        left if left > 2.01 => 0.5,
        _ => 0.25,
    }
}

fn roll(frames: usize, beats: f64, beat: f64) -> Vec<Frame> {
    let mut white = White(0x1234_5677);
    let hit = snare(&mut white, 0.5);
    let mut sound = vec![[0.0; 2]; frames];
    let mut at = 0.0;
    while at < beats - 0.01 {
        let way = (at / beats) as f32;
        add(&mut sound, at * beat, &hit, 0.3 + 0.7 * way * way);
        at += step(beats - at);
    }
    edges(&mut sound, 1, 240);
    sound
}

fn impact(frames: usize, deep: bool) -> Vec<Frame> {
    let mut white = White(0x2f6e_2b1d);
    let mut high = [Filter::new(Shape::HighPass, HERTZ, 3200.0, 0.7, 0.0); 2];
    let mut body = [Filter::new(Shape::LowPass, HERTZ, 900.0, 0.7, 0.0); 2];
    let mut turn = 0.0f32;
    let ring = if deep { 0.75 } else { 0.4 };
    let mut sound: Vec<Frame> = (0..frames)
        .map(|n| {
            let t = n as f32 / HERTZ;
            turn += (34.0 + 80.0 * (-t / 0.05).exp()) / HERTZ;
            let tone = if deep {
                // Bent a little, so that small speakers let it be heard too.
                ((turn * TAU).sin() * 1.6).tanh() * 0.44 * (-t / 0.42).exp()
            } else {
                0.0
            };
            let splash = 0.21 * (-t / ring).exp() + 0.16 * (-t / 0.03).exp();
            let thud = 0.64 * (-t / 0.07).exp();
            [0, 1].map(|side: usize| {
                let noise = white.next();
                high[side].next(noise) * splash + body[side].next(noise) * thud + tone
            })
        })
        .collect();
    edges(&mut sound, 24, 9600);
    sound
}

/// Two thumps in two beats at first, then in every beat, and only single ones in the last two.
fn heart(frames: usize, beats: f64, beat: f64) -> Vec<Frame> {
    let mut turn = 0.0f32;
    let mut thump: Vec<Frame> = (0..14_400)
        .map(|n| {
            let t = n as f32 / HERTZ;
            turn = (turn + (46.0 + 44.0 * (-t / 0.03).exp()) / HERTZ).fract();
            // Bent, so that small speakers let it be heard too.
            let body = ((turn * TAU).sin() * 2.4 * (-t / 0.1).exp()).tanh();
            let knock = (t * 172.0 * TAU).sin() * (-t / 0.028).exp() * 0.3;
            [(body + knock) * 0.42; 2]
        })
        .collect();
    edges(&mut thump, 160, 2400);
    let mut sound = vec![[0.0; 2]; frames];
    let mut at = 0.0;
    while at < beats - 0.01 {
        let level = 0.6 + 0.4 * (at / beats) as f32;
        add(&mut sound, at * beat, &thump, level);
        let (next, second) = match beats - at {
            left if left > 8.01 => (2.0, Some(0.5)),
            left if left > 2.01 => (1.0, Some(0.33)),
            _ => (0.5, None),
        };
        if let Some(second) = second {
            add(&mut sound, (at + second) * beat, &thump, level * 0.55);
        }
        at += next;
    }
    edges(&mut sound, 1, 960);
    sound
}

fn siren(frames: usize, beats: f64) -> Vec<Frame> {
    let mut soft = [Filter::new(Shape::LowPass, HERTZ, 3600.0, 0.7, 0.0); 2];
    let (mut turns, mut wail) = ([0.0f32, 0.3], 0.0f32);
    let mut sound: Vec<Frame> = (0..frames)
        .map(|n| {
            let t = n as f32 / frames as f32;
            // One wail in four beats at first, and one in every beat in the end.
            wail = (wail + (0.25 + 0.75 * t) * beats as f32 / frames as f32).fract();
            let hertz = 420.0 * 2f32.powf(1.1 * t - 0.55 * (wail * TAU).cos());
            let level = 0.05 + 0.12 * t * t;
            [0, 1].map(|side: usize| {
                let turn = &mut turns[side];
                *turn = (*turn + hertz * [0.997, 1.003][side] / HERTZ).fract();
                let wave = (*turn * TAU).sin() + 0.5 * (*turn * 2.0 * TAU).sin();
                soft[side].next(wave + 0.33 * (*turn * 3.0 * TAU).sin()) * level
            })
        })
        .collect();
    edges(&mut sound, 4800, 480);
    sound
}

fn groove(frames: usize, beats: f64, beat: f64) -> Vec<Frame> {
    let mut white = White(0x6b84_21a3);
    let clap = clap(&mut white, 0.42);
    let open = hat(&mut white, 0.3, 0.05);
    let closed = hat(&mut white, 0.16, 0.018);
    let mut sound = vec![[0.0; 2]; frames];
    let level = |at: f64| {
        // Full at first, and then it slips away.
        let left = ((beats - at) / (beats * 0.6)).clamp(0.0, 1.0) as f32;
        left * left * (3.0 - 2.0 * left)
    };
    for quarter in 0..(beats * 4.0) as usize {
        let at = quarter as f64 / 4.0;
        match quarter % 4 {
            0 if quarter / 4 % 2 == 1 => add(&mut sound, at * beat, &clap, level(at)),
            0 => {}
            2 => add(&mut sound, at * beat, &open, level(at)),
            _ => add(&mut sound, at * beat, &closed, level(at)),
        }
    }
    edges(&mut sound, 1, 480);
    sound
}

/// Slower and slower, down to nothing.
fn stopped(sound: &[Frame]) -> Vec<Frame> {
    let frames = sound.len() as f64;
    // Its speed goes from 1 to 0 like a hand on the record: at first hardly, then quickly.
    let mut dull = [Filter::default(); 2];
    let mut at = 0.0f64;
    let mut stopped: Vec<Frame> = (0..sound.len())
        .map(|n| {
            let t = n as f64 / frames;
            let speed = (1.0 - t * t).max(0.0);
            if n % 32 == 0 {
                let hertz = 200.0 + 18_000.0 * speed as f32;
                dull.iter_mut()
                    .for_each(|filter| filter.set(Shape::LowPass, HERTZ, hertz, 0.7, 0.0));
            }
            let (whole, part) = (at as usize, at.fract() as f32);
            let a = sound.get(whole).copied().unwrap_or_default();
            let b = sound.get(whole + 1).copied().unwrap_or_default();
            at += speed;
            let level = (speed as f32 * 5.0).min(1.0);
            [0, 1].map(|side: usize| dull[side].next(a[side] + (b[side] - a[side]) * part) * level)
        })
        .collect();
    edges(&mut stopped, 1, 480);
    stopped
}

/// From its end backwards: fast at first, and then the hand holds it.
fn thrown(sound: &[Frame]) -> Vec<Frame> {
    let frames = sound.len() as f64;
    let mut thrown: Vec<Frame> = (0..sound.len())
        .map(|n| {
            let left = 1.0 - n as f64 / frames;
            let at = (left * left * left * (frames - 1.0)).max(0.0);
            let (whole, part) = (at as usize, at.fract() as f32);
            let a = sound.get(whole).copied().unwrap_or_default();
            let b = sound.get(whole + 1).copied().unwrap_or_default();
            // So slow that it is only a rumble.
            let level = (left as f32 * 4.0).min(1.0);
            [0, 1].map(|side: usize| (a[side] + (b[side] - a[side]) * part) * level)
        })
        .collect();
    edges(&mut thrown, 96, 480);
    thrown
}

fn glide(
    pcm: &Pcm,
    stretch: (f64, f64),
    speeds: (f64, f64),
    pitch: f64,
    frames: usize,
) -> Vec<Frame> {
    /// Seconds around it, so that its edges are settled.
    const MARGIN: f64 = 0.5;
    const KNOTS: usize = 64;
    let (from, to) = stretch;
    let first = ((from - MARGIN) * RATE).round();
    let mut audio = vec![[0.0; 2]; ((to - from + 2.0 * MARGIN) * RATE) as usize];
    pcm.read(first as i64, &mut audio);
    let length = 2.0 * (to - from) / (speeds.0 + speeds.1);
    let map: Vec<Knot> = (0..=KNOTS)
        .map(|n| {
            let t = length * n as f64 / KNOTS as f64;
            let moment = from + speeds.0 * t + (speeds.1 - speeds.0) * t * t / (2.0 * length);
            (moment * RATE - first, t * RATE)
        })
        .collect();
    let pitch = Pitch {
        semitones: pitch as f32,
        keep_formants: false,
    };
    let made = warp(audio.as_flattened(), 2, &map, pitch, Grain::fine(HERTZ));
    let mut made = made.as_chunks::<2>().0.to_vec();
    made.resize(frames, [0.0; 2]);
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::tests::Folder;

    fn made(recipe: &Recipe) -> Vec<Frame> {
        let folder = Folder::new(&recipe.id());
        let store = Arc::new(Store::new(folder.0.clone()).unwrap());
        let pcm = store.write("x", |out| recipe.make(&store, out)).unwrap();
        let mut audio = vec![[0.0; 2]; pcm.frames() as usize];
        pcm.read(0, &mut audio);
        audio
    }

    fn rms(audio: &[Frame]) -> f32 {
        (audio.iter().flatten().map(|x| x * x).sum::<f32>() / (2 * audio.len()) as f32).sqrt()
    }

    #[test]
    fn sounds_are_as_long_and_as_loud_as_they_should_be() {
        let recipes = [
            Recipe::Riser { seconds: 7.5 },
            Recipe::Fall { seconds: 4.0 },
            Recipe::Roll {
                beats: 8.0,
                beat: 0.47,
            },
            Recipe::Impact { deep: true },
            Recipe::Impact { deep: false },
            Recipe::Groove {
                beats: 16.0,
                beat: 0.5,
            },
        ];
        for recipe in recipes {
            let audio = made(&recipe);
            assert_eq!(audio.len(), (recipe.seconds() * RATE).round() as usize);
            let peak = audio.iter().flatten().fold(0.0f32, |a, b| a.max(b.abs()));
            assert!((0.08..0.95).contains(&peak), "{recipe:?}: {peak}");
            assert!(audio.iter().flatten().all(|x| x.is_finite()));
        }
    }

    #[test]
    fn a_riser_rises_and_a_groove_goes_away() {
        let riser = made(&Recipe::Riser { seconds: 6.0 });
        let parts: Vec<f32> = riser.chunks(48_000).map(rms).collect();
        assert!(parts.windows(2).all(|pair| pair[1] > pair[0]), "{parts:?}");
        let groove = made(&Recipe::Groove {
            beats: 16.0,
            beat: 0.5,
        });
        let bars: Vec<f32> = groove.chunks(96_000).map(rms).collect();
        assert!(bars[3] < bars[0] * 0.4, "{bars:?}");
    }

    #[test]
    fn a_glide_starts_and_ends_at_its_speeds() {
        let folder = Folder::new("glide");
        let store = Arc::new(Store::new(folder.0.clone()).unwrap());
        // A click every half a second.
        let mut audio = vec![[0.0f32; 2]; 48_000 * 30];
        for beat in audio.chunks_mut(24_000) {
            for (n, frame) in beat.iter_mut().take(200).enumerate() {
                *frame = [if n % 8 < 4 { 0.8 } else { -0.8 }; 2];
            }
        }
        store.write("a", |out| out.push(&audio)).unwrap();
        let recipe = Recipe::Glide {
            media: "a".into(),
            part: None,
            from: 5.25,
            to: 21.25,
            speeds: (1.1, 1.0),
            pitch: 0.0,
        };
        let pcm = store.write("b", |out| recipe.make(&store, out)).unwrap();
        assert!((pcm.duration() - 16.0 / 1.05).abs() < 1e-3);
        let mut made = vec![[0.0; 2]; pcm.frames() as usize];
        pcm.read(0, &mut made);
        let clicks: Vec<f64> = {
            let mut found = Vec::new();
            for (n, frame) in made.iter().enumerate() {
                let at = n as f64 / RATE;
                if frame[0].abs() > 0.3 && found.last().is_none_or(|last| at > last + 0.2) {
                    found.push(at);
                }
            }
            found
        };
        assert_eq!(clicks.len(), 32);
        assert!((clicks[1] - clicks[0] - 0.5 / 1.1).abs() < 0.004);
        assert!((clicks[31] - clicks[30] - 0.5).abs() < 0.004);
    }
}
