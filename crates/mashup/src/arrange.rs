//! Fills the sections of a mashup: a search finds the phrases of all songs that go together best.

use crate::{
    cast::{Cast, Stage},
    chance::noise,
    fit::{clash, groove, turned, Harmony},
    lanes::has_drums,
    plan::Kind,
    shape::QUIET,
    study::{db, BASS, DRUMS, REST},
    view::{Bars, View, GEM},
    MOST_SONGS,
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

/// A few bars to fill. Who sings and who plays are places in [`Stage::players`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub kind: Kind,
    /// Which section it belongs to.
    pub section: usize,
    pub bars: usize,
    /// Bars of the section before it, and from its beginning to the end of the section.
    pub done: usize,
    pub left: usize,
    /// Which tempo it has.
    pub act: usize,
    pub voice: Option<usize>,
    pub music: usize,
    pub drums: usize,
    /// Whose drums it gets if nobody sings and the music would be all alone.
    pub spare: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub slot: Slot,
    /// First bar of the voice in its song. Without a meaning if nobody sings.
    pub voice: usize,
    /// First bar of the music in its song.
    pub music: usize,
    /// First bar of the drums in theirs.
    pub drums: usize,
    pub backing: Backing,
    /// Whether the bass comes along with the drums, because the music has none there.
    pub lent: bool,
    /// How well it fits, 0 to about 1.
    pub fit: f32,
    pub harmony: f32,
    /// What chance adds, so that every version is another one.
    luck: f32,
}

/// Which player and bar a part of the music comes from in a cell, if it plays.
pub fn source(stage: &Stage, cell: &Cell, part: usize) -> Option<(usize, usize)> {
    let slot = &cell.slot;
    if !has_drums(slot.kind) && part != REST {
        return None;
    }
    // The melody that takes the place of a voice needs the room.
    let instrumental = slot
        .voice
        .is_some_and(|voice| !stage.players[voice].view.sings);
    match (cell.backing, part) {
        (_, DRUMS) => Some((slot.drums, cell.drums)),
        (Backing::Full, BASS) if cell.lent => Some((slot.drums, cell.drums)),
        // It plays on its own, with everything it has.
        (Backing::Full, REST) if instrumental && slot.voice == Some(slot.music) => None,
        (backing, REST) if instrumental && (has_drums(slot.kind) || backing == Backing::Own) => {
            None
        }
        (Backing::Own, _) => slot.voice.map(|voice| (voice, cell.voice)),
        (Backing::Bass, REST) => None,
        _ => Some((slot.music, cell.music)),
    }
}

/// Whether a song goes on from one cell into its own drop in the next one.
pub fn is_own_drop(stage: &Stage, last: &Cell, next: &Cell) -> bool {
    let view = &stage.players[next.slot.music].view;
    last.slot.kind == Kind::Build
        && next.slot.kind == Kind::Drop
        && next.slot.done == 0
        && last.slot.music == next.slot.music
        && last.music + last.slot.bars == next.music
        && [last, next]
            .iter()
            .all(|cell| cell.backing == Backing::Full)
        && view.lands[next.music] > LANDS
}

/// How much is heard of each song in a cell, 1 for all the music of a song.
pub fn weights(stage: &Stage, cell: &Cell) -> [f32; MOST_SONGS] {
    /// What a voice is worth, which is always put in front of the music.
    const SUNG: f32 = 0.8;
    let mut weights = [0.0; MOST_SONGS];
    let bars = cell.slot.bars;
    for part in [DRUMS, BASS, REST] {
        if let Some((player, bar)) = source(stage, cell, part) {
            let player = &stage.players[player];
            if player.view.there(part, bar, bars) > 0.2 {
                weights[player.song] += player.view.weight(part, bar, bars);
            }
        }
    }
    if let Some(voice) = cell.slot.voice {
        let player = &stage.players[voice];
        let part = player.view.lead();
        weights[player.song] += SUNG * player.view.there(part, cell.voice, bars);
    }
    weights
}

/// Whether at least two songs can be made out in a cell.
fn is_mixed(stage: &Stage, cell: &Cell) -> bool {
    /// Share of everything that a song needs to be noticed.
    const LEAST: f32 = 0.1;
    let weights = weights(stage, cell);
    let all: f32 = weights.iter().sum();
    weights.iter().filter(|x| **x > LEAST * all).count() > 1
}

/// A bar that a drop was made of: whether it is the voice, its song and its place there.
pub type Moment = (bool, usize, usize);

pub struct Search<'a> {
    pub stage: &'a Stage<'a>,
    pub cast: &'a Cast,
    pub seed: u64,
    /// 0 to 1.
    pub chaos: f32,
    /// 0 to 1.
    pub energy: f32,
    /// No song is ever alone.
    pub woven: bool,
    /// Whether every few bars have to be made of two songs at least.
    pub mixed: bool,
    /// Whether somebody else may give the beat.
    pub lends: bool,
    /// What the drops of earlier versions began with.
    pub avoid: &'a [Moment],
    /// Voice and music that did not sound good together after all: player and bar of each.
    pub banned: &'a [[usize; 4]],
    /// Whether it begins the way that a song itself does.
    pub opens: bool,
    /// Whether there is more than one singer to choose from.
    pub several: bool,
    /// Bars after which another voice is welcome.
    pub turn: usize,
}

/// How many ways to go with the same words come before all others.
const EACH: usize = 4;
/// From here on nobody would say that a sentence was cut off.
pub const CLEAN: f32 = 0.3;
/// How much a song has to land by itself for its own drop to be worth keeping.
pub const LANDS: f32 = 0.35;

/// Which bars of each player were heard already.
type Used = Vec<Bars>;

fn is_in(used: &Bars, bar: usize) -> bool {
    bar / 64 < 8 && used[bar / 64] >> (bar % 64) & 1 == 1
}

fn overlap(used: &Bars, from: usize, bars: usize) -> f32 {
    let count = (from..from + bars).filter(|bar| is_in(used, *bar));
    count.count() as f32 / bars as f32
}

fn mark(used: &mut Bars, more: &Bars) {
    used.iter_mut().zip(more).for_each(|(used, x)| *used |= x);
}

#[derive(Clone)]
struct State {
    cells: Vec<Cell>,
    score: f32,
    /// With everything that sounds just like it.
    voices: Used,
    music: Used,
    /// For how many bars each bar of each voice was heard already, itself or another take of it.
    sung: Vec<Vec<u8>>,
    /// Who sang last, and for how many bars without giving way to another one.
    singer: Option<usize>,
    held: usize,
    /// Seconds since anybody sang.
    quiet: f64,
}

/// What a slot asks for, as far as it matters for what can fill it.
type Role = (Kind, usize, Option<usize>, usize, usize, usize, bool);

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
    fn view(&self, player: usize) -> &View<'_> {
        &self.stage.players[player].view
    }

    fn harmony(&self, voice: usize, music: usize) -> Option<&Harmony> {
        let shift = |player: usize| self.cast.shifts[self.stage.players[player].song];
        let by = if voice == music {
            0
        } else {
            shift(voice) - shift(music)
        };
        self.stage.harmony(voice, music, by)
    }

    /// Lowest harmony that is still worth hearing.
    fn gate(&self) -> f32 {
        0.5 - 0.2 * self.chaos
    }

    /// How well the music suits the moment.
    fn music_fit(&self, slot: Slot, at: usize) -> f32 {
        let view = self.view(slot.music);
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
        // A build-up that leads into a drop of the song itself does half of the work.
        let leads_in = view.lands.get(at + slot.left).copied().unwrap_or(0.0);
        let lands = if slot.done == 0 { view.lands[at] } else { 0.0 };
        // How strong the calmer parts are is a matter of taste.
        let middle = 0.35 + 0.4 * self.energy;
        let steady = 1.0 - (energy - middle).abs() * 1.4;
        let hook = mean(&view.hook, at, slot.bars);
        // Two melodies at once are one too many.
        let busy = if slot.voice.is_some() {
            0.18 * (mean(&view.busy, at, slot.bars) - 0.5)
        } else {
            0.0
        };
        let fit = match slot.kind {
            // Without a voice, the music has to be the best that the song has.
            Kind::Drop if slot.voice.is_none() => {
                0.4 * energy + 0.25 * hook + 0.15 * drums + 0.1 * bass + 0.2 * lands
            }
            Kind::Drop | Kind::Final => 0.45 * energy + 0.25 * drums + 0.2 * bass + 0.2 * lands,
            Kind::Chorus => 0.3 * energy + 0.25 * steady + 0.25 * drums + 0.2 * bass,
            Kind::Verse | Kind::Duel | Kind::Switch => 0.4 * steady + 0.4 * drums + 0.2 * bass,
            Kind::Build => 0.35 * drums + 0.25 * energy + 0.2 * chords() + 0.3 * leads_in,
            Kind::Break | Kind::Tease => 0.8 * chords() + 0.2 * (1.0 - energy),
            Kind::Intro => 0.5 * drums + 0.3 * chords() + 0.2 * (1.0 - late),
            Kind::Outro => 0.6 * drums + 0.2 * chords() + 0.2 * late,
        };
        // Whoever was chosen for the music has to be heard.
        let empty = if self.mixed {
            let tones = [BASS, REST].map(|part| view.there(part, at, slot.bars));
            0.4 * (0.5 - tones[0].max(tones[1])).max(0.0)
        } else {
            0.0
        };
        fit - busy - empty
    }

    /// What nothing else can make up for: holes, and big moments without their drums.
    fn flaw(&self, slot: Slot, at: usize) -> f32 {
        let view = self.view(slot.music);
        let is_big = matches!(slot.kind, Kind::Drop | Kind::Final | Kind::Chorus);
        // A song may hold its breath right before something new, but not in the middle.
        let all = [DRUMS, BASS, REST];
        let hole = match slot.kind {
            // Before anything else was heard, silence only sounds like a mistake.
            Kind::Intro if slot.done < 4 => 0.6 * (view.gaps(&all, at, slot.bars) - 0.1).max(0.0),
            Kind::Break | Kind::Tease => 0.5 * (view.gaps(&[REST], at, slot.bars) - 0.1).max(0.0),
            _ if share(&view.stops, at, slot.bars - 1) == 0.0 => 0.0,
            // How a song begins and ends is its own business.
            Kind::Intro | Kind::Outro => 0.0,
            Kind::Build => 0.15,
            _ => 0.25,
        };
        if !is_big {
            return hole;
        }
        let drums = if slot.drums == slot.music {
            share(&view.has_drums, at, slot.bars)
        } else {
            1.0
        };
        let bass = share(&view.has_bass, at, slot.bars);
        hole + 0.4 * (0.95 - drums).max(0.0) + 0.15 * (0.9 - bass).max(0.0)
    }

    fn voice_fit(&self, slot: Slot, singer: usize, at: usize) -> f32 {
        let view = self.view(singer);
        let hook = mean(&view.hook, at, slot.bars);
        let energy = mean(&view.energy, at, slot.bars);
        match slot.kind {
            Kind::Drop | Kind::Chorus | Kind::Final | Kind::Tease => hook,
            Kind::Duel => 0.6 + 0.4 * hook,
            Kind::Switch => 0.7,
            Kind::Break => 1.0 - 0.6 * energy,
            Kind::Build => 0.6 + 0.2 * energy,
            _ => 1.0 - 0.7 * hook,
        }
    }

    /// Everything that can fill a slot, best first.
    fn options(&self, slot: Slot, number: u64) -> Vec<Cell> {
        let music = self.view(slot.music);
        let phase = |view: &View, at: usize| match view.since[at] % 8 {
            0 => 1.0,
            4 => 0.75,
            2 | 6 => 0.2,
            _ => 0.0,
        };
        let last = music.len().saturating_sub(slot.bars - 1);
        // A song that ends does it with its own last bars, and one that begins with its first ones.
        let edge = match slot.kind {
            // Unless there is hardly anything left of it by then: nobody is let down at the end.
            Kind::Outro => {
                let from = music.ends.checked_sub(slot.left + slot.done);
                let is_there =
                    |from: &usize| mean(&music.energy, *from, slot.left + slot.done) > 0.3;
                from.filter(is_there).map(|from| from + slot.done)
            }
            Kind::Intro if self.opens && slot.section == 0 => {
                let is_whole = music.gaps(&[DRUMS, BASS, REST], music.begins, 4) < 0.25;
                is_whole.then_some(music.begins + slot.done)
            }
            _ => None,
        };
        let edge = edge.filter(|at| *at < last);
        let under: Vec<(usize, f32, f32)> = (0..last)
            .filter(|at| match edge {
                Some(edge) => *at == edge,
                None => music.since[*at] % 4 == 0,
            })
            .map(|at| {
                let fit = 0.8 * self.music_fit(slot, at) + 0.2 * phase(music, at);
                (at, fit, self.flaw(slot, at))
            })
            .collect();
        let tau = 0.012 + 0.05 * self.chaos;
        let luck =
            |voice: usize, at: usize| tau * noise(&[self.seed, number, voice as u64, at as u64]);
        let seen = |sings: bool, player: usize, at: usize| {
            let song = self.stage.players[player].song;
            let near = |x: &&Moment| x.0 == sings && x.1 == song && x.2.abs_diff(at) < 4;
            if slot.kind == Kind::Drop && self.avoid.iter().any(|x| near(&x)) {
                0.25
            } else {
                0.0
            }
        };

        let mut cells = Vec::new();
        let Some(singer) = slot.voice else {
            cells.extend(under.iter().map(|(at, fit, flaw)| Cell {
                slot,
                voice: 0,
                music: *at,
                drums: *at,
                backing: Backing::Full,
                lent: false,
                fit: fit - flaw,
                luck: luck(0, *at),
                harmony: 1.0,
            }));
            cells.sort_by(|a, b| (b.fit + b.luck).total_cmp(&(a.fit + a.luck)));
            return cells;
        };
        // Better no voice for a while than one that is cut off in the middle of a word. Many songs
        // end without one.
        let missed = if slot.kind == Kind::Outro { 0.12 } else { 0.6 };
        let mut alone: Vec<&(usize, f32, f32)> = under.iter().collect();
        alone.sort_by(|a, b| (b.1 - b.2).total_cmp(&(a.1 - a.2)));
        cells.extend(alone.into_iter().take(12).map(|(at, fit, flaw)| Cell {
            slot: Slot {
                voice: None,
                ..slot
            },
            voice: 0,
            music: *at,
            drums: *at,
            backing: Backing::Full,
            lent: false,
            fit: fit - flaw - missed,
            harmony: 1.0,
            luck: 0.0,
        }));
        let voice = self.view(singer);
        let over = self.harmony(singer, slot.music);
        let alone_too = self.harmony(singer, singer);
        // The last words of a song belong to the end.
        let farewell = voice.last_word().filter(|_| slot.kind == Kind::Outro);
        for at in 0..voice.len().saturating_sub(slot.bars - 1) {
            let sung = if voice.sings {
                let sum: f32 = voice.bars[at..at + slot.bars]
                    .iter()
                    .map(|bar| bar.sung)
                    .sum();
                sum / slot.bars as f32
            } else {
                0.6
            };
            let good_start = match farewell {
                Some(end) if at + slot.left == end => 1.0,
                Some(end) if at + slot.left == end + 4 => 0.8,
                Some(_) => 0.0,
                None => phase(voice, at),
            };
            if sung < 0.3 || good_start <= 0.0 {
                continue;
            }
            // Its own chords fit by nature, but that says nothing about these two songs.
            let own = alone_too.map_or(0.5, |own| own.score(at, at, slot.bars).min(0.75));
            let suits = 0.75 * self.voice_fit(slot, singer, at)
                + 0.1 * (sung / 0.6).min(1.0)
                + 0.15 * good_start
                - seen(true, singer, at);
            for (from, under, flaw) in &under {
                let fit = 0.5 * suits + 0.5 * under - seen(false, slot.music, *from);
                let groove = groove(voice, at, music, *from, slot.bars);
                if self.banned.contains(&[singer, at, slot.music, *from]) {
                    continue;
                }
                let harmony = over.map_or(0.5, |over| over.score(at, *from, slot.bars));
                let modes = [
                    (Backing::Full, harmony, 0.0),
                    (Backing::Bass, 0.5 + 0.4 * harmony, 0.16),
                    (
                        Backing::Own,
                        own.max(0.5),
                        // A melody without words brings its bass along: that always fits.
                        if slot.kind == Kind::Break || !voice.sings || self.woven {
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
                        Backing::Bass => {
                            let bass = music.there(BASS, *from, slot.bars);
                            !chords && voice.sings && (bass > 0.4 || !self.mixed)
                        }
                        // Something of another song has to stay.
                        Backing::Own if self.mixed => {
                            let drums = slot.drums != slot.music
                                || music.there(DRUMS, *from, slot.bars) > 0.7;
                            singer != slot.music && singer != slot.drums && !chords && drums
                        }
                        Backing::Own => singer != slot.music,
                    };
                    if !possible {
                        continue;
                    }
                    let short = (self.gate() - harmony).max(0.0);
                    let bad = if short > 0.0 { 0.06 + 2.0 * short } else { 0.0 };
                    // A song as it is needs no matching.
                    let as_it_is = if singer == slot.music && at == *from {
                        0.2
                    } else {
                        0.0
                    };
                    // Beyond a point nobody hears that it is even better.
                    let fit = 0.52 * harmony.min(0.8) / 0.8 + 0.36 * fit + 0.12 * groove + as_it_is
                        - price
                        - bad
                        - flaw;
                    cells.push(Cell {
                        slot,
                        voice: at,
                        music: *from,
                        drums: *from,
                        backing,
                        lent: false,
                        fit,
                        harmony,
                        luck: luck(at, *from),
                    });
                }
            }
        }
        cells.sort_by(|a, b| (b.fit + b.luck).total_cmp(&(a.fit + a.luck)));
        // Not all of them may be the same words over other chords, or there is nothing to choose
        // from once those were sung.
        let mut many: HashMap<(Option<usize>, usize), usize> = HashMap::new();
        let (mut first, rest): (Vec<Cell>, Vec<Cell>) = cells.into_iter().partition(|cell| {
            let count = many.entry((cell.slot.voice, cell.voice)).or_default();
            *count += 1;
            *count <= EACH
        });
        first.extend(rest);
        first
    }

    /// How much of the best moments of a song a stretch of it has, by what they are worth.
    fn gems(&self, player: usize, sung: bool, from: usize, bars: usize, used: &Bars) -> f32 {
        let gems = self.view(player).gems.iter().filter(|gem| gem.sung == sung);
        let worth = gems.map(|gem| {
            let is_in = |bar: &usize| (gem.bar..gem.bar + GEM).contains(bar);
            let inside = (from..from + bars).filter(is_in);
            let new = inside.filter(|bar| overlap(used, *bar, 1) == 0.0).count();
            gem.worth * new as f32 / bars as f32
        });
        worth.sum()
    }

    /// What it costs or brings to play `next` after `last`. `None` if two would sing at once.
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
            score += 0.1;
        }
        // Even the best singer has to give way at some point.
        if goes_on || self.several && next.slot.voice.is_some_and(|x| state.singer == Some(x)) {
            let long = (state.held + next.slot.bars) as f32 / (self.turn * 2) as f32;
            score -= 0.35 * (long - 1.0).max(0.0) + 0.4 * (long - 2.0).max(0.0);
        }
        if !goes_on {
            // Beats that whoever stops sings into this one, and that whoever starts comes early.
            let mut late = -4.0;
            if let Some((song, bar)) = sung {
                let exit = self.view(song).exits[bar]?;
                late = exit.over;
                // Nobody is interrupted while they are saying something.
                score -= if exit.clean < CLEAN {
                    // With nobody else to sing, there is room to finish it.
                    let is_free = next.slot.voice.is_none();
                    let is_finished = is_free && self.view(song).sentence_end(bar).is_some();
                    let room = if is_finished { 0.3 } else { 1.0 };
                    (1.1 - exit.clean) * room
                } else {
                    0.3 * (1.0 - exit.clean)
                };
                // Whoever has sung up to their own big moment promised one.
                let promised = self.view(song).lands.get(bar).copied().unwrap_or(0.0);
                score += promised
                    * match next.slot.kind {
                        Kind::Drop | Kind::Final => 0.08,
                        Kind::Chorus => 0.0,
                        _ => -0.2,
                    };
                let is_short = state.held < self.turn && next.slot.voice.is_some();
                if is_short && self.view(song).sings {
                    score -= 0.12;
                }
            }
            if let Some(song) = next.slot.voice {
                let entry = self.view(song).entries[next.voice]?;
                if late + entry.over > -0.2 || entry.over < -6.0 {
                    return None;
                }
                score -= if entry.clean < CLEAN {
                    0.5 - entry.clean
                } else {
                    0.1 * (1.0 - entry.clean)
                };
                // The second half of a sentence says nothing to those who missed the first one.
                score -= 0.2 * (1.0 - entry.fresh);
                // Nobody waits for a singer who was announced and does not come.
                score -= 0.03 * (-entry.over as f32 - 2.0).max(0.0);
                score -= match self.view(song).since[next.voice] % 8 {
                    0 => 0.0,
                    4 => 0.03,
                    _ => 0.12,
                };
            }
        }
        let is_edge = matches!(next.slot.kind, Kind::Intro | Kind::Outro);
        if next.slot.voice.is_none() && !is_edge && state.quiet + self.seconds(next) > QUIET {
            // What is left out here and what nobody was asked to sing there add up.
            score -= 0.8;
        }
        if let Some(song) = next.slot.voice {
            let again = overlap(&state.voices[song], next.voice, next.slot.bars);
            score -= self.worn(state, next, song);
            score -= again
                * match next.slot.kind {
                    Kind::Final => 0.05,
                    Kind::Outro => 0.1,
                    Kind::Drop | Kind::Chorus => 0.22,
                    _ => 0.45,
                };
            let singer = state.cells.iter().rev().find_map(|cell| cell.slot.voice);
            if next.slot.kind == Kind::Outro && singer.is_some_and(|singer| singer != song) {
                // The one who had the last big moment also has the last word. Somebody who comes back
                // now, and with words that were heard before, sounds like a mistake.
                score -= 0.2 + 0.25 * again;
            }
            let before = state
                .cells
                .iter()
                .rev()
                .find(|cell| cell.slot.voice == Some(song));
            let back = before.is_some_and(|cell| next.voice < cell.voice);
            if back && !matches!(next.slot.kind, Kind::Drop | Kind::Chorus | Kind::Final) {
                score -= 0.03;
            }
            // The best that a song has must not be left out, and it belongs to the big moments.
            let worth = self.gems(song, true, next.voice, next.slot.bars, &state.voices[song]);
            score += worth
                * match next.slot.kind {
                    Kind::Drop | Kind::Chorus | Kind::Final => 0.24,
                    Kind::Duel | Kind::Break => 0.12,
                    _ => 0.05,
                };
        }

        let song = next.slot.music;
        let same = last.filter(|last| last.slot.music == song);
        match same {
            Some(last) if last.music + last.slot.bars == next.music => {
                score += 0.07;
                // Its own build-up into its own drop, just as everybody knows it.
                let lands = self.view(song).lands[next.music];
                if next.slot.done == 0 && next.slot.kind == Kind::Drop {
                    score += 0.22 * lands;
                }
            }
            Some(last) => {
                // Hardly heard into a section that is meant to be new.
                let view = self.view(song);
                let level = |bar: usize| view.energy[bar.min(view.len() - 1)];
                let jump = (level(last.music + last.slot.bars - 1) - level(next.music)).abs();
                let new = last.slot.section != next.slot.section;
                score -= if new { 0.0 } else { 0.05 + 0.1 * jump };
            }
            None => {}
        }
        score -= 0.12 * overlap(&state.music[song], next.music, next.slot.bars);
        score -= self.looped(state, next);
        if matches!(next.slot.kind, Kind::Drop | Kind::Final | Kind::Chorus) {
            let used = &state.music[song];
            let worth = self.gems(song, false, next.music, next.slot.bars, used);
            // Where somebody sings over it, half of it is lost.
            let share = if next.slot.voice.is_some() {
                0.08
            } else {
                0.24
            };
            score += share * worth;
        }
        if last.is_some_and(|last| {
            last.slot.section == next.slot.section && last.backing != next.backing
        }) {
            // Chords that come and go are what keeps it moving.
            score += if self.woven { 0.05 } else { -0.06 };
        }
        Some(score)
    }

    /// What it costs that a voice has sung this before: once more is a chorus, but there is a point
    /// at which everybody has had enough of it.
    fn worn(&self, state: &State, next: &Cell, song: usize) -> f32 {
        /// Bars of the same words in a row, and in a whole mashup, that are welcome.
        const ROW: usize = 16;
        const ALL: f32 = 16.0;
        if !self.view(song).sings {
            return 0.0;
        }
        let bars = next.slot.bars;
        let heard = &state.sung[song];
        let more: f32 = (next.voice..next.voice + bars)
            .map(|bar| (f32::from(heard.get(bar).copied().unwrap_or(0)) - ALL).max(0.0))
            .sum();
        let more = if more > 0.0 {
            (0.08 + 0.02 * more / bars as f32).min(0.5)
        } else {
            0.0
        };
        let same = self.view(song).like(true, next.voice, bars);
        let row: usize = state
            .cells
            .iter()
            .rev()
            .take_while(|cell| {
                cell.slot.voice == Some(song) && overlap(&same, cell.voice, cell.slot.bars) > 0.5
            })
            .map(|cell| cell.slot.bars)
            .sum();
        // Within a hook it is what everybody wants, and in a verse nobody does.
        let is_hook = matches!(next.slot.kind, Kind::Drop | Kind::Chorus | Kind::Final);
        let row = match row {
            0 => 0.0,
            row if row + bars > ROW => 0.5,
            _ if is_hook => 0.0,
            _ => 0.12,
        };
        more + row
    }

    /// What it costs that the music goes round and round.
    fn looped(&self, state: &State, next: &Cell) -> f32 {
        let song = next.slot.music;
        let bars = next.slot.bars;
        let like = self.view(song).like(false, next.music, bars);
        let before = || {
            let cells = state.cells.iter().rev();
            cells.take_while(|cell| cell.slot.music == song)
        };
        // The very same bars, and others that sound just like them.
        let same = before().filter(|cell| cell.music == next.music).take(4);
        let same: usize = same.map(|cell| cell.slot.bars).sum();
        let alike: usize = before()
            .take_while(|cell| overlap(&like, cell.music, cell.slot.bars) > 0.5)
            .map(|cell| cell.slot.bars)
            .sum();
        let long = |bars: usize, free: f32| (bars as f32 - free).max(0.0) / 8.0;
        (0.07 * long(same + bars, 8.0)).min(0.25) + (0.04 * long(alike + bars, 16.0)).min(0.12)
    }

    fn seconds(&self, cell: &Cell) -> f64 {
        cell.slot.bars as f64 * 240.0 / self.cast.acts[cell.slot.act].bpm
    }

    /// Whether whoever sings just now is in the middle of a sentence.
    fn is_cut(&self, state: &State) -> bool {
        let exit = state.cells.last().and_then(|last| {
            let singer = last.slot.voice?;
            self.view(singer).exits[last.voice + last.slot.bars]
        });
        exit.is_some_and(|exit| exit.clean < CLEAN)
    }

    /// Whoever sings just now goes on, although it would be the turn of somebody else.
    fn stays(&self, state: &State, slot: Slot) -> Option<(Slot, usize, f32)> {
        let last = state.cells.last()?;
        let singer = last.slot.voice?;
        let bar = last.voice + last.slot.bars;
        let view = self.view(singer);
        let same_act = last.slot.act == slot.act;
        if slot.voice == Some(singer) || !view.sings || !same_act || bar + slot.bars > view.len() {
            return None;
        }
        let is_over = view.exits[bar].is_none_or(|exit| exit.clean >= CLEAN);
        // An end is for the last words, and a beginning for nobody.
        if matches!(slot.kind, Kind::Outro | Kind::Intro) {
            return None;
        }
        let price = match (is_over, slot.voice) {
            (true, Some(_)) => 0.08,
            (true, None) => 0.3,
            (false, _) => 0.0,
        };
        // Not over its own music, if there is any other.
        let music = if slot.music == singer {
            last.slot.music
        } else {
            slot.music
        };
        let slot = Slot {
            voice: Some(singer),
            music,
            ..slot
        };
        Some((slot, bar, price))
    }

    /// The best way to fill the slots that it finds, and how good it is.
    pub fn fill(&self, slots: &[Slot]) -> Option<(Vec<Cell>, f32)> {
        const WIDTH: usize = 40;
        const BEST: usize = 72;
        let weight = |slot: Slot| {
            slot.bars as f32
                * match slot.kind {
                    Kind::Drop => 1.5,
                    Kind::Chorus => 1.3,
                    Kind::Verse | Kind::Duel | Kind::Final => 1.0,
                    _ => 0.6,
                }
        };
        let role = |slot: Slot| -> Role {
            let place = match slot.kind {
                Kind::Outro | Kind::Build => slot.left,
                Kind::Intro => 100 + slot.done,
                _ => 0,
            };
            let begins = slot.done == 0;
            (
                slot.kind, slot.bars, slot.voice, slot.music, slot.drums, place, begins,
            )
        };
        let mut options: HashMap<Role, Vec<Cell>> = HashMap::new();
        let mut states = vec![State {
            cells: Vec::new(),
            score: 0.0,
            voices: vec![[0; 8]; self.stage.players.len()],
            music: vec![[0; 8]; self.stage.players.len()],
            sung: (0..self.stage.players.len())
                .map(|player| vec![0; self.view(player).len()])
                .collect(),
            singer: None,
            held: 0,
            quiet: 0.0,
        }];
        for (number, slot) in slots.iter().enumerate() {
            let number = number as u64;
            options
                .entry(role(*slot))
                .or_insert_with(|| self.options(*slot, number));
            let staying: Vec<Option<(Slot, usize, f32)>> = states
                .iter()
                .map(|state| self.stays(state, *slot))
                .collect();
            for (other, _, _) in staying.iter().flatten() {
                options
                    .entry(role(*other))
                    .or_insert_with(|| self.options(*other, number));
            }
            // Last words of somebody else can wait, or are not needed, until a sentence is over.
            let silent = (slot.kind == Kind::Outro && slot.voice.is_some()).then_some(Slot {
                voice: None,
                ..*slot
            });
            if let Some(silent) = silent {
                options
                    .entry(role(silent))
                    .or_insert_with(|| self.options(silent, number));
            }
            let mut next: Vec<(usize, Cell, f32)> = Vec::new();
            for (n, state) in states.iter().enumerate() {
                let last = state.cells.last();
                let mut add = |cell: &Cell, slot: Slot, price: f32| -> bool {
                    let cell = Cell {
                        slot: Slot {
                            voice: cell.slot.voice,
                            ..slot
                        },
                        ..*cell
                    };
                    let Some(step) = self.step(state, &cell) else {
                        return false;
                    };
                    let worth = cell.fit + cell.luck + step - price;
                    next.push((n, cell, state.score + worth * weight(slot)));
                    true
                };
                let goes_on = |cell: &Cell| {
                    last.is_some_and(|last| {
                        let end = |from: usize| from + last.slot.bars;
                        cell.slot.voice.is_some()
                            && last.slot.voice == cell.slot.voice
                            && end(last.voice) == cell.voice
                            || last.slot.music == cell.slot.music && end(last.music) == cell.music
                    })
                };
                let mut taken = 0;
                for cell in &options[&role(*slot)] {
                    let near = goes_on(cell);
                    if (taken < BEST || near) && add(cell, *slot, 0.0) {
                        taken += usize::from(!near);
                    }
                }
                if let Some(silent) = silent.filter(|_| self.is_cut(state)) {
                    for cell in options[&role(silent)].iter().take(12) {
                        add(cell, silent, 0.1);
                    }
                }
                if let Some((slot, bar, price)) = staying[n] {
                    let same = |cell: &&Cell| cell.slot.voice == slot.voice && cell.voice == bar;
                    for cell in options[&role(slot)].iter().filter(same).take(6) {
                        add(cell, slot, price);
                    }
                }
            }
            next.sort_by(|a, b| b.2.total_cmp(&a.2));
            let mut kept: Vec<State> = Vec::new();
            for (n, cell, score) in next {
                // Those that only differ in how they got here do not all have to live on.
                let same = |state: &&State| {
                    state.cells.last().is_some_and(|x| {
                        (x.slot.voice, x.voice, x.music, x.backing)
                            == (cell.slot.voice, cell.voice, cell.music, cell.backing)
                    })
                };
                if kept.iter().filter(same).count() >= 3 {
                    continue;
                }
                let mut state = states[n].clone();
                state.score = score;
                state.held = match cell.slot.voice {
                    Some(song) if state.singer == Some(song) => state.held + slot.bars,
                    Some(_) => slot.bars,
                    // A break does not make it the turn of somebody else.
                    None if self.several => state.held,
                    None => 0,
                };
                state.singer = cell.slot.voice.or(state.singer);
                state.quiet = match cell.slot.voice {
                    Some(_) => 0.0,
                    None => state.quiet + self.seconds(&cell),
                };
                if let Some(song) = cell.slot.voice {
                    let like = self.view(song).like(true, cell.voice, slot.bars);
                    mark(&mut state.voices[song], &like);
                    for (bar, count) in state.sung[song].iter_mut().enumerate() {
                        if is_in(&like, bar) {
                            *count = count.saturating_add(slot.bars as u8);
                        }
                    }
                }
                let like = self
                    .view(cell.slot.music)
                    .like(false, cell.music, slot.bars);
                mark(&mut state.music[cell.slot.music], &like);
                state.cells.push(cell);
                kept.push(state);
                if kept.len() == WIDTH {
                    break;
                }
            }
            states = kept;
        }
        let total: f32 = slots.iter().map(|slot| weight(*slot)).sum();
        // The last voice has to be able to stop, and nobody should ask for what was left out.
        let ends = |state: &State| {
            let last = state.cells.last().and_then(|cell| {
                let exit = self.view(cell.slot.voice?).exits[cell.voice + cell.slot.bars]?;
                Some(exit.clean)
            });
            let cut = if last.unwrap_or(1.0) < CLEAN {
                6.0
            } else {
                0.0
            };
            let missed: f32 = (0..self.stage.players.len())
                .flat_map(|player| self.view(player).gems.iter().map(move |gem| (player, gem)))
                .filter(|(player, _)| {
                    state
                        .cells
                        .iter()
                        .any(|cell| cell.slot.music == *player || cell.slot.voice == Some(*player))
                })
                .map(|(player, gem)| {
                    let used = if gem.sung {
                        &state.voices[player]
                    } else {
                        &state.music[player]
                    };
                    gem.worth * (1.0 - overlap(used, gem.bar, GEM))
                })
                .sum();
            state.score - cut - 0.8 * missed
        };
        let best = states
            .into_iter()
            .max_by(|a, b| ends(a).total_cmp(&ends(b)))?;
        let mut cells = best.cells;
        for cell in &mut cells {
            let slot = &mut cell.slot;
            if slot.voice.is_none() && slot.drums == slot.music {
                slot.drums = slot.spare.unwrap_or(slot.drums);
            }
        }
        self.lend_drums(&mut cells);
        if self.lends {
            self.keep_drops(&mut cells);
        }
        if self.mixed {
            for n in 0..cells.len() {
                // How a song begins and ends is worth hearing as it is.
                let slot = &cells[n].slot;
                let is_edge = slot.kind == Kind::Outro
                    || self.opens && slot.kind == Kind::Intro && slot.done < 4;
                if !is_edge {
                    self.mend(&mut cells, n);
                }
            }
        }
        for cell in &mut cells {
            cell.lent = self.lends_bass(cell);
        }
        Some((cells, best.score / total))
    }

    /// Where a song builds up to its own drop, it gets its own drums for both, so that it is heard
    /// the way it was made.
    fn keep_drops(&self, cells: &mut [Cell]) {
        for n in 1..cells.len() {
            let (last, next) = (cells[n - 1], cells[n]);
            if !is_own_drop(self.stage, &last, &next) {
                continue;
            }
            for cell in &mut cells[n - 1..=n] {
                cell.slot.drums = cell.slot.music;
                cell.drums = cell.music;
            }
        }
    }

    /// Whether the bass of whoever gives the beat has to help out, and goes with the chords.
    fn lends_bass(&self, cell: &Cell) -> bool {
        let slot = &cell.slot;
        if slot.drums == slot.music || cell.backing != Backing::Full {
            return false;
        }
        let (music, drums) = (self.view(slot.music), self.view(slot.drums));
        if music.there(BASS, cell.music, slot.bars) > 0.3
            || drums.there(BASS, cell.drums, slot.bars) < 0.7
        {
            return false;
        }
        // The bass that belongs to the voice goes where the voice goes.
        if slot.voice == Some(slot.drums) && cell.voice == cell.drums {
            return true;
        }
        let shift = |player: usize| self.cast.shifts[self.stage.players[player].song];
        let by = shift(slot.drums) - shift(slot.music);
        let rub: f32 = (0..slot.bars)
            .filter_map(|n| {
                let bass = drums.bars.get(cell.drums + n)?;
                let chords = music.bars.get(cell.music + n)?;
                Some(clash(&turned(&bass.notes[1], by), &chords.notes[2]))
            })
            .sum();
        // Most songs have between 0.45 and 0.58 of it between their own bass and chords.
        rub < 0.58 * slot.bars as f32
    }

    /// Brings a second song into a cell in which only one is heard.
    fn mend(&self, cells: &mut [Cell], n: usize) {
        let cell = cells[n];
        if is_mixed(self.stage, &cell) {
            return;
        }
        let weights = weights(self.stage, &cell);
        let song = |player: usize| self.stage.players[player].song;
        let strongest = (0..MOST_SONGS).max_by(|a, b| weights[*a].total_cmp(&weights[*b]));
        let seats = &self.cast.acts[cell.slot.act].seats;
        let others = || {
            seats
                .iter()
                .filter(|seat| Some(song(seat.player)) != strongest)
        };
        let mut ways: Vec<Cell> = Vec::new();
        if self.lends && has_drums(cell.slot.kind) {
            // Another beat is the least that can be done, and always fits.
            for seat in others().filter(|seat| self.stage.players[seat.player].offers[DRUMS]) {
                let mut way = cell;
                way.slot.drums = seat.player;
                let last = n.checked_sub(1).map(|n| cells[n]);
                if let Some(at) = self.beat(&way, last) {
                    way.drums = at;
                    ways.push(way);
                }
            }
        }
        if !ways.iter().any(|way| is_mixed(self.stage, way)) {
            let last = n.checked_sub(1).map(|n| cells[n]);
            let has_tones = |player: usize| self.stage.players[player].has_tones();
            for seat in others().filter(|seat| seat.can_play() && has_tones(seat.player)) {
                let mut way = cell;
                way.slot.music = seat.player;
                way.backing = Backing::Full;
                if let Some((at, harmony)) = self.chords(&way, last) {
                    way.music = at;
                    way.harmony = harmony;
                    ways.push(way);
                }
            }
        }
        let better = |way: &Cell| (is_mixed(self.stage, way), way.harmony);
        let best = ways.into_iter().max_by(|a, b| {
            let (a, b) = (better(a), better(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        if let Some(best) = best.filter(|way| is_mixed(self.stage, way)) {
            cells[n] = best;
        }
    }

    /// The bars of the music of a cell that suit it best, and how well they go with its voice.
    fn chords(&self, cell: &Cell, last: Option<Cell>) -> Option<(usize, f32)> {
        let slot = cell.slot;
        let music = self.view(slot.music);
        let over = slot.voice.and_then(|voice| self.harmony(voice, slot.music));
        let last = last.filter(|last| last.slot.music == slot.music);
        let harmony = |at: usize| over.map_or(0.5, |over| over.score(cell.voice, at, slot.bars));
        let score = |at: usize| {
            let goes_on = last.is_some_and(|last| last.music + last.slot.bars == at);
            let tones = [BASS, REST].map(|part| music.there(part, at, slot.bars));
            harmony(at)
                + 0.5 * tones[0].max(tones[1])
                + 0.3 * self.music_fit(slot, at)
                + if goes_on { 0.2 } else { 0.0 }
        };
        (0..music.len().saturating_sub(slot.bars - 1))
            .filter(|at| music.since[*at] % 4 == 0)
            .map(|at| (score(at), at))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, at)| (at, harmony(at)))
    }

    /// Finds bars for the drums that come from another song than the chords.
    fn lend_drums(&self, cells: &mut [Cell]) {
        for n in 0..cells.len() {
            let slot = cells[n].slot;
            if slot.drums == slot.music {
                continue;
            }
            let last = n.checked_sub(1).map(|n| cells[n]);
            match self.beat(&cells[n], last) {
                Some(at) => cells[n].drums = at,
                None => cells[n].slot.drums = slot.music,
            }
        }
    }

    /// The bars of the song that gives the beat which suit a cell best.
    fn beat(&self, cell: &Cell, last: Option<Cell>) -> Option<usize> {
        let slot = cell.slot;
        let drums = self.view(slot.drums);
        let last = last.filter(|last| last.slot.drums == slot.drums);
        let score = |at: usize| {
            let energy = mean(&drums.energy, at, slot.bars);
            let wanted = match slot.kind {
                Kind::Drop | Kind::Final => 1.0,
                Kind::Chorus | Kind::Build => 0.8,
                _ => 0.6,
            };
            let goes_on = last.is_some_and(|last| last.drums + last.slot.bars == at);
            // A singer who brings the drums along sings over those that belong there.
            let belongs = slot.voice == Some(slot.drums) && cell.voice == at;
            let has = share(&drums.has_drums, at, slot.bars);
            let stops = share(&drums.stops, at, slot.bars);
            let groove = groove(drums, at, self.view(slot.music), cell.music, slot.bars);
            has - 0.5 * stops - 0.6 * (energy - wanted).abs()
                + 0.3 * groove
                + if goes_on { 0.25 } else { 0.0 }
                + if belongs { 0.2 } else { 0.0 }
        };
        (0..drums.len().saturating_sub(slot.bars - 1))
            .filter(|at| drums.since[*at] % 4 == 0)
            .map(|at| (score(at), at))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }
}
