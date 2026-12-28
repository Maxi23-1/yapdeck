//! What a DJ does with songs, done to a project: a way from one song into the next, and drops.
//!
//! Nothing here makes a sound. [`mix`] and [`drop`] take a project and give back another one, made
//! of the clips and lines that anybody could have made by hand, and a [`Recipe`] for each recording
//! that is not there yet.

mod drop;
mod edit;
mod lines;
mod mix;
mod sounds;
mod style;
mod tune;

pub use drop::{drop, moments, Drop, Dropped, Kind, Moment};
pub use mix::{mix, Join, Joined, Mixed};
pub use sounds::Recipe;
pub use style::Style;

use crate::{Media, Pcm, Store};
use serde::Serialize;
use std::{collections::HashMap, fmt, io, sync::Arc};
use yapdeck_beat::Song;

/// What was found out about recordings, by their ids.
pub type Songs = HashMap<String, Arc<Song>>;

/// What new clips and tracks are called, in the language of the user.
pub type Names = HashMap<String, String>;

/// A recording that has to be made before the project can be heard.
#[derive(Clone, Debug)]
pub struct Extra {
    pub media: Media,
    pub recipe: Recipe,
}

impl Extra {
    /// Slow: makes it and everything it is made of, unless that is there already.
    pub fn make(&self, store: &Arc<Store>) -> io::Result<Arc<Pcm>> {
        if let Some(pcm) = store.get(&self.media.id) {
            return Ok(pcm);
        }
        for (media, speed, pitch) in self.recipe.needs() {
            store.make_variant(&media, speed, pitch)?;
        }
        store.write(&self.media.id, |out| self.recipe.make(store, out))
    }
}

/// Something the user may want to know about what was done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Note {
    /// There was no beat to go by.
    NoBeat,
    /// The tempos are too far apart to play both at once for long.
    FarTempo,
    /// There was no room for the length that was asked for.
    Shorter,
    /// The new song begins after its quiet start.
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A clip that is not in the project.
    Gone,
    /// There is not enough of a song to do anything with.
    TooShort,
    /// The voice has to be told apart from the music first.
    NeedsParts,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Gone => "a clip is gone",
            Self::TooShort => "a clip is too short",
            Self::NeedsParts => "the song has to be split first",
        })
    }
}

impl std::error::Error for Error {}

/// Moments fall on whole samples, so that pieces meet exactly.
fn whole(seconds: f64) -> f64 {
    (seconds * crate::RATE).round() / crate::RATE
}
