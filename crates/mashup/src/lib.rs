//! Makes one new song out of two to four: who sings, who plays and who gives the beat changes from
//! part to part, the way a producer would do it.
//!
//! [`plan`] decides everything and gives plain data. [`render`] makes the sound, with every lane as
//! a recording of its own, and [`project`] opens those in the sound editor.

mod arrange;
mod cast;
mod chance;
mod cook;
mod dress;
mod ear;
mod effects;
mod even;
mod fit;
mod lanes;
mod master;
mod plan;
mod project;
mod pulse;
mod quick;
mod render;
mod shape;
mod study;
mod tape;
#[cfg(test)]
mod tests;
mod tone;
mod view;
mod wish;

pub use plan::{
    plan, Change, Clip, Curve, Effect, Kind, Lane, Look, Plan, Reason, Section, Spot, Stem, Turn,
    Warning, Way, VERSION,
};
pub use project::{project, Words};
pub use pulse::Pulse;
pub use render::{render, Rendered, Track};
pub use study::Details;
pub use wish::{DropKind, Preset, Speed, Voices, Weave, Wish, MOST_SONGS};

use std::{
    fmt, io,
    sync::{Arc, OnceLock},
};
use yapdeck_studio::Pcm;

pub type Frame = [f32; 2];

/// Goes up whenever [`Details`] would come out differently, so that kept ones are made again.
pub const DETAILS: u32 = 3;

const RATE: f32 = 48_000.0;

/// Lanes that are worked on at once. More would be quicker, but the user is doing other things too.
const LANE_THREADS: usize = 3;

/// A song that can be used, with everything that is known about it.
pub struct Source {
    pub id: String,
    pub title: String,
    pub song: yapdeck_beat::Song,
    pub pcm: Arc<Pcm>,
    /// Voice, drums, bass and the rest. They add up to the song.
    pub stems: Option<[Arc<Pcm>; 4]>,
    details: OnceLock<Details>,
}

impl Source {
    pub fn new(
        id: String,
        title: String,
        song: yapdeck_beat::Song,
        pcm: Arc<Pcm>,
        stems: Option<[Arc<Pcm>; 4]>,
    ) -> Self {
        Self {
            id,
            title,
            song,
            pcm,
            stems,
            details: OnceLock::new(),
        }
    }

    /// Uses what was found out about this song and its parts earlier.
    pub fn with_details(self, details: Details) -> Self {
        Self {
            details: details.into(),
            ..self
        }
    }

    /// Listens to the song and its parts, the first time it is asked. Takes a few seconds. `None`
    /// if `keep_on`, which gets 0 to 1, said no.
    pub fn study(&self, keep_on: &(dyn Fn(f32) -> bool + Sync)) -> Option<&Details> {
        if self.details.get().is_none() {
            let _ = self.details.set(study::study(self, keep_on)?);
        }
        self.details.get()
    }

    fn details(&self) -> Option<&Details> {
        self.study(&|_| true)
    }
}

#[derive(Debug)]
pub enum Error {
    Cancelled,
    /// It takes two songs.
    TooFew,
    /// The song at this place has no beat to follow.
    NoBeat(usize),
    /// Nothing can be made of these songs.
    NothingFits,
    Disk(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::TooFew => f.write_str("a mashup needs two songs"),
            Self::NoBeat(at) => write!(f, "song {} has no beat", at + 1),
            Self::NothingFits => f.write_str("nothing of these songs fits together"),
            Self::Disk(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::Interrupted {
            Self::Cancelled
        } else {
            Self::Disk(error)
        }
    }
}
