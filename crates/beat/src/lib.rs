//! Listens to a whole song and finds what a DJ needs to know about it: beats, bars, key, parts and
//! loudness, and a coloured picture of the wave.

mod key;

pub use key::Key;

use serde::{Deserialize, Serialize};

pub type Frame = [f32; 2];

/// Goes up whenever the results get better, so that songs are listened to again.
pub const VERSION: u32 = 1;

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
    let _ = read;
    Song {
        version: VERSION,
        duration: frames as f64 / 48_000.0,
        end: frames as f64 / 48_000.0,
        ..Song::default()
    }
}
