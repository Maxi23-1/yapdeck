//! Decides what sounds when: a template says what kind of moment comes after which, and a search
//! fills it with the phrases of both songs that go together best.

use crate::{
    chance::noise,
    fit::{groove, Harmony},
    plan::Kind,
    study::{db, REST},
    view::View,
};
use std::collections::HashMap;

/// What is under the voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backing {
    Full,
    /// Without the chords, because they clash.
    Bass,
    /// The singer's own chords and bass over the other song's drums.
    Own,
}

/// Four or eight bars to fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub kind: Kind,
    /// Which section it belongs to.
    pub section: usize,
    pub bars: usize,
    pub voice: Option<usize>,
    pub music: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub slot: Slot,
    /// First bar of the voice in its song. Without a meaning if nobody sings.
    pub voice: usize,
    /// First bar of the music in its song.
    pub music: usize,
    pub backing: Backing,
    /// How well it fits, 0 to about 1.
    pub fit: f32,
    pub harmony: f32,
    /// What chance adds, so that every version is another one.
    luck: f32,
}

/// Which way round the songs are used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    /// The singers change places in the middle.
    Swap,
    /// The same one sings all the time.
    OneWay,
}

/// Sections with their length in bars, made to last about as long as is wanted.
pub fn sections(bpm: f64, seconds: f64, final_too: bool, hook_first: bool) -> Vec<(Kind, usize)> {
    use Kind::*;
    let mut parts = vec![
        (Intro, 8),
        (Verse, 16),
        (Build, 8),
        (Drop, 16),
        (Break, 8),
        (Verse, 16),
        (Build, 8),
        (Drop, 16),
        (Final, if final_too { 16 } else { 0 }),
        (Outro, 8),
    ];
    // (place, shorter length), in the order in which they are missed least.
    const SHORTER: [(usize, usize); 17] = [
        (8, 8),
        (0, 4),
        (9, 4),
        (6, 4),
        (4, 4),
        (2, 4),
        (1, 8),
        (5, 8),
        (8, 0),
        (7, 8),
        (6, 0),
        (4, 0),
        (5, 0),
        (3, 8),
        (7, 0),
        (2, 0),
        (1, 4),
    ];
    let long = |parts: &[(Kind, usize)]| {
        parts.iter().map(|part| part.1).sum::<usize>() as f64 * 240.0 / bpm
    };
    for (at, bars) in SHORTER {
        if long(&parts) <= seconds * 1.1 {
            break;
        }
        parts[at].1 = parts[at].1.min(bars);
    }
    for (at, bars) in [(1, 8), (7, 24), (1, 24), (5, 24), (7, 32), (1, 32)] {
        if long(&parts) >= seconds * 0.9 {
            break;
        }
        if parts[at].1 > 0 {
            parts[at].1 = parts[at].1.max(bars);
        }
    }
    if hook_first {
        // The best moment first, as an appetiser.
        parts[0].0 = Tease;
    }
    parts.retain(|part| part.1 > 0);
    parts
}

pub fn slots(sections: &[(Kind, usize)], template: Template, singer: usize) -> Vec<Slot> {
    let other = 1 - singer;
    let middle = sections.iter().position(|part| part.0 == Kind::Break);
    let middle = middle.or_else(|| {
        sections
            .iter()
            .position(|part| part.0 == Kind::Drop)
            .map(|at| at + 1)
    });
    let mut slots = Vec::new();
    for (section, (kind, bars)) in sections.iter().enumerate() {
        let swapped = template == Template::Swap && middle.is_some_and(|middle| section >= middle);
        let (voice, music) = if swapped {
            (other, singer)
        } else {
            (singer, other)
        };
        let (mut left, mut n) = (*bars, 0);
        while left > 0 {
            let turns = *kind == Kind::Final && template == Template::Swap;
            let bars = if turns { 4 } else { left.min(8) };
            let voice = match kind {
                Kind::Intro | Kind::Outro => None,
                // Both singers, one after the other.
                Kind::Final if turns && n % 2 == 1 => Some(other),
                Kind::Final if turns => Some(singer),
                _ => Some(voice),
            };
            let music = if *kind == Kind::Final && turns {
                singer
            } else {
                music
            };
            slots.push(Slot {
                kind: *kind,
                section,
                bars,
                voice,
                music,
            });
            left -= bars;
            n += 1;
        }
    }
    slots
}

pub struct Search<'a> {
    pub views: [&'a View<'a>; 2],
    /// For the voice of each song over the music of the other one.
    pub harmony: [&'a Harmony; 2],
    /// For the voice of each song over its own music.
    pub own: [&'a Harmony; 2],
    pub seed: u64,
    /// 0 to 1.
    pub chaos: f32,
    /// First bars of the drops of earlier versions: singer or not, song, bar.
    pub avoid: &'a [(bool, usize, usize)],
}

type Used = [[u64; 8]; 2];

fn overlap(used: &[u64; 8], from: usize, bars: usize) -> f32 {
    let count =
        (from..from + bars).filter(|bar| bar / 64 < 8 && used[bar / 64] >> (bar % 64) & 1 == 1);
    count.count() as f32 / bars as f32
}

fn mark(used: &mut [u64; 8], from: usize, bars: usize) {
    for bar in (from..from + bars).filter(|bar| bar / 64 < 8) {
        used[bar / 64] |= 1 << (bar % 64);
    }
}

#[derive(Clone)]
struct State {
    cells: Vec<Cell>,
    score: f32,
    voices: Used,
    music: Used,
}

/// Bars that a voice can cover from here.
fn mean(values: &[f32], from: usize, bars: usize) -> f32 {
    let part = &values[from.min(values.len())..(from + bars).min(values.len())];
    part.iter().sum::<f32>() / part.len().max(1) as f32
}

fn share(values: &[bool], from: usize, bars: usize) -> f32 {
    let part = &values[from.min(values.len())..(from + bars).min(values.len())];
    part.iter().filter(|x| **x).count() as f32 / part.len().max(1) as f32
}

impl Search<'_> {
    /// Lowest harmony that is still worth hearing.
    fn gate(&self) -> f32 {
        0.5 - 0.2 * self.chaos
    }

    /// How well the music suits the moment.
    fn music_fit(&self, slot: Slot, at: usize) -> f32 {
        let view = self.views[slot.music];
        let energy = mean(&view.energy, at, slot.bars);
        let drums = share(&view.has_drums, at, slot.bars);
        let bass = share(&view.has_bass, at, slot.bars);
        // The chords matter most where nothing else plays.
        let chords = || {
            let level = |from: usize, bars: usize| {
                let part = &view.bars[from..(from + bars).min(view.len())];
                db(part.iter().map(|bar| bar.loud[REST]).sum::<f32>() / part.len().max(1) as f32)
            };
            (1.0 + (level(at, slot.bars) - level(0, view.len())) / 8.0).clamp(0.0, 1.0)
        };
        let late = at as f32 / view.len() as f32;
        // A song that holds its breath in the middle of a drop leaves a hole.
        let hole = if share(&view.stops, at, slot.bars) > 0.0 {
            0.35
        } else {
            0.0
        };
        match slot.kind {
            Kind::Drop | Kind::Final => 0.5 * energy + 0.3 * drums + 0.2 * bass - hole,
            Kind::Verse => {
                0.4 * (1.0 - (energy - 0.55).abs() * 1.4) + 0.4 * drums + 0.2 * bass - hole
            }
            Kind::Build => 0.5 * drums + 0.3 * energy + 0.2 * chords(),
            Kind::Break | Kind::Tease => 0.8 * chords() + 0.2 * (1.0 - energy),
            Kind::Intro => 0.5 * drums + 0.3 * chords() + 0.2 * (1.0 - late),
            Kind::Outro => 0.6 * drums + 0.2 * chords() + 0.2 * late,
        }
    }

    fn voice_fit(&self, slot: Slot, singer: usize, at: usize) -> f32 {
        let view = self.views[singer];
        let hook = mean(&view.hook, at, slot.bars);
        let energy = mean(&view.energy, at, slot.bars);
        match slot.kind {
            Kind::Drop | Kind::Final | Kind::Tease => hook,
            Kind::Break => 1.0 - 0.6 * energy,
            Kind::Build => 0.6 + 0.2 * energy,
            _ => 1.0 - 0.7 * hook,
        }
    }

    /// Everything that can fill a slot, best first.
    fn options(&self, slot: Slot, number: u64) -> Vec<Cell> {
        let music = self.views[slot.music];
        let phase = |view: &View, at: usize| match view.since[at] % 8 {
            0 => 1.0,
            4 => 0.75,
            2 | 6 => 0.2,
            _ => 0.0,
        };
        let under: Vec<(usize, f32)> = (0..music.len().saturating_sub(slot.bars - 1))
            .filter(|at| music.since[*at] % 4 == 0)
            .map(|at| (at, 0.8 * self.music_fit(slot, at) + 0.2 * phase(music, at)))
            .collect();
        let tau = 0.012 + 0.05 * self.chaos;
        let luck =
            |voice: usize, at: usize| tau * noise(&[self.seed, number, voice as u64, at as u64]);
        let seen = |sings: bool, song: usize, at: usize| {
            let near =
                |x: &&(bool, usize, usize)| x.0 == sings && x.1 == song && x.2.abs_diff(at) < 4;
            if slot.kind == Kind::Drop && self.avoid.iter().any(|x| near(&x)) {
                0.25
            } else {
                0.0
            }
        };

        let mut cells = Vec::new();
        let Some(singer) = slot.voice else {
            cells.extend(under.iter().map(|(at, fit)| Cell {
                slot,
                voice: 0,
                music: *at,
                backing: Backing::Full,
                fit: *fit,
                luck: luck(0, *at),
                harmony: 1.0,
            }));
            cells.sort_by(|a, b| (b.fit + b.luck).total_cmp(&(a.fit + a.luck)));
            return cells;
        };
        // Better no voice for a while than one that is cut off in the middle of a word.
        let mut alone: Vec<&(usize, f32)> = under.iter().collect();
        alone.sort_by(|a, b| b.1.total_cmp(&a.1));
        cells.extend(alone.into_iter().take(12).map(|(at, fit)| Cell {
            slot: Slot {
                voice: None,
                ..slot
            },
            voice: 0,
            music: *at,
            backing: Backing::Full,
            fit: fit - 0.6,
            harmony: 1.0,
            luck: 0.0,
        }));
        let voice = self.views[singer];
        for at in 0..voice.len().saturating_sub(slot.bars - 1) {
            let sung = if voice.details.sings {
                let sum: f32 = voice.bars[at..at + slot.bars]
                    .iter()
                    .map(|bar| bar.sung)
                    .sum();
                sum / slot.bars as f32
            } else {
                0.6
            };
            let good_start = phase(voice, at);
            if sung < 0.3 || good_start <= 0.0 {
                continue;
            }
            let over = 0.75 * self.voice_fit(slot, singer, at)
                + 0.1 * (sung / 0.6).min(1.0)
                + 0.15 * good_start
                - seen(true, singer, at);
            for (from, under) in &under {
                let fit = 0.5 * over + 0.5 * under - seen(false, slot.music, *from);
                let groove = groove(voice, at, music, *from, slot.bars);
                let harmony = if singer == slot.music {
                    self.own[singer]
                } else {
                    self.harmony[singer]
                };
                let harmony = harmony.score(at, *from, slot.bars);
                // Its own chords fit by nature, but that says nothing about these two songs.
                let own = self.own[singer].score(at, at, slot.bars).min(0.75);
                let modes = [
                    (Backing::Full, harmony, 0.0),
                    (Backing::Bass, 0.5 + 0.4 * harmony, 0.16),
                    (
                        Backing::Own,
                        own.max(0.5),
                        // A melody without words brings its bass along: that always fits.
                        if slot.kind == Kind::Break || !voice.details.sings {
                            0.03
                        } else {
                            0.12
                        },
                    ),
                ];
                for (backing, harmony, price) in modes {
                    let chords = matches!(slot.kind, Kind::Break | Kind::Tease);
                    let possible = match backing {
                        Backing::Full => true,
                        Backing::Bass => !chords && voice.details.sings,
                        Backing::Own => singer != slot.music,
                    };
                    if !possible {
                        continue;
                    }
                    let short = (self.gate() - harmony).max(0.0);
                    let bad = if short > 0.0 { 0.06 + 2.0 * short } else { 0.0 };
                    // Beyond a point nobody hears that it is even better.
                    let fit =
                        0.52 * harmony.min(0.8) / 0.8 + 0.36 * fit + 0.12 * groove - price - bad;
                    cells.push(Cell {
                        slot,
                        voice: at,
                        music: *from,
                        backing,
                        fit,
                        harmony,
                        luck: luck(at, *from),
                    });
                }
            }
        }
        cells.sort_by(|a, b| (b.fit + b.luck).total_cmp(&(a.fit + a.luck)));
        cells
    }

    /// What it costs or brings to play `next` after `last`. `None` if it would cut a word.
    fn step(&self, state: &State, next: &Cell) -> Option<f32> {
        let mut score = 0.0;
        let last = state.cells.last();
        let sung = last.and_then(|last| {
            last.slot
                .voice
                .map(|song| (song, last.voice + last.slot.bars))
        });
        let goes_on = next
            .slot
            .voice
            .is_some_and(|song| sung == Some((song, next.voice)));
        if goes_on {
            score += 0.07;
        } else {
            // Beats that whoever stops sings into this one, and that whoever starts comes early.
            let mut late = -4.0;
            if let Some((song, bar)) = sung {
                late = self.views[song].exits[bar]?.over;
            }
            if let Some(song) = next.slot.voice {
                let entry = self.views[song].entries[next.voice]?;
                if late + entry.over > -0.2 || entry.over < -6.0 {
                    return None;
                }
                score += 0.05 * (entry.clean - 1.0);
            }
        }
        if let Some(song) = next.slot.voice {
            let again = overlap(&state.voices[song], next.voice, next.slot.bars);
            score -= again
                * match next.slot.kind {
                    Kind::Final => 0.05,
                    Kind::Drop => 0.22,
                    _ => 0.45,
                };
            let before = state
                .cells
                .iter()
                .rev()
                .find(|cell| cell.slot.voice == Some(song));
            let back = before.is_some_and(|cell| next.voice < cell.voice);
            if back && !matches!(next.slot.kind, Kind::Drop | Kind::Final) {
                score -= 0.03;
            }
        }

        let song = next.slot.music;
        let same = last.filter(|last| last.slot.music == song);
        match same {
            Some(last) if last.music + last.slot.bars == next.music => score += 0.07,
            Some(last) => {
                // Hardly heard into a section that is meant to be new.
                let view = self.views[song];
                let level = |bar: usize| view.energy[bar.min(view.len() - 1)];
                let jump = (level(last.music + last.slot.bars - 1) - level(next.music)).abs();
                let new = last.slot.section != next.slot.section;
                score -= if new { 0.0 } else { 0.05 + 0.1 * jump };
            }
            None => {}
        }
        score -= 0.12 * overlap(&state.music[song], next.music, next.slot.bars);
        if last.is_some_and(|last| {
            last.slot.section == next.slot.section && last.backing != next.backing
        }) {
            score -= 0.06;
        }
        Some(score)
    }

    /// The best way to fill the slots that it finds, and how good it is.
    pub fn fill(&self, slots: &[Slot]) -> Option<(Vec<Cell>, f32)> {
        const WIDTH: usize = 40;
        const BEST: usize = 60;
        let weight = |slot: Slot| {
            slot.bars as f32
                * match slot.kind {
                    Kind::Drop => 1.5,
                    Kind::Verse | Kind::Final => 1.0,
                    _ => 0.6,
                }
        };
        let mut options: HashMap<(Kind, usize, Option<usize>, usize), Vec<Cell>> = HashMap::new();
        let mut states = vec![State {
            cells: Vec::new(),
            score: 0.0,
            voices: Default::default(),
            music: Default::default(),
        }];
        for (number, slot) in slots.iter().enumerate() {
            let kind = (slot.kind, slot.bars, slot.voice, slot.music);
            let cells = options
                .entry(kind)
                .or_insert_with(|| self.options(*slot, number as u64));
            let mut next: Vec<(usize, Cell, f32)> = Vec::new();
            for (n, state) in states.iter().enumerate() {
                let last = state.cells.last();
                let goes_on = |cell: &Cell| {
                    last.is_some_and(|last| {
                        let end = |from: usize| from + last.slot.bars;
                        cell.slot.voice.is_some()
                            && last.slot.voice == cell.slot.voice
                            && end(last.voice) == cell.voice
                            || last.slot.music == slot.music && end(last.music) == cell.music
                    })
                };
                let mut taken = 0;
                for cell in cells.iter() {
                    let near = goes_on(cell);
                    if taken >= BEST && !near {
                        continue;
                    }
                    let Some(step) = self.step(state, cell) else {
                        continue;
                    };
                    taken += usize::from(!near);
                    let cell = Cell {
                        slot: Slot {
                            voice: cell.slot.voice,
                            ..*slot
                        },
                        ..*cell
                    };
                    next.push((
                        n,
                        cell,
                        state.score + (cell.fit + cell.luck + step) * weight(*slot),
                    ));
                }
            }
            next.sort_by(|a, b| b.2.total_cmp(&a.2));
            let mut kept: Vec<State> = Vec::new();
            for (n, cell, score) in next {
                // Those that only differ in how they got here do not all have to live on.
                let same = |state: &&State| {
                    state.cells.last().is_some_and(|x| {
                        (x.voice, x.music, x.backing) == (cell.voice, cell.music, cell.backing)
                    })
                };
                if kept.iter().filter(same).count() >= 3 {
                    continue;
                }
                let mut state = states[n].clone();
                state.score = score;
                if let Some(song) = cell.slot.voice {
                    mark(&mut state.voices[song], cell.voice, slot.bars);
                }
                mark(&mut state.music[slot.music], cell.music, slot.bars);
                state.cells.push(cell);
                kept.push(state);
                if kept.len() == WIDTH {
                    break;
                }
            }
            states = kept;
        }
        // The last voice has to be able to stop.
        let total: f32 = slots.iter().map(|slot| weight(*slot)).sum();
        let ends = |state: &State| {
            state.cells.last().is_some_and(|cell| {
                cell.slot.voice.is_none_or(|song| {
                    self.views[song].exits[cell.voice + cell.slot.bars].is_some()
                })
            })
        };
        let best = states.into_iter().find(ends)?;
        Some((best.cells, best.score / total))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mashups_last_as_long_as_wanted() {
        for bpm in [70.0, 90.0, 110.0, 128.0, 150.0, 174.0] {
            for wanted in [60.0, 120.0, 195.0] {
                let parts = sections(bpm, wanted, true, false);
                let bars: usize = parts.iter().map(|part| part.1).sum();
                let seconds = bars as f64 * 240.0 / bpm;
                assert!(
                    (wanted * 0.6..wanted * 1.4).contains(&seconds),
                    "{bpm} {wanted}: {seconds}"
                );
                assert!(parts.iter().all(|part| part.1 % 4 == 0));
            }
        }
    }

    #[test]
    fn the_singers_change_places() {
        let parts = sections(120.0, 195.0, true, false);
        let slots = slots(&parts, Template::Swap, 1);
        let singers = |kind| -> Vec<_> {
            slots
                .iter()
                .filter(|s| s.kind == kind)
                .map(|s| s.voice)
                .collect()
        };
        assert_eq!(singers(Kind::Intro)[0], None);
        assert_eq!(
            (singers(Kind::Drop)[0], singers(Kind::Drop).pop().unwrap()),
            (Some(1), Some(0))
        );
        assert!(slots
            .iter()
            .all(|slot| slot.kind == Kind::Final || slot.voice != Some(slot.music)));
    }
}
