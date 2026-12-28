//! A song that is ready to be mixed.

use crate::{
    grid::{Grid, BAR},
    study::{Study, BASS, DRUMS, VOICE, WHOLE},
    tape::PARTS,
};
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
    /// Without its parts, and with them.
    studies: [OnceLock<Study>; 2],
}

/// A stretch in which a song is as strong as it gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct High {
    pub from: f64,
    pub to: f64,
    pub energy: f32,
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
            studies: Default::default(),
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

    /// Below this a part is not one of the strong ones.
    pub fn strong(&self) -> f32 {
        self.sections.iter().map(|s| s.energy).fold(0.0, f32::max) * 0.86
    }

    /// The part to save for the big moment: a strong one, better if it follows a weaker one, and
    /// better early than late.
    pub fn best(&self) -> Option<f64> {
        let strong = self.strong();
        if strong <= 0.0 {
            return None;
        }
        let score = |(n, part): (usize, &Section)| {
            let before = n.checked_sub(1).map_or(part, |n| &self.sections[n]);
            let rise = (part.energy - before.energy).max(0.0);
            let label = if part.label == Label::Peak { 0.1 } else { 0.0 };
            let late = (part.from / self.end.max(1.0)) as f32;
            part.energy + rise * 0.4 + label - late * 0.25
        };
        let parts = self.sections.iter().enumerate();
        parts
            .filter(|(_, part)| part.energy >= strong && part.to - part.from > 6.0)
            .max_by(|a, b| score(*a).total_cmp(&score(*b)))
            .map(|(_, part)| part.from)
    }

    /// Strong parts, with those that follow each other taken together.
    pub fn highs(&self) -> impl Iterator<Item = High> + '_ {
        let strong = self.strong();
        let parts = &self.sections;
        (0..parts.len()).filter_map(move |n| {
            let first = parts[n];
            let goes_on = n > 0 && parts[n - 1].energy >= strong;
            if first.energy < strong || strong <= 0.0 || goes_on {
                return None;
            }
            let run = parts[n..].iter().take_while(|part| part.energy >= strong);
            let to = run.last()?.to;
            Some(High {
                from: first.from,
                to,
                energy: first.energy,
            })
        })
    }

    pub fn section_at(&self, seconds: f64) -> Option<&Section> {
        let mut parts = self.sections.iter();
        parts.find(|part| part.to > seconds + 0.05)
    }

    /// Share of singing that was heard around a moment, by ear.
    pub fn sung_at(&self, seconds: f64) -> f32 {
        self.section_at(seconds).map_or(0.0, |part| part.voice)
    }

    /// How much is sung between two moments, 0 to 1.
    pub fn sung(&self, from: f64, to: f64) -> f32 {
        match self.studies[1].get() {
            Some(study) => study.presence(VOICE, from, to),
            None => self.sung_at((from + to) / 2.0),
        }
    }

    /// Best known about its parts, if there was time to find out.
    pub fn study(&self) -> Option<&Study> {
        self.studies[1].get().or(self.studies[0].get())
    }

    /// Where the song gets going: the first loud phrase with drums or bass, or at least one that
    /// is not quiet any more if that takes too long. Not later than its best part, and None if nothing is
    /// known.
    pub fn groove(&self, grid: &Grid, first: f64) -> Option<f64> {
        const PHRASE: f64 = 8.0;
        const MOST: f64 = 48.0;
        let study = self.study()?;
        let begin = grid.beat_at(first);
        let limit = self.best().unwrap_or(self.end).min(first + MOST);
        let line = |n: u32| grid.time_of(begin + f64::from(n) * PHRASE);
        let has =
            |n: u32, part: usize, least: f32| study.presence(part, line(n), line(n + 1)) > least;
        let phrases = || (0..32).take_while(|n| line(*n) <= limit + 0.1);
        let goes = |n: &u32| has(*n, WHOLE, 0.6) && (has(*n, BASS, 0.45) || has(*n, DRUMS, 0.45));
        let found = phrases().find(goes);
        found
            .or_else(|| phrases().find(|n| has(*n, WHOLE, 0.4)))
            .map(line)
    }

    /// The `beats` beats in which most is sung, as the beat they begin on.
    pub fn hook(&self, grid: &Grid, beats: f64) -> Option<f64> {
        let last = ((grid.beat_at(self.end) - beats) / BAR).floor() as i64;
        let sung = |bar: i64| {
            let from = bar as f64 * BAR;
            self.sung(grid.time_of(from), grid.time_of(from + beats))
        };
        let best = (0..=last).max_by(|a, b| sung(*a).total_cmp(&sung(*b)))?;
        (sung(best) > 0.5).then_some(best as f64 * BAR)
    }

    /// Slow: reads the whole file once, so that the disk is not waited for while it plays, and
    /// finds out what the parts do. Once more when the parts have been told apart.
    pub fn warm(&self) {
        let split = usize::from(self.stems.get().is_some());
        self.studies[split].get_or_init(|| Study::of(self));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yapdeck_studio::Store;

    fn track(parts: &[(f64, f32)]) -> Track {
        let folder = std::env::temp_dir().join(format!("yapdeck-track-{}", std::process::id()));
        let store = Store::new(folder).unwrap();
        let pcm = store.write("empty", |writer| writer.push(&[[0.0; 2]; 8]));
        let mut track = Track::new(
            "a".into(),
            "a".into(),
            pcm.unwrap(),
            Grid::new(&[], 0, 120.0),
        );
        let mut from = 0.0;
        for &(length, energy) in parts {
            track.sections.push(Section {
                from,
                to: from + length,
                energy,
                ..Section::default()
            });
            from += length;
        }
        track.end = from;
        track
    }

    #[test]
    fn the_best_part_is_the_one_everybody_waits_for() {
        // The loud start is not it, and of two equal ones it is the first.
        let song = track(&[
            (15.0, 0.6),
            (15.0, 0.88),
            (15.0, 0.6),
            (30.0, 1.0),
            (15.0, 0.4),
            (30.0, 1.0),
        ]);
        assert_eq!(song.best(), Some(45.0));
        let highs: Vec<_> = song.highs().map(|high| (high.from, high.to)).collect();
        assert_eq!(highs, [(15.0, 30.0), (45.0, 75.0), (90.0, 120.0)]);
        assert_eq!(track(&[]).best(), None);
    }
}
