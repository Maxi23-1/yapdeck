//! A song that is ready to be mixed.

use crate::{grid::Grid, key::Key, tape::PARTS};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use yapdeck_studio::Pcm;

/// A part of a song that belongs together, such as a chorus.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Seconds.
    pub from: f64,
    pub to: f64,
    /// How much is going on, 0 to 1, compared with the rest of the song.
    pub energy: f32,
    /// Share of it in which somebody sings, if that is known.
    pub voice: f32,
}

pub struct Track {
    pub id: String,
    pub title: String,
    pub pcm: Arc<Pcm>,
    /// Voice, drums, bass and the rest, once they have been told apart. Together they are the song.
    pub stems: OnceLock<[Arc<Pcm>; PARTS]>,
    grid: RwLock<Grid>,
    pub key: Option<Key>,
    /// Brings it to the loudness of all the others.
    pub gain: f32,
    /// Where there is something to hear, in seconds.
    pub start: f64,
    pub end: f64,
    pub sections: Vec<Section>,
    /// How sure it is that the beats are right, 0 to 1.
    pub sure: f32,
}

impl Track {
    pub fn new(id: String, title: String, pcm: Arc<Pcm>, grid: Grid) -> Self {
        Self {
            id,
            title,
            end: pcm.duration(),
            pcm,
            stems: OnceLock::new(),
            grid: RwLock::new(grid),
            key: None,
            gain: 1.0,
            start: 0.0,
            sections: Vec::new(),
            sure: 1.0,
        }
    }

    pub fn grid(&self) -> Grid {
        self.grid.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn set_grid(&self, grid: Grid) {
        *self.grid.write().unwrap_or_else(PoisonError::into_inner) = grid;
    }

    /// The part to save for the big moment: the first strong one that follows a weaker one.
    pub fn best(&self) -> Option<f64> {
        let strong = self.sections.iter().map(|s| s.energy).fold(0.0, f32::max) * 0.86;
        let after_a_rise = self
            .sections
            .windows(2)
            .find(|pair| pair[1].energy >= strong && pair[1].energy > pair[0].energy * 1.12)
            .map(|pair| pair[1].from);
        after_a_rise.or_else(|| {
            let first = self.sections.iter().find(|section| section.energy >= strong)?;
            Some(first.from)
        })
    }

    /// Reads the whole file once, so that the disk is not waited for while it plays.
    pub fn warm(&self) {
        let mut piece = vec![[0.0; 2]; 1 << 16];
        for pcm in std::iter::once(&self.pcm).chain(self.stems.get().into_iter().flatten()) {
            let mut at = 0;
            while at < pcm.frames() {
                pcm.read(at, &mut piece);
                at += piece.len() as i64;
            }
        }
    }
}
