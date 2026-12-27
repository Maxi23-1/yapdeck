//! Listens to a whole song and finds what a DJ needs to know about it: beats, bars, key, parts and
//! loudness, and a coloured picture of the wave.

mod attack;
mod detail;
mod filter;
mod grid;
mod hear;
mod key;
mod level;
mod parts;
mod tempo;
mod tone;

pub use detail::{detail, Beat, Detail, BEAT_STEPS};
pub use key::Key;

use serde::{Deserialize, Serialize};

pub type Frame = [f32; 2];

/// Frames in a second.
const RATE: usize = 48_000;

/// Goes up whenever the results get better, so that songs are listened to again.
pub const VERSION: u32 = 2;

/// Columns in a second of [`Song::wave`].
pub const COLUMNS: usize = 150;
/// Bytes in a column: low, middle and high frequencies, each from 0 to 255.
pub const COLUMN_BYTES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Label {
    Intro,
    #[default]
    Verse,
    /// Grows towards what comes next.
    Build,
    /// The part everybody waits for: a chorus or a drop.
    Peak,
    /// Calm in the middle.
    Break,
    Outro,
}

/// A part of a song that belongs together. It begins on the first beat of a bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Section {
    /// Seconds.
    pub from: f64,
    pub to: f64,
    /// 0 to 1, against the rest of the song.
    pub energy: f32,
    /// Share of it in which somebody seems to sing, 0 to 1.
    pub voice: f32,
    pub label: Label,
}

/// Everything that is known about a song.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Song {
    pub version: u32,
    /// Seconds.
    pub duration: f64,
    pub bpm: f32,
    /// Seconds. Empty if there is no beat.
    pub beats: Vec<f32>,
    /// Index of the beat that opens the first whole bar.
    pub downbeat: usize,
    /// How sure it is that the beats are right, 0 to 1.
    pub sure: f32,
    pub key: Option<Key>,
    pub key_sure: f32,
    /// How far the song is from 440 Hz, in cents.
    pub tuning: f32,
    /// LUFS
    pub loudness: f32,
    /// Highest sample, 0 to 1.
    pub peak: f32,
    /// Where there is something to hear, in seconds.
    pub start: f64,
    pub end: f64,
    pub sections: Vec<Section>,
    /// Columns of [`COLUMN_BYTES`] bytes. Kept in a file of its own.
    #[serde(skip)]
    pub wave: Vec<u8>,
}

/// Listens to a song of `frames` frames at 48 kHz. `read` fills a buffer with what starts at a
/// frame, and with silence after the end.
pub fn analyse(frames: i64, read: impl Fn(i64, &mut [Frame])) -> Song {
    let heard = hear::hear(frames, hear::Look::LONG, &read);
    let even = hear::Rise {
        low: tempo::even_out(&heard.rise.low),
        middle: tempo::even_out(&heard.rise.middle),
        high: tempo::even_out(&heard.rise.high),
        all: tempo::even_out(&heard.rise.all),
    };
    let beats = grid::find(&heard, &even, frames, &read);
    let downbeat = grid::downbeat(&heard, &even, &beats.times);
    let tuning = tone::tuning(&heard);
    let (key, key_sure) = tone::find(&heard, tuning);
    let (start, end) = level::bounds(&heard);
    Song {
        version: VERSION,
        duration: heard.duration,
        bpm: beats.bpm as f32,
        sections: parts::find(&heard, tuning, &beats.times, downbeat, start, end),
        beats: beats.times.iter().map(|time| *time as f32).collect(),
        downbeat,
        sure: beats.sure,
        key,
        key_sure,
        tuning,
        loudness: level::loudness(&heard.power),
        peak: heard.peak,
        start,
        end,
        wave: level::picture(&heard.wave),
    }
}
