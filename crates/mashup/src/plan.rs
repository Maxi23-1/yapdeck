//! The plan of a mashup: plain data that says what plays when, how fast, how high and how loud.

use crate::{
    arrange::{sections, slots, Backing, Cell, Search, Template},
    chance::share,
    fit::{pace, shift_cost, Harmony, Pace, MOST_SHIFT},
    quick,
    study::{db, Details, BASS, DRUMS, REST, VOICE},
    view::View,
    Error, Source, Wish,
};
use serde::{Deserialize, Serialize};
use yapdeck_beat::Key;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Intro,
    /// The best moment, quietly, before everything else.
    Tease,
    Verse,
    Build,
    Drop,
    Break,
    Final,
    Outro,
}

/// What a lane plays of its song.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stem {
    Voice,
    Drums,
    Bass,
    Rest,
    /// The whole song, if it was not taken apart.
    Full,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Change {
    pub id: String,
    pub title: String,
    /// Semitones up or down, with the difference in tuning.
    pub pitch: f32,
    /// Times as fast as it was.
    pub speed: f32,
    /// Beats counted for each of its own: 0.5, 1 or 2.
    pub times: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub kind: Kind,
    /// Seconds.
    pub from: f64,
    pub to: f64,
    /// Whose voice, and whose drums and chords.
    pub voice: Option<usize>,
    pub drums: Option<usize>,
    pub music: Option<usize>,
    /// 0 to 1.
    pub fit: f32,
    pub harmony: f32,
}

/// A stretch of a song. Everything is in beats: of the song from its first beat, and of the mashup
/// from its start.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub from: f64,
    pub at: f64,
    pub beats: f64,
    /// Beats that it takes to come in and to leave, inside of its length.
    pub fade_in: f64,
    pub fade_out: f64,
}

/// A value that moves in straight lines from one beat to another.
pub type Curve = Vec<(f64, f32)>;

/// One part of one song, and what is done to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lane {
    pub song: usize,
    pub stem: Stem,
    /// Whether it carries the melody that everything else makes room for.
    pub lead: bool,
    pub clips: Vec<Clip>,
    /// Decibels.
    pub gain: Curve,
    /// Everything below is taken out, in hertz. 20 is nothing.
    pub low_cut: Curve,
    /// Everything above is taken out, in hertz. 20,000 is nothing.
    pub high_cut: Curve,
    /// How much a voice pushes it aside, 0 to 1.
    pub duck: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Effect {
    /// Noise that rises until `at`.
    Riser { at: f64, beats: f64 },
    /// A deep hit with a splash.
    Impact { at: f64, deep: bool },
    /// Noise that falls away.
    Fall { at: f64, beats: f64 },
    /// The last word of a singer comes back and back.
    Echo {
        song: usize,
        at: f64,
        beats: f64,
        level: f32,
    },
    /// A snare that gets faster until `at`. `from` is where it is in its song, in seconds.
    Roll {
        song: usize,
        from: f64,
        at: f64,
        beats: f64,
    },
}

/// Why the songs go together, or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    TempoClose,
    /// One counts twice as fast as the other.
    TempoDouble,
    TempoFar,
    KeysFit,
    /// They do after one was tuned up or down.
    KeysTuned,
    KeysClash,
    BothSing,
    OneSings,
    NobodySings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Warning {
    /// The songs were not taken apart, so they only take turns.
    NoParts,
    UnsureBeat,
    ShortSong,
    /// Only the best two of the songs are used.
    LeftOut,
    /// One of the songs is stretched so far that it is heard.
    FarTempo,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub version: u32,
    pub seed: u64,
    /// Seconds.
    pub duration: f64,
    pub bpm: f64,
    pub key: Option<Key>,
    /// The two that are used, by their place among the sources.
    pub used: [usize; 2],
    pub songs: [Change; 2],
    pub sections: Vec<Section>,
    pub lanes: Vec<Lane>,
    pub effects: Vec<Effect>,
    /// Beats in which a kick makes room for itself in the bass of another song.
    pub pump: Vec<(f64, f64)>,
    pub loud: bool,
    /// How well the songs go together, 0 to 1.
    pub verdict: f32,
    pub reasons: Vec<Reason>,
    pub warnings: Vec<Warning>,
    /// What the drops were made of: whether it is the voice, its song and its bar.
    pub drops: Vec<(bool, usize, usize)>,
}

/// Goes up whenever the same wish gives something else.
pub const VERSION: u32 = 1;

/// Loudness that the music is brought to before the mix is mastered, in LUFS.
pub const LEVEL: f32 = -18.0;

/// Seconds that a mashup lasts if nobody says anything else.
const USUAL: f32 = 195.0;

impl Plan {
    pub fn beat(&self) -> f64 {
        60.0 / self.bpm
    }
}

/// How long and how loud each kind of moment is meant to be, against the others.
pub fn mood(kind: Kind) -> f32 {
    match kind {
        Kind::Drop => 1.5,
        Kind::Final => 1.0,
        Kind::Verse => -1.0,
        Kind::Build => -1.5,
        Kind::Intro | Kind::Outro => -2.5,
        Kind::Break | Kind::Tease => -4.5,
    }
}

/// One way to put the songs together, before it is filled.
struct Draft {
    template: Template,
    singer: usize,
    pace: Pace,
    /// Whole semitones for each song.
    shift: [i32; 2],
    cells: Vec<Cell>,
    score: f32,
}

struct Pairing<'a> {
    views: [View<'a>; 2],
    /// Voice of each song over the other one's music, for every difference in pitch.
    harmony: [Vec<Harmony>; 2],
    own: [Harmony; 2],
}

impl<'a> Pairing<'a> {
    fn new(sources: [&'a Source; 2], details: [&'a Details; 2], times: [f32; 2]) -> Self {
        let views = [0, 1].map(|n| View::new(&sources[n].song, details[n], times[n]));
        let harmony = [0, 1].map(|singer| {
            (-MOST_SHIFT..=MOST_SHIFT)
                .map(|shift| Harmony::new(&views[singer], &views[1 - singer], shift))
                .collect()
        });
        let own = [0, 1].map(|n| Harmony::new(&views[n], &views[n], 0));
        Self {
            views,
            harmony,
            own,
        }
    }

    /// Harmony of a voice, when each song is moved by some semitones.
    fn over(&self, singer: usize, shift: [i32; 2]) -> &Harmony {
        let by = shift[singer] - shift[1 - singer];
        &self.harmony[singer][(by + MOST_SHIFT) as usize]
    }

    /// The change of pitch with which most can be done.
    fn best_shift(&self, singer: usize, both: bool, most: i32) -> [i32; 2] {
        let good = |singer: usize, by: i32| -> f32 {
            let harmony = &self.harmony[singer][(by + MOST_SHIFT) as usize];
            let (voice, music) = (&self.views[singer], &self.views[1 - singer]);
            let mut scores: Vec<f32> = Vec::new();
            for at in (0..voice.len().saturating_sub(7)).filter(|at| voice.since[*at] % 4 == 0) {
                if voice.details.sings
                    && voice.bars[at..at + 8].iter().map(|b| b.sung).sum::<f32>() < 2.4
                {
                    continue;
                }
                for from in
                    (0..music.len().saturating_sub(7)).filter(|at| music.since[*at] % 4 == 0)
                {
                    scores.push(harmony.score(at, from, 8));
                }
            }
            scores.sort_by(|a, b| b.total_cmp(a));
            scores.truncate((scores.len() / 4).max(1));
            scores.iter().sum::<f32>() / scores.len().max(1) as f32
        };
        let table = [0, 1].map(|singer| {
            (-MOST_SHIFT..=MOST_SHIFT)
                .map(|by| good(singer, by))
                .collect::<Vec<f32>>()
        });
        let keys = [0, 1].map(|n| self.views[n].song.key);
        let sure = self.views[0]
            .song
            .key_sure
            .min(self.views[1].song.key_sure)
            .clamp(0.0, 1.0);
        let mut best = (f32::MIN, [0, 0]);
        for a in -most..=most {
            for b in -most..=most {
                if (a - b).abs() > MOST_SHIFT {
                    continue;
                }
                let shift = [a, b];
                let value = |singer: usize| {
                    table[singer][(shift[singer] - shift[1 - singer] + MOST_SHIFT) as usize]
                };
                let mut score = if both {
                    0.5 * value(singer) + 0.5 * value(1 - singer)
                } else {
                    value(singer)
                };
                for n in [0, 1] {
                    let sings = self.views[n].details.sings && (both || n == singer);
                    score -= 0.5 * shift_cost(shift[n], sings);
                }
                if let [Some(a), Some(b)] = keys {
                    let apart = a.shifted(shift[0]).distance(b.shifted(shift[1]));
                    score += 0.06 * sure * (1.0 - apart / 2.0).max(0.0);
                }
                if score > best.0 {
                    best = (score, shift);
                }
            }
        }
        best.1
    }
}

/// Whether a song can carry somebody else's voice.
pub fn plays(view: &View) -> bool {
    let share = |x: &[bool]| x.iter().filter(|x| **x).count() as f32 / x.len().max(1) as f32;
    share(&view.has_drums) > 0.3 && share(&view.has_bass) > 0.25
}

pub fn plan(
    sources: &[Source],
    wish: &Wish,
    mut progress: impl FnMut(f32) -> bool,
) -> Result<Plan, Error> {
    if sources.len() < 2 {
        return Err(Error::TooFew);
    }
    let count = sources.len() as f32;
    let mut details = Vec::new();
    for (n, source) in sources.iter().enumerate() {
        if !progress(n as f32 / count * 0.8) {
            return Err(Error::Cancelled);
        }
        let known = source.details().ok_or(Error::Cancelled)?;
        if known.beats.len() < 40 {
            return Err(Error::NoBeat(n));
        }
        details.push(known);
    }
    // With more than two songs, those whose tempo and key are closest.
    let used = (0..sources.len())
        .flat_map(|a| (a + 1..sources.len()).map(move |b| [a, b]))
        .min_by(|x, y| {
            let cost = |[a, b]: &[usize; 2]| {
                let (a, b) = (&sources[*a].song, &sources[*b].song);
                let pace = pace(f64::from(a.bpm), f64::from(b.bpm), true);
                let keys = a.key.zip(b.key).map_or(1.0, |(a, b)| a.distance(b));
                pace.apart.abs() as f32 * 6.0 + keys * 0.2
            };
            cost(x).total_cmp(&cost(y))
        })
        .unwrap_or([0, 1]);
    let pair = used.map(|n| &sources[n]);
    let details = used.map(|n| details[n]);
    let mut made = if pair.iter().all(|source| source.stems.is_some()) {
        // Earlier versions are made again, to know what was in them.
        let first = wish.avoid.len().saturating_sub(3);
        let mut avoid = Vec::new();
        let mut pairings = Vec::new();
        for seed in &wish.avoid[first..] {
            let earlier = Wish {
                seed: *seed,
                avoid: Vec::new(),
                ..wish.clone()
            };
            if let Ok(plan) = with_parts(pair, details, &earlier, &avoid, &mut pairings) {
                avoid.extend(plan.drops);
            }
            if !progress(0.85) {
                return Err(Error::Cancelled);
            }
        }
        with_parts(pair, details, wish, &avoid, &mut pairings)?
    } else {
        quick::plan(pair, details, wish)?
    };
    made.used = used;
    if sources.len() > 2 {
        made.warnings.push(Warning::LeftOut);
    }
    progress(1.0);
    Ok(made)
}

type Known<'a> = Vec<([f32; 2], Pairing<'a>)>;

fn with_parts<'a>(
    pair: [&'a Source; 2],
    details: [&'a Details; 2],
    wish: &Wish,
    avoid: &[(bool, usize, usize)],
    known: &mut Known<'a>,
) -> Result<Plan, Error> {
    let chaos = wish.chaos.clamp(0.0, 1.0);
    let most = 2 + (chaos * 4.0).round() as i32;
    let sings = details.map(|details| details.sings);
    let own = [0, 1].map(|n| {
        let beats = &details[n].beats;
        60.0 * (beats.len() - 1) as f64 / (beats[beats.len() - 1] - beats[0])
    });

    let mut best: Option<(Draft, [f32; 2])> = None;
    for singer in [0, 1] {
        let wanted = wish.first_voice.map(|n| n.min(1));
        // Somebody has to sing, if anybody can.
        if wanted.is_some_and(|wanted| wanted != singer && (sings[wanted] || !sings[singer]))
            || !sings[singer] && sings[1 - singer]
        {
            continue;
        }
        for template in [Template::Swap, Template::OneWay] {
            let both = template == Template::Swap;
            let pace = pace(own[1 - singer], own[singer], both);
            if both && (pace.apart.abs() > 0.26 || sings[0] != sings[1]) {
                continue;
            }
            let mut times = [1.0; 2];
            times[singer] = pace.times;
            let at = match known.iter().position(|(of, _)| *of == times) {
                Some(at) => at,
                None => {
                    known.push((times, Pairing::new(pair, details, times)));
                    known.len() - 1
                }
            };
            let pairing = &known[at].1;
            if both && !pairing.views.iter().all(plays) {
                continue;
            }
            let shift = pairing.best_shift(singer, both, most);
            let draft = |hook_first: bool| {
                let seconds = f64::from(wish.seconds.unwrap_or(USUAL)).clamp(40.0, 600.0);
                let parts = sections(pace.bpm, seconds, both, hook_first);
                let slots = slots(&parts, template, singer);
                let search = Search {
                    views: [&pairing.views[0], &pairing.views[1]],
                    harmony: [pairing.over(0, shift), pairing.over(1, shift)],
                    own: [&pairing.own[0], &pairing.own[1]],
                    seed: wish.seed,
                    chaos,
                    avoid,
                };
                search.fill(&slots)
            };
            let teases = sings[singer] && share(&[wish.seed, 11]) < 0.15 + 0.3 * chaos;
            let filled = if teases {
                draft(true).or_else(|| draft(false))
            } else {
                draft(false)
            };
            let Some((cells, score)) = filled else {
                continue;
            };
            // Versions take turns in who begins, as long as both are good.
            let luck = (share(&[wish.seed, singer as u64, 7]) - 0.5) * 0.08;
            let bonus = if both { 0.05 } else { 0.0 };
            let strain = (pace.apart.abs() as f32 - 0.16).max(0.0) * 0.4;
            let quiet = if plays(&pairing.views[1 - singer]) {
                0.0
            } else {
                0.1
            };
            let score = score - strain - quiet;
            let draft = Draft {
                template,
                singer,
                pace,
                shift,
                cells,
                score: score + luck + bonus,
            };
            if best
                .as_ref()
                .is_none_or(|(other, _)| draft.score > other.score)
            {
                best = Some((draft, times));
            }
        }
    }
    let (draft, times) = best.ok_or(Error::NothingFits)?;
    let pairing = known.iter().find(|(of, _)| *of == times).map(|x| &x.1);
    let pairing = pairing.ok_or(Error::NothingFits)?;
    Ok(write_down(pair, pairing, draft, wish))
}

/// Seconds, as beats of the mashup.
pub struct Beats(pub f64);

impl Beats {
    pub fn of(&self, seconds: f64) -> f64 {
        seconds * self.0 / 60.0
    }
}

fn write_down(pair: [&Source; 2], pairing: &Pairing, draft: Draft, wish: &Wish) -> Plan {
    let Draft {
        template,
        singer,
        pace,
        shift,
        cells,
        ..
    } = draft;
    let views = &pairing.views;
    let beats = Beats(pace.bpm);
    let beat = 60.0 / pace.bpm;

    // Whoever plays first stays in tune, and the other one adapts.
    let reference = pair[1 - singer].song.tuning;
    let songs = [0, 1].map(|n| {
        let off = (reference - pair[n].song.tuning) / 100.0;
        Change {
            id: pair[n].id.clone(),
            title: pair[n].title.clone(),
            pitch: shift[n] as f32 + if off.abs() > 0.08 { off } else { 0.0 },
            speed: (pace.bpm / views[n].bpm()) as f32,
            times: views[n].times,
        }
    });

    // Where each cell and each section begins, in beats.
    let mut starts = vec![0.0];
    for cell in &cells {
        starts.push(starts[starts.len() - 1] + cell.slot.bars as f64 * 4.0);
    }
    let end = starts[cells.len()];
    let mut parts: Vec<(usize, usize)> = Vec::new();
    for (n, cell) in cells.iter().enumerate() {
        match parts.last_mut() {
            Some(part) if cells[part.0].slot.section == cell.slot.section => part.1 = n + 1,
            _ => parts.push((n, n + 1)),
        }
    }

    let lanes = Lanes {
        views,
        cells: &cells,
        starts: &starts,
        parts: &parts,
        beats,
        end,
    };
    let mut all = Vec::new();
    for song in [0, 1] {
        all.extend(lanes.voice(song));
        for part in [DRUMS, BASS, REST] {
            all.extend(lanes.music(song, part));
        }
    }

    let kinds: Vec<Section> = parts
        .iter()
        .map(|(from, to)| {
            let cells = &cells[*from..*to];
            let first = &cells[0];
            let share = 1.0 / cells.len() as f32;
            let bare = matches!(first.slot.kind, Kind::Break | Kind::Tease);
            Section {
                kind: first.slot.kind,
                from: starts[*from] * beat,
                to: starts[*to] * beat,
                voice: cells.iter().find_map(|cell| cell.slot.voice),
                drums: (!bare).then_some(first.slot.music),
                music: Some(match (first.backing, first.slot.voice) {
                    (Backing::Own, Some(voice)) => voice,
                    _ => first.slot.music,
                }),
                fit: cells
                    .iter()
                    .map(|cell| cell.fit * share)
                    .sum::<f32>()
                    .clamp(0.0, 1.0),
                harmony: cells.iter().map(|cell| cell.harmony * share).sum(),
            }
        })
        .collect();

    let drops = cells
        .iter()
        .filter(|cell| cell.slot.kind == Kind::Drop)
        .flat_map(|cell| {
            let voice = cell.slot.voice.map(|song| (true, song, cell.voice));
            voice
                .into_iter()
                .chain([(false, cell.slot.music, cell.music)])
        })
        .collect();
    let effects = effects(&cells, &starts, &parts, views, wish);
    let pump = cells
        .iter()
        .zip(starts.windows(2))
        .filter(|(cell, _)| cell.backing == Backing::Own && has_drums(cell.slot.kind))
        .map(|(_, at)| (at[0], at[1]))
        .collect();

    let sung: Vec<&Cell> = cells
        .iter()
        .filter(|cell| cell.slot.voice.is_some())
        .collect();
    let mean = |value: &dyn Fn(&Cell) -> f32| {
        sung.iter().map(|cell| value(cell)).sum::<f32>() / sung.len().max(1) as f32
    };
    let harmony = mean(&|cell| cell.harmony);
    let fit = mean(&|cell| cell.fit);
    let apart = pace.apart.abs() as f32;
    let mut reasons = Vec::new();
    if apart > 0.2 {
        reasons.push(Reason::TempoFar);
    } else if pace.times != 1.0 {
        reasons.push(Reason::TempoDouble);
    } else if apart < 0.07 {
        reasons.push(Reason::TempoClose);
    }
    let forced = cells
        .iter()
        .filter(|cell| cell.backing == Backing::Bass)
        .count();
    reasons.push(if harmony < 0.5 || forced * 3 > sung.len() {
        Reason::KeysClash
    } else if shift[0] != shift[1] {
        Reason::KeysTuned
    } else {
        Reason::KeysFit
    });
    let singers = views.iter().filter(|view| view.details.sings).count();
    reasons.push(match (singers, template) {
        (2, Template::Swap) => Reason::BothSing,
        (0, _) => Reason::NobodySings,
        _ => Reason::OneSings,
    });
    let mut warnings = Vec::new();
    if pair.iter().any(|source| source.song.sure < 0.4) {
        warnings.push(Warning::UnsureBeat);
    }
    if views.iter().any(|view| view.len() < 32) {
        warnings.push(Warning::ShortSong);
    }
    if songs.iter().any(|song| song.speed.ln().abs() > 0.17) {
        warnings.push(Warning::FarTempo);
    }
    let key = pair[1 - singer]
        .song
        .key
        .map(|key| key.shifted(shift[1 - singer]));
    Plan {
        version: VERSION,
        seed: wish.seed,
        duration: end * beat + 2.0,
        bpm: pace.bpm,
        key,
        used: [0, 1],
        songs,
        sections: kinds,
        lanes: all,
        effects,
        pump,
        loud: wish.loud,
        verdict: ((0.6 * fit + 0.4 * harmony - 0.45) / 0.45 - 1.3 * (apart - 0.08).max(0.0))
            .clamp(0.05, 1.0),
        reasons,
        warnings,
        drops,
    }
}

fn has_drums(kind: Kind) -> bool {
    !matches!(kind, Kind::Break | Kind::Tease)
}

/// Turns cells into lanes.
struct Lanes<'a> {
    views: &'a [View<'a>; 2],
    cells: &'a [Cell],
    /// Beat at which each cell begins, and the end.
    starts: &'a [f64],
    /// First cell of each section, and the one after its last.
    parts: &'a [(usize, usize)],
    beats: Beats,
    end: f64,
}

/// Level between two lines, in decibels.
const CLOSED: f32 = -60.0;

/// Seconds before a bar line in which one piece of music gives way to another.
const JOIN: f64 = 0.012;

impl Lanes<'_> {
    /// Which song and bar a part of the music comes from in a cell, if it plays.
    fn source(&self, cell: &Cell, part: usize) -> Option<(usize, usize)> {
        let kind = cell.slot.kind;
        let music = (cell.slot.music, cell.music);
        if !has_drums(kind) && part != REST {
            return None;
        }
        // The melody that takes the place of a voice needs the room.
        let instrumental = cell
            .slot
            .voice
            .is_some_and(|song| !self.views[song].details.sings);
        match (cell.backing, part) {
            (_, DRUMS) => Some(music),
            (backing, REST) if instrumental && (has_drums(kind) || backing == Backing::Own) => None,
            (Backing::Own, _) => cell.slot.voice.map(|song| (song, cell.voice)),
            (Backing::Bass, REST) => None,
            _ => Some(music),
        }
    }

    /// Decibels that bring the music of a section to its level, and that level.
    fn level(&self, section: usize) -> (f32, f32) {
        let (from, to) = self.parts[section];
        let (mut power, mut bars) = (0.0, 0.0);
        for cell in &self.cells[from..to] {
            let count = cell.slot.bars as f32;
            let mut sum = 0.0;
            for part in [DRUMS, BASS, REST] {
                if let Some((song, bar)) = self.source(cell, part) {
                    let view = &self.views[song];
                    let own = LEVEL - view.loud;
                    sum += 10f32
                        .powf((view.loudness(bar..bar + cell.slot.bars, &[part]) + own) / 10.0);
                }
            }
            power += sum * count;
            bars += count;
        }
        let kind = self.cells[from].slot.kind;
        let target = LEVEL + mood(kind);
        let is = 10.0 * (power / f32::max(bars, 1.0)).max(1e-7).log10();
        // A quiet passage stays a little quieter: that is what it is for.
        let by = ((target - is) * 0.85).clamp(-7.0, 8.0);
        (by, is + by)
    }

    /// Runs of cells in which something goes on without a jump: first cell, the one after the last,
    /// and the bar it starts with.
    fn runs(&self, at: impl Fn(&Cell) -> Option<usize>) -> Vec<(usize, usize, usize)> {
        let mut runs: Vec<(usize, usize, usize)> = Vec::new();
        for (n, cell) in self.cells.iter().enumerate() {
            let Some(bar) = at(cell) else { continue };
            let played = |run: &(usize, usize, usize)| {
                self.cells[run.0..run.1]
                    .iter()
                    .map(|cell| cell.slot.bars)
                    .sum::<usize>()
            };
            match runs.last_mut() {
                Some(run) if run.1 == n && run.2 + played(run) == bar => run.1 = n + 1,
                _ => runs.push((n, n + 1, bar)),
            }
        }
        runs
    }

    fn music(&self, song: usize, part: usize) -> Option<Lane> {
        let view = &self.views[song];
        let from = |cell: &Cell| self.source(cell, part).filter(|x| x.0 == song).map(|x| x.1);
        let join = self.beats.of(JOIN);
        let mut clips = Vec::new();
        for (first, last, bar) in self.runs(from) {
            let (at, end) = (self.starts[first], self.starts[last]);
            let ends_here = last == self.cells.len();
            // Chords may ring on for a moment if nothing takes their place.
            let next = self
                .cells
                .get(last)
                .and_then(|cell| self.source(cell, part));
            let rings = if next.is_none() && part != BASS {
                self.beats.of(0.25)
            } else {
                0.0
            };
            let lead = if first == 0 { 0.0 } else { join };
            clips.push(Clip {
                from: view.bar_beat(bar) - lead,
                at: at - lead,
                beats: end - at + lead + rings,
                fade_in: lead,
                fade_out: if ends_here {
                    rings.max(join)
                } else {
                    join.max(rings)
                },
            });
        }
        if clips.is_empty() {
            return None;
        }

        let own = LEVEL - view.loud;
        let mut gain: Curve = Vec::new();
        let mut low_cut: Curve = vec![(0.0, 20.0)];
        let mut high_cut: Curve = vec![(0.0, 20_000.0)];
        let quick = self.beats.of(0.008);
        for (section, (from, to)) in self.parts.iter().enumerate() {
            let (start, end) = (self.starts[*from], self.starts[*to]);
            let kind = self.cells[*from].slot.kind;
            let mut level = own + self.level(section).0;
            if let Some(singer) = self.cells[*from].slot.voice {
                let share = [0.0, 0.6, 0.0, 1.0][part];
                level -= self.balance(section, singer).1 * share;
            }
            let set = |curve: &mut Curve, at: f64, value: f32| {
                let last = curve.last().map_or(value, |x| x.1);
                curve.push(((at - quick * 1.5).max(0.0), last));
                curve.push(((at - quick * 0.5).max(0.0), value));
            };
            set(&mut gain, start, level);
            let long = end - start;
            match kind {
                Kind::Intro => {
                    // It opens up, and the bass waits for the second half.
                    let open = (long / 2.0).max(8.0);
                    high_cut = vec![(0.0, 350.0), (open, 9000.0), (open + 2.0, 20_000.0)];
                    if part == BASS && start == 0.0 {
                        gain = vec![(0.0, -90.0), (open - 0.05, -90.0), (open, level)];
                    }
                }
                Kind::Tease => {
                    high_cut = vec![(0.0, 900.0), (long - 4.0, 2500.0), (long, 20_000.0)]
                }
                Kind::Build => {
                    let rise = end - long.min(16.0);
                    let top = if part == DRUMS { 320.0 } else { 550.0 };
                    if part == BASS {
                        set(&mut gain, rise, -90.0);
                    } else {
                        low_cut.push((rise, 20.0));
                        low_cut.push((end - 1.0, top));
                        low_cut.push((end - quick, top));
                        low_cut.push((end, 20.0));
                    }
                }
                Kind::Outro => {
                    let half = start + long / 2.0;
                    if part == REST {
                        high_cut.push((half, 20_000.0));
                        high_cut.push((end, 500.0));
                    } else {
                        set(
                            &mut gain,
                            half + if long > 16.0 { long / 4.0 } else { 0.0 },
                            -90.0,
                        );
                    }
                    if part == REST {
                        gain.push((end - 4.0, level));
                        gain.push((end, -60.0));
                    }
                }
                _ => {}
            }
            // Everything holds its breath for one beat before it hits.
            let next = self
                .parts
                .get(section + 1)
                .map(|part| self.cells[part.0].slot.kind);
            if next == Some(Kind::Drop) {
                set(&mut gain, end - 1.0, -90.0);
            }
        }
        Some(Lane {
            song,
            stem: [Stem::Voice, Stem::Drums, Stem::Bass, Stem::Rest][part],
            lead: false,
            clips,
            gain,
            low_cut,
            high_cut,
            duck: match part {
                REST => 1.0,
                DRUMS => 0.8,
                _ => 0.0,
            },
        })
    }

    /// How loud the voice has to be over the music of a section, in LUFS, and how many decibels the
    /// chords have to give in so that words are heard.
    fn balance(&self, section: usize, song: usize) -> (f32, f32) {
        let (gain, level) = self.level(section);
        let cells = &self.cells[self.parts[section].0..self.parts[section].1];
        let above = match cells[0].slot.kind {
            Kind::Drop | Kind::Final => -0.5,
            Kind::Break | Kind::Tease => 2.5,
            _ => 0.5,
        };
        // Where hardly anything else plays, the voice has to carry the moment by itself.
        let level = level.max(LEVEL + mood(cells[0].slot.kind) - 2.0);
        let mut wanted = level + above;
        // Words live between 1 and 4 kHz. There the voice has to win against the chords.
        let (mut voice, mut chords, mut loud) = (1e-9, 1e-9, 1e-9);
        for cell in cells.iter().filter(|cell| cell.slot.voice == Some(song)) {
            for n in 0..cell.slot.bars {
                let bar = &self.views[song].bars[cell.voice + n];
                voice += bar.band[self.views[song].lead()][2];
                loud += bar.loud[self.views[song].lead()];
                for part in [REST, DRUMS] {
                    if let Some((song, from)) = self.source(cell, part) {
                        let view = &self.views[song];
                        let share = if part == REST { 1.0 } else { 0.8 };
                        let own = 10f32.powf((LEVEL - view.loud + gain) / 10.0);
                        chords += view.bars[from + n].band[part][2] * own * share;
                    }
                }
            }
        }
        // What the voice will have there once it is as loud as wanted, against ducked chords.
        let presence = db(voice / loud) + wanted + 0.691;
        let short = db(chords) - 4.5 + 4.0 - presence;
        wanted += short.clamp(-3.5, 4.5);
        (wanted, (short - 4.5).clamp(0.0, 4.0))
    }

    fn voice(&self, song: usize) -> Option<Lane> {
        let view = &self.views[song];
        let own = |cell: &Cell| (cell.slot.voice == Some(song)).then_some(cell.voice);
        let runs = self.runs(own);
        if runs.is_empty() {
            return None;
        }
        let mut clips = Vec::new();
        let mut gain: Curve = vec![(0.0, -90.0)];
        let mut low_cut: Curve = vec![(0.0, 105.0)];
        let section_at = |beat: f64| {
            let at = self
                .parts
                .iter()
                .rposition(|part| self.starts[part.0] <= beat + 0.5);
            at.unwrap_or(0)
        };
        for (first, last, bar) in runs {
            let at = self.starts[first];
            let end = self.starts[last];
            let bars = ((end - at) / 4.0).round() as usize;
            let shift = at - view.bar_beat(bar);
            if !view.details.sings {
                // An instrument takes the place of the singer.
                low_cut = vec![(0.0, 180.0)];
                let join = self.beats.of(JOIN);
                let level =
                    self.balance(section_at(at), song).0 - view.loudness(bar..bar + bars, &[REST]);
                clips.push(Clip {
                    from: view.bar_beat(bar) - join,
                    at: at - join,
                    beats: end - at + join + self.beats.of(0.3),
                    fade_in: join,
                    fade_out: self.beats.of(0.3),
                });
                gain.push(((at - 0.5).max(0.0), level.clamp(-20.0, 20.0)));
                gain.push((end + 1.0, level.clamp(-20.0, 20.0)));
                continue;
            }
            let (Some(entry), Some(exit)) = (view.entries[bar], view.exits[bar + bars]) else {
                continue;
            };
            let lines = &view.details.lines;
            if exit.line < entry.line {
                continue;
            }
            let sung = &lines[entry.line..=exit.line];
            let power: f32 = sung
                .iter()
                .map(|line| 10f32.powf(line.loud / 10.0) * (line.to - line.from) as f32)
                .sum();
            let time: f64 = sung.iter().map(|line| line.to - line.from).sum();
            let usual = 10.0 * (power / time as f32).max(1e-9).log10();
            let to_beat = |time: f64| view.beat_at(time) + shift;
            /// Lines closer than this, in seconds, are one long breath that was only cut in two.
            const TOUCH: f64 = 0.12;
            for (n, line) in sung.iter().enumerate() {
                let index = entry.line + n;
                // A little air before and after each line, but never into its neighbours.
                let before = index.checked_sub(1).map_or(0.0, |i| lines[i].to);
                let after = lines.get(index + 1).map_or(f64::MAX, |line| line.from);
                let wanted = self.balance(section_at(to_beat(line.from)), song).0;
                // Quiet lines come up most of the way, not all of it.
                let level = wanted - usual - 0.75 * (line.loud - usual).clamp(-10.0, 10.0);
                let level = level.clamp(-24.0, 24.0);
                if n > 0 && line.from - before < TOUCH {
                    gain.push((to_beat(line.from + 0.01), level));
                } else {
                    let from = (line.from - 0.14).max((before + line.from) / 2.0);
                    gain.push((to_beat(from), CLOSED));
                    gain.push((to_beat(line.from - (line.from - from) * 0.3), level));
                }
                gain.push((to_beat(line.to), level));
                if n + 1 == sung.len() || after - line.to >= TOUCH {
                    let to = (line.to + 0.3).min((line.to + after) / 2.0);
                    gain.push((to_beat(to), CLOSED));
                }
            }
            let from = sung[0].from - 0.2;
            let to = sung[sung.len() - 1].to + 0.4;
            let (from, to) = (view.beat_at(from).max(0.0), view.beat_at(to));
            clips.push(Clip {
                from,
                at: from + shift,
                beats: to - from,
                fade_in: self.beats.of(0.05),
                fade_out: self.beats.of(0.1),
            });
        }
        // Nothing may begin before the mashup does.
        for clip in &mut clips {
            let early = (-clip.at).max(0.0);
            clip.at += early;
            clip.from += early;
            clip.beats -= early;
        }
        gain.push((self.end + 4.0, gain.last().map_or(-90.0, |x| x.1)));
        Some(Lane {
            song,
            stem: if view.lead() == VOICE {
                Stem::Voice
            } else {
                Stem::Rest
            },
            lead: true,
            clips,
            gain,
            low_cut,
            high_cut: vec![(0.0, 20_000.0)],
            duck: 0.0,
        })
    }
}

fn effects(
    cells: &[Cell],
    starts: &[f64],
    parts: &[(usize, usize)],
    views: &[View; 2],
    wish: &Wish,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    for (n, (from, to)) in parts.iter().enumerate() {
        let (start, end) = (starts[*from], starts[*to]);
        let kind = cells[*from].slot.kind;
        let next = parts.get(n + 1).map(|part| &cells[part.0]);
        if let (Kind::Build, Some(next)) = (kind, next) {
            effects.push(Effect::Riser {
                at: end - 1.0,
                beats: (end - start).min(16.0) - 1.0,
            });
            let song = next.slot.music;
            if wish.chaos >= 0.25 && share(&[wish.seed, 21, n as u64]) < 0.45 + 0.4 * wish.chaos {
                if let Some(from) = views[song].details.snare {
                    effects.push(Effect::Roll {
                        song,
                        from,
                        at: end - 1.0,
                        beats: 7.0,
                    });
                }
            }
        }
        if kind == Kind::Drop {
            let (song, bar) = (cells[*from].slot.music, cells[*from].music);
            let deep = !views[song].has_bass.get(bar).copied().unwrap_or(false);
            effects.push(Effect::Impact { at: start, deep });
        }
        if kind == Kind::Break {
            effects.push(Effect::Fall {
                at: start,
                beats: 8.0,
            });
        }
        // The last word before a change of singer or before silence rings on.
        let last = &cells[*to - 1];
        let changes = next.is_none_or(|next| next.slot.voice != last.slot.voice);
        if let (Some(song), true) = (last.slot.voice, changes) {
            let view = &views[song];
            let bar = last.voice + last.slot.bars;
            if let (true, Some(exit)) = (view.details.sings, view.exits[bar]) {
                let at = end + exit.over;
                // Another singer who comes in right away should not have to fight it.
                let level = if next.is_some_and(|next| next.slot.voice.is_some()) {
                    -13.0
                } else {
                    -7.0
                };
                effects.push(Effect::Echo {
                    song,
                    at: at - 1.0,
                    beats: 1.1,
                    level,
                });
            }
        }
    }
    effects
}
