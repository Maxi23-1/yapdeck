//! A song that is ready to be mixed.

use crate::{grid::Grid, tape::PARTS};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use yapdeck_beat::{Key, Label, Section, Song};
use yapdeck_studio::Pcm;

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

/// What all songs are brought to, in LUFS. Leaves room for two of them at once.
const LOUDNESS: f32 = -14.0;

impl Track {
    pub fn from_song(id: String, title: String, pcm: Arc<Pcm>, song: &Song) -> Self {
        let grid = Grid::new(&song.beats, song.downbeat, song.bpm);
        let gain = 10f32.powf((LOUDNESS - song.loudness).clamp(-15.0, 12.0) / 20.0);
        Self {
            key: song.key.filter(|_| song.key_sure > 0.2),
            gain: if song.loudness < 0.0 { gain } else { 1.0 },
            start: song.start,
            end: song.end,
            sections: song.sections.clone(),
            sure: song.sure,
            ..Self::new(id, title, pcm, grid)
        }
    }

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
        self.grid
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn set_grid(&self, grid: Grid) {
        *self.grid.write().unwrap_or_else(PoisonError::into_inner) = grid;
    }

    /// The part to save for the big moment: the first strong one that follows a weaker one.
    pub fn best(&self) -> Option<f64> {
        let peaks = |part: &Section| part.label == Label::Peak;
        let labelled = self
            .sections
            .windows(2)
            .find(|pair| !peaks(&pair[0]) && peaks(&pair[1]));
        if let Some(pair) = labelled {
            return Some(pair[1].from);
        }
        let strong = self.sections.iter().map(|s| s.energy).fold(0.0, f32::max) * 0.86;
        let after_a_rise = self
            .sections
            .windows(2)
            .find(|pair| pair[1].energy >= strong && pair[1].energy > pair[0].energy * 1.12)
            .map(|pair| pair[1].from);
        after_a_rise.or_else(|| {
            let first = self
                .sections
                .iter()
                .find(|section| section.energy >= strong)?;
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
