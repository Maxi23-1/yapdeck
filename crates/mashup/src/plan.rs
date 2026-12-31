//! The plan of a mashup: plain data that says what plays when, how fast, how high and how loud.

use crate::{
    arrange::{Backing, Cell, Moment, Search},
    cast::{casts, Cast, Stage},
    chance::share,
    cook::cook,
    dress::dress,
    ear::{listen, Heard},
    fit::shift_cost,
    lanes::Lanes,
    pulse::Pulse,
    quick,
    shape::{sections, slots, variants},
    study::{BASS, DRUMS, REST},
    wish::{Preset, Speed, Taste, Voices},
    Error, Source, Wish, MOST_SONGS,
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
    /// The hook, but without the weight of a drop.
    Chorus,
    Build,
    Drop,
    Break,
    /// Two singers trade.
    Duel,
    /// One song goes and the next one comes.
    Switch,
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
    /// Times as fast as it was, where that is furthest from how it was.
    pub speed: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub kind: Kind,
    /// Seconds.
    pub from: f64,
    pub to: f64,
    /// Whose voices, and whose drums and chords, as places among the sources.
    pub voices: Vec<usize>,
    pub drums: Option<usize>,
    pub music: Option<usize>,
    /// Beats in a minute.
    pub bpm: f64,
    /// 0 to 1.
    pub fit: f32,
    pub harmony: f32,
    /// Who does what in it, one after the other.
    pub turns: Vec<Turn>,
}

/// A stretch in which everybody keeps their part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    /// Seconds.
    pub from: f64,
    pub to: f64,
    pub voice: Option<usize>,
    pub drums: Option<usize>,
    pub bass: Option<usize>,
    pub music: Option<usize>,
}

/// How a stretch of a song is brought into the mashup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    /// Beat on beat.
    #[default]
    Tied,
    /// It begins on time and then keeps its own speed.
    Loose,
    /// It slows down until it stands still.
    Stops,
    /// Backwards.
    Back,
    /// A record that is pulled back, fast at first.
    Spin,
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
    #[serde(default)]
    pub way: Way,
}

/// What is done to a few bars of a lane, to make them something of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Look {
    /// Out of a telephone.
    Phone,
    /// From the far end of a hall that rings for long.
    Hall,
    /// A jet that flies through it.
    Jet,
    /// Slow waves.
    Waves,
    /// An old game console.
    Crush,
}

/// Where a look begins and ends, in beats.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub from: f64,
    pub to: f64,
    pub look: Look,
}

/// A value that moves in straight lines from one beat to another.
pub type Curve = Vec<(f64, f32)>;

/// One part of one song, and what is done to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lane {
    pub song: usize,
    /// Beats counted for each of its own: 0.5, 1 or 2.
    pub times: f32,
    pub stem: Stem,
    /// Whether it carries the melody that everything else makes room for.
    pub lead: bool,
    /// A voice that answers or goes along with the lead.
    pub guest: bool,
    /// Semitones on top of those of its song.
    pub tune: f32,
    /// How much a voice is spread to both sides, 0 to 1.
    pub wide: Curve,
    pub clips: Vec<Clip>,
    /// Decibels.
    pub gain: Curve,
    /// Everything below is taken out, in hertz. 20 is nothing.
    pub low_cut: Curve,
    /// Everything above is taken out, in hertz. 20,000 is nothing.
    pub high_cut: Curve,
    /// How much a voice pushes it aside, 0 to 1.
    pub duck: f32,
    #[serde(default)]
    pub spots: Vec<Spot>,
}

/// A sound that no song brings along. Moments are in beats, levels in decibels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Effect {
    /// Noise and a tone that rise until `at`.
    Riser { at: f64, beats: f64, level: f32 },
    /// A splash, with a deep hit below it.
    Impact { at: f64, deep: bool, level: f32 },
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
        level: f32,
    },
    /// The first chord of what comes next, backwards, until `at`. `from` is where it is in its
    /// song, in seconds.
    Swell {
        song: usize,
        from: f64,
        at: f64,
        beats: f64,
        level: f32,
    },
    /// A deep note that falls from `at` on.
    Sub { at: f64, beats: f64, level: f32 },
    /// A heart that beats faster and faster until `at`.
    Heart { at: f64, beats: f64, level: f32 },
    /// A siren that wails faster and faster until `at`.
    Siren { at: f64, beats: f64, level: f32 },
}

impl Effect {
    pub fn at(&self) -> f64 {
        match self {
            Self::Riser { at, .. }
            | Self::Impact { at, .. }
            | Self::Fall { at, .. }
            | Self::Echo { at, .. }
            | Self::Roll { at, .. }
            | Self::Swell { at, .. }
            | Self::Sub { at, .. }
            | Self::Heart { at, .. }
            | Self::Siren { at, .. } => *at,
        }
    }
}

/// Why the songs go together, or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    TempoClose,
    /// One counts twice as fast as the other.
    TempoDouble,
    TempoFar,
    /// Every part has the tempo that suits it.
    TempoChanges,
    KeysFit,
    /// They do after one was tuned up or down.
    KeysTuned,
    KeysClash,
    BothSing,
    OneSings,
    NobodySings,
    /// One song carries everything, and only short pieces of another one are heard.
    OneCarries,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Warning {
    /// The songs were not taken apart, so they only take turns.
    NoParts,
    UnsureBeat,
    ShortSong,
    /// One of the songs did not fit in.
    LeftOut,
    /// One of the songs is stretched so far that it is heard.
    FarTempo,
    /// Nobody sings in the song that was to have the lead.
    LeadSilent,
    /// The drums that were wanted are too weak, too fast or too slow for the others.
    BeatUnfit,
    /// Several voices were wanted, but only one can sing.
    OneVoice,
    /// The songs are too far from the tempo that was wanted.
    TempoBent,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub version: u32,
    pub seed: u64,
    /// Seconds.
    pub duration: f64,
    /// The tempo of most of it.
    pub bpm: f64,
    /// All tempos, with the beat at which each one begins.
    pub tempo: Vec<(f64, f64)>,
    pub key: Option<Key>,
    /// Those that are heard, by their place among the sources.
    pub used: Vec<usize>,
    /// What is done to each of the sources.
    pub songs: Vec<Change>,
    pub sections: Vec<Section>,
    pub lanes: Vec<Lane>,
    pub effects: Vec<Effect>,
    /// Beats in which a kick makes room for itself in the bass of another song.
    pub pump: Vec<(f64, f64)>,
    /// How loud the finished mix is, in LUFS.
    pub loud: f32,
    /// How much its sections differ in loudness, 1 for the usual.
    pub contrast: f32,
    /// How well the songs go together, 0 to 1.
    pub verdict: f32,
    pub reasons: Vec<Reason>,
    pub warnings: Vec<Warning>,
    /// What the drops were made of.
    pub drops: Vec<Moment>,
}

/// Goes up whenever the same wish gives something else. What is known about the songs has a version
/// of its own, see [`crate::DETAILS`].
pub const VERSION: u32 = 5;

/// Loudness that the music is brought to before the mix is mastered, in LUFS.
pub const LEVEL: f32 = -18.0;

impl Plan {
    pub fn pulse(&self) -> Pulse {
        Pulse::new(&self.tempo)
    }
}

/// How loud each kind of moment is meant to be, against the others.
pub fn mood(kind: Kind) -> f32 {
    match kind {
        Kind::Drop => 1.0,
        Kind::Final => 0.8,
        // A drop that is only as loud as the chorus before it is none.
        Kind::Chorus => -0.9,
        Kind::Duel => -1.0,
        Kind::Switch => -1.8,
        Kind::Verse => -2.2,
        Kind::Build => -2.8,
        Kind::Outro => -3.0,
        Kind::Intro => -4.0,
        Kind::Tease => -4.5,
        Kind::Break => -5.0,
    }
}

/// Casts that are tried, and how often the best results are repaired.
const TRIED: usize = 14;
const REPAIRS: usize = 4;
/// Skeletons that a promising cast is tried with.
const SKELETONS: usize = 4;

pub fn plan(
    sources: &[Source],
    wish: &Wish,
    mut progress: impl FnMut(f32) -> bool,
) -> Result<Plan, Error> {
    if sources.len() < 2 {
        return Err(Error::TooFew);
    }
    let sources = &sources[..sources.len().min(MOST_SONGS)];
    let count = sources.len() as f32;
    let mut details = Vec::new();
    for (n, source) in sources.iter().enumerate() {
        let known = source
            .study(&|_| true)
            .filter(|_| progress(0.2 * n as f32 / count));
        let known = known.ok_or(Error::Cancelled)?;
        if known.beats.len() < 40 {
            return Err(Error::NoBeat(n));
        }
        details.push(known);
    }
    let taste = wish.taste(sources.len());
    if sources.iter().any(|source| source.stems.is_none()) {
        let made = quick::plan(sources, &details, &taste);
        progress(1.0);
        return made;
    }
    let mut stage = Stage::new(sources, details, &taste);
    // Earlier versions are made again, to know what was in them.
    let earlier = &wish.avoid[wish.avoid.len().saturating_sub(3)..];
    let share = 0.8 / (earlier.len() as f32 * 0.5 + 1.0);
    let mut avoid: Vec<Moment> = Vec::new();
    for (n, seed) in earlier.iter().enumerate() {
        let taste = Taste {
            seed: *seed,
            ..taste.clone()
        };
        let mut go_on = |done: f32| progress(0.2 + share * 0.5 * (n as f32 + done));
        match compose(&mut stage, &taste, &avoid, 3, &mut go_on) {
            Ok(plan) => avoid.extend(plan.drops),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(_) => {}
        }
    }
    let begun = 1.0 - share;
    let mut go_on = |done: f32| progress(begun + share * done);
    let made = compose(&mut stage, &taste, &avoid, TRIED, &mut go_on)?;
    progress(1.0);
    Ok(made)
}

/// One finished plan, and all that is needed to make a better one of it.
struct Draft {
    cast: usize,
    variant: usize,
    cells: Vec<Cell>,
    plan: Plan,
    heard: Heard,
}

fn compose(
    stage: &mut Stage,
    taste: &Taste,
    avoid: &[Moment],
    tried: usize,
    go_on: &mut dyn FnMut(f32) -> bool,
) -> Result<Plan, Error> {
    let mut casts = casts(stage, taste);
    // A change of tempo is worth a try, even if it does not look best at first.
    if let Some(at) = casts.iter().position(|cast| cast.acts.len() > 1) {
        if at >= tried {
            let cast = casts.remove(at);
            casts.insert(tried - 1, cast);
        }
    }
    casts.truncate(tried);
    if casts.is_empty() {
        return Err(Error::NothingFits);
    }
    // Everybody may meet everybody else at some point.
    for cast in &casts {
        for act in &cast.acts {
            for scene in cast.scenes.iter().chain(&cast.bridges) {
                for song in 0..act.seats.len() {
                    if stage.sings(song) || scene.voice == Some(song) {
                        let (voice, music) =
                            (act.seats[song].player, act.seats[scene.music].player);
                        stage.meet(voice, music);
                        stage.meet(voice, voice);
                    }
                }
            }
            if !go_on(0.1) {
                return Err(Error::Cancelled);
            }
        }
    }
    let stage = &*stage;
    let make = |at: usize, variant: usize, banned: &[[usize; 4]]| -> Option<Draft> {
        let cast = &casts[at];
        let parts = sections(taste, cast, variant);
        let slots = slots(&parts, stage, cast, taste);
        let mut singers: Vec<usize> = slots.iter().filter_map(|slot| slot.voice).collect();
        singers.sort_unstable();
        singers.dedup();
        let search = Search {
            stage,
            cast,
            seed: taste.seed,
            chaos: taste.chaos,
            energy: taste.energy,
            woven: taste.is_woven(),
            mixed: taste.preset != Preset::Medley,
            lends: taste.beat.is_none(),
            avoid,
            banned,
            // Now and then it begins with something else than a song itself does.
            opens: share(&[taste.seed, 83, variant as u64]) < 0.8,
            several: singers.len() > 1,
            turn: match (taste.preset, taste.weave) {
                (Preset::Duel, _) => 4,
                _ => 8,
            },
        };
        let (cells, fit) = search.fill(&slots)?;
        let mut plan = write_down(stage, cast, taste, &cells);
        let mut heard = listen(stage, &plan, taste.preset != Preset::Medley);
        // Some variety between versions that are equally good.
        let luck = share(&[taste.seed, 81, variant as u64]) * 0.12;
        heard.score += 0.6 * fit + 0.4 * cast.score + luck - selfish(stage, cast, taste, &cells);
        judge(&mut plan, &heard, taste);
        Some(Draft {
            cast: at,
            variant,
            cells,
            plan,
            heard,
        })
    };

    let mut drafts: Vec<Draft> = Vec::new();
    for at in 0..casts.len() {
        let mut singers: Vec<_> = casts[at].scenes.iter().filter_map(|s| s.voice).collect();
        singers.sort_unstable();
        singers.dedup();
        let count = variants(taste, singers.len());
        // The most promising ones get to try several skeletons, which are others for every seed.
        let first = (share(&[taste.seed, 82, at as u64]) * count as f32) as usize;
        let tries = if at < 4 { count.min(SKELETONS) } else { 1 };
        for n in 0..tries {
            drafts.extend(make(at, (first + n) % count, &[]));
            let done = (at as f32 + n as f32 / tries as f32) / casts.len() as f32;
            if !go_on(0.1 + 0.6 * done) {
                return Err(Error::Cancelled);
            }
        }
    }
    // Whatever else is good about it: one song alone for long is no mashup.
    let is_medley = taste.preset == Preset::Medley;
    let better = |a: &Draft, b: &Draft| {
        let lonely = |draft: &Draft| !is_medley && !draft.heard.lonely.is_empty();
        let first = lonely(a).cmp(&lonely(b));
        first.then(b.heard.score.total_cmp(&a.heard.score))
    };
    drafts.sort_by(better);
    drafts.truncate(REPAIRS);
    // Where voice and music rub after all, something else has to take their place.
    for (n, draft) in drafts.iter_mut().enumerate() {
        let mut banned: Vec<[usize; 4]> = Vec::new();
        for _ in 0..3 {
            let bad = draft.heard.clashes(&draft.cells);
            if bad.is_empty() {
                break;
            }
            banned.extend(bad);
            if let Some(other) = make(draft.cast, draft.variant, &banned) {
                if better(&other, draft).is_lt() {
                    *draft = other;
                }
            }
        }
        if !go_on(0.7 + 0.3 * (n + 1) as f32 / REPAIRS as f32) {
            return Err(Error::Cancelled);
        }
    }
    drafts.sort_by(better);
    let best = drafts.into_iter().next().ok_or(Error::NothingFits)?;
    if tried < TRIED {
        // Only its drops are wanted.
        return Ok(best.plan);
    }
    let base = Lanes::new(stage, &casts[best.cast], taste, &best.cells);
    let (mut plan, heard) = cook(&base, best.plan);
    judge(&mut plan, &heard, taste);
    Ok(plan)
}

/// What it costs that somebody who could sing hardly does. If nobody was asked for, those who like
/// both songs want to hear both.
fn selfish(stage: &Stage, cast: &Cast, taste: &Taste, cells: &[Cell]) -> f32 {
    /// Share of all that is sung which nobody should fall short of.
    const LEAST: f32 = 0.25;
    let can_sing = |song: &usize| {
        let seats = cast.acts.iter().map(|act| &act.seats[*song]);
        stage.sings(*song) && seats.clone().any(|seat| seat.can_sing())
    };
    let songs: Vec<usize> = (0..stage.sources.len()).filter(can_sing).collect();
    let is_free = !matches!(taste.voices, Some(Voices::One | Voices::None)) && taste.lead.is_none();
    if songs.len() < 2 || !is_free || taste.preset == Preset::Medley {
        return 0.0;
    }
    let mut sung = [0.0f32; MOST_SONGS];
    for cell in cells {
        if let Some(voice) = cell.slot.voice {
            sung[stage.players[voice].song] += cell.slot.bars as f32;
        }
    }
    let all: f32 = sung.iter().sum::<f32>().max(1.0);
    let least = LEAST * 2.0 / songs.len() as f32;
    let short = songs
        .iter()
        .map(|song| (1.0 - sung[*song] / all / least).max(0.0));
    0.2 * short.fold(0.0, f32::max)
}

fn write_down(stage: &Stage, cast: &Cast, taste: &Taste, cells: &[Cell]) -> Plan {
    let base = Lanes::new(stage, cast, taste, cells);
    let mut lanes = Vec::new();
    for player in 0..stage.players.len() {
        lanes.extend(base.voice(player));
        for part in [DRUMS, BASS, REST] {
            lanes.extend(base.music(player, part));
        }
    }
    let dressed = dress(&base, lanes);
    let end = base.end();
    let song = |player: usize| stage.players[player].song;
    let mut used: Vec<usize> = dressed.lanes.iter().map(|lane| lane.song).collect();
    used.sort_unstable();
    used.dedup();

    let sections: Vec<Section> = base
        .spans
        .iter()
        .zip(&base.bpms)
        .map(|(span, bpm)| {
            let cells = &cells[span.first..span.last];
            let first = &cells[0];
            let share = 1.0 / cells.len() as f32;
            let mut voices: Vec<usize> = Vec::new();
            for cell in cells {
                let singer = cell.slot.voice.filter(|player| base.view(*player).sings);
                if let Some(singer) = singer.map(song).filter(|singer| !voices.contains(singer)) {
                    voices.push(singer);
                }
            }
            let source = |part: usize| cells.iter().find_map(|cell| base.heard(cell, part));
            let mut turns: Vec<Turn> = Vec::new();
            for (cell, at) in cells.iter().zip(base.starts[span.first..].windows(2)) {
                // What is silent just now is not shown, whoever it belongs to.
                let plays = |part: usize| base.heard(cell, part).map(song);
                let lead = cell.slot.voice;
                let voice = lead.filter(|player| base.view(*player).sings);
                // An instrument may have the lead as well.
                let melody = lead.filter(|_| voice.is_none());
                let turn = Turn {
                    from: base.pulse.time(at[0]),
                    to: base.pulse.time(at[1]),
                    voice: voice.map(song),
                    drums: plays(DRUMS),
                    bass: plays(BASS),
                    music: melody.map(song).or_else(|| plays(REST)),
                };
                let who = |turn: &Turn| (turn.voice, turn.drums, turn.bass, turn.music);
                match turns.last_mut().filter(|last| who(last) == who(&turn)) {
                    Some(last) => last.to = turn.to,
                    None => turns.push(turn),
                }
            }
            Section {
                kind: span.kind,
                from: base.pulse.time(span.from),
                to: base.pulse.time(span.to),
                voices,
                drums: source(DRUMS).map(song),
                music: source(REST).or(first.slot.voice).or(source(BASS)).map(song),
                bpm: *bpm,
                fit: cells
                    .iter()
                    .map(|cell| cell.fit * share)
                    .sum::<f32>()
                    .clamp(0.0, 1.0),
                harmony: cells.iter().map(|cell| cell.harmony * share).sum(),
                turns,
            }
        })
        .collect();

    // Whoever plays first stays in tune, and the others adapt.
    let lead = song(cells[0].slot.music);
    let reference = stage.sources[lead].song.tuning;
    let songs = stage
        .sources
        .iter()
        .enumerate()
        .map(|(n, source)| {
            let off = (reference - source.song.tuning) / 100.0;
            // As far as it goes in any section that it has a part in.
            let has_part = |cell: &Cell| {
                let players = [cell.slot.music, cell.slot.drums];
                let mut players = players.into_iter().chain(cell.slot.voice);
                players.any(|player| song(player) == n)
            };
            let most = (0..base.spans.len())
                .filter(|at| {
                    let span = &base.spans[*at];
                    cells[span.first..span.last].iter().any(has_part)
                })
                .map(|at| base.off(at, n))
                .max_by(|a, b| a.abs().total_cmp(&b.abs()));
            Change {
                id: source.id.clone(),
                title: source.title.clone(),
                pitch: cast.shifts[n] as f32 + if off.abs() > 0.08 { off } else { 0.0 },
                speed: most.unwrap_or(0.0).exp(),
            }
        })
        .collect();

    let mut lengths: Vec<(f64, f64)> = Vec::new();
    for (span, bpm) in base.spans.iter().zip(&base.bpms) {
        let long = (span.to - span.from) / bpm;
        match lengths.iter_mut().find(|length| length.0 == *bpm) {
            Some(length) => length.1 += long,
            None => lengths.push((*bpm, long)),
        }
    }
    let usual = lengths.iter().max_by(|a, b| a.1.total_cmp(&b.1));
    let bpm = usual.map_or(base.bpms[0], |x| x.0);

    let pump = cells
        .iter()
        .zip(base.starts.windows(2))
        .filter(|(cell, _)| {
            let (drums, bass) = (base.source(cell, DRUMS), base.source(cell, BASS));
            drums.zip(bass).is_some_and(|(a, b)| a.0 != b.0)
        })
        .map(|(_, at)| (at[0], at[1]))
        .collect();
    let drops = cells
        .iter()
        .filter(|cell| cell.slot.kind == Kind::Drop)
        .flat_map(|cell| {
            let voice = cell.slot.voice.map(|p| (true, song(p), cell.voice));
            voice
                .into_iter()
                .chain([(false, song(cell.slot.music), cell.music)])
        })
        .collect();

    let (reasons, warnings) = notes(stage, cast, taste, cells, &used, &dressed.heard, bpm);
    let key = stage.sources[lead].song.key;
    Plan {
        version: VERSION,
        seed: taste.seed,
        duration: base.pulse.time(end) + base.rings(),
        bpm,
        tempo: base.tempo.clone(),
        key: key.map(|key| key.shifted(cast.shifts[lead])),
        used,
        songs,
        sections,
        lanes: dressed.lanes,
        effects: dressed.effects,
        pump,
        loud: -12.5 + 4.0 * taste.energy,
        // Calm ones have no sudden loud parts.
        contrast: (0.4 + 1.2 * taste.energy).min(0.8 + 0.4 * taste.energy),
        verdict: 0.0,
        reasons,
        warnings,
        drops,
    }
}

/// What there is to say about it.
fn notes(
    stage: &Stage,
    cast: &Cast,
    taste: &Taste,
    cells: &[Cell],
    used: &[usize],
    pieces: &[usize],
    bpm: f64,
) -> (Vec<Reason>, Vec<Warning>) {
    let song = |player: usize| stage.players[player].song;
    let mut singers: Vec<usize> = Vec::new();
    let mut players: Vec<usize> = Vec::new();
    let mut most = 0.0f32;
    for cell in cells {
        let seats = &cast.acts[cell.slot.act].seats;
        let voice = cell.slot.voice.map(song);
        singers.extend(voice.filter(|song| stage.sings(*song)));
        for part in [song(cell.slot.music), song(cell.slot.drums)]
            .into_iter()
            .chain(voice)
        {
            players.push(part);
            if !seats[part].is_cut() {
                most = most.max(seats[part].off.abs());
            }
        }
    }
    singers.sort_unstable();
    singers.dedup();
    players.sort_unstable();
    players.dedup();
    let only_pieces = pieces.iter().any(|song| !players.contains(song));

    let own: Vec<f64> = used
        .iter()
        .filter_map(|song| {
            stage
                .players
                .iter()
                .find(|p| p.song == *song && p.view.times == 1.0)
        })
        .map(|player| player.bpm)
        .collect();
    let slowest = own.iter().copied().fold(f64::MAX, f64::min);
    let apart = own
        .iter()
        .map(|bpm| (bpm / slowest).ln())
        .fold(0.0, f64::max);
    let mut reasons = Vec::new();
    let counted = |cell: &Cell| {
        let players = [cell.slot.music, cell.slot.drums];
        let mut players = players.into_iter().chain(cell.slot.voice);
        players.any(|player| stage.players[player].view.times != 1.0)
    };
    let changes = cells
        .windows(2)
        .any(|pair| pair[0].slot.act != pair[1].slot.act);
    if changes {
        reasons.push(Reason::TempoChanges);
    } else if only_pieces || used.len() == 1 {
        reasons.push(Reason::TempoFar);
        reasons.push(Reason::OneCarries);
    } else if cells.iter().any(counted) {
        reasons.push(Reason::TempoDouble);
    } else if apart < 0.07 {
        reasons.push(Reason::TempoClose);
    } else if apart > 0.15 {
        reasons.push(Reason::TempoFar);
    }

    // A song over itself says nothing about how the songs go together.
    let mixed: Vec<&Cell> = cells
        .iter()
        .filter(|cell| {
            cell.slot
                .voice
                .is_some_and(|voice| voice != cell.slot.music)
        })
        .collect();
    if !mixed.is_empty() {
        let harmony = mixed.iter().map(|cell| cell.harmony).sum::<f32>() / mixed.len() as f32;
        let forced = mixed
            .iter()
            .filter(|cell| cell.backing == Backing::Bass)
            .count();
        let shifts = || used.iter().map(|song| cast.shifts[*song]);
        reasons.push(if harmony < 0.5 || forced * 3 > mixed.len() {
            Reason::KeysClash
        } else if shifts().max() != shifts().min() {
            Reason::KeysTuned
        } else {
            Reason::KeysFit
        });
    }
    reasons.push(match singers.len() {
        0 => Reason::NobodySings,
        1 => Reason::OneSings,
        _ => Reason::BothSing,
    });

    let mut warnings = Vec::new();
    if stage.sources.iter().any(|source| source.song.sure < 0.4) {
        warnings.push(Warning::UnsureBeat);
    }
    if stage
        .players
        .iter()
        .any(|p| p.view.times == 1.0 && p.view.len() < 32)
    {
        warnings.push(Warning::ShortSong);
    }
    if most > 0.13 {
        warnings.push(Warning::FarTempo);
    }
    if used.len() < stage.sources.len() {
        warnings.push(Warning::LeftOut);
    }
    if taste.lead.is_some_and(|song| !stage.sings(song)) {
        warnings.push(Warning::LeadSilent);
    }
    let beat = |cell: &Cell| Some(song(cell.slot.drums)) == taste.beat;
    if taste.beat.is_some() && !cells.iter().all(beat) {
        warnings.push(Warning::BeatUnfit);
    }
    let several = matches!(taste.voices, Some(Voices::Turns | Voices::Together));
    let voices = pieces.iter().chain(&singers).copied();
    let voices: std::collections::HashSet<usize> = voices.collect();
    if several && taste.preset != Preset::Medley && voices.len() < 2 {
        warnings.push(Warning::OneVoice);
    }
    let bent = match taste.tempo {
        Some(Speed::Slow) => bpm > 104.0,
        Some(Speed::Middle) => !(92.0..=130.0).contains(&bpm),
        Some(Speed::Fast) => bpm < 118.0,
        None => false,
    };
    if bent {
        warnings.push(Warning::TempoBent);
    }
    (reasons, warnings)
}

/// How well the songs go together, from what is heard and what had to be done to them.
fn judge(plan: &mut Plan, heard: &Heard, taste: &Taste) {
    let mixed: Vec<f32> = plan
        .sections
        .iter()
        .map(|section| section.harmony)
        .collect();
    let harmony = mixed.iter().sum::<f32>() / mixed.len().max(1) as f32;
    let tuned = plan
        .used
        .iter()
        .map(|song| shift_cost(plan.songs[*song].pitch.round() as i32, true))
        .fold(0.0, f32::max);
    let mut verdict = 1.0
        - 1.6 * (0.72 - harmony).max(0.0)
        - 0.3 * heard.strain
        - 0.8 * (heard.clash - 0.5).max(0.0)
        - 0.6 * tuned;
    if taste.preset != Preset::Medley {
        let least = if taste.is_woven() { 0.8 } else { 0.5 };
        verdict -= 0.5 * (least - heard.mixed).max(0.0);
    }
    for reason in &plan.reasons {
        verdict -= match reason {
            Reason::TempoChanges => 0.2,
            Reason::OneCarries => 0.35,
            Reason::KeysClash => 0.2,
            _ => 0.0,
        };
    }
    for warning in &plan.warnings {
        verdict -= match warning {
            Warning::LeftOut => 0.2,
            Warning::UnsureBeat | Warning::ShortSong => 0.1,
            _ => 0.0,
        };
    }
    plan.verdict = verdict.clamp(0.05, 1.0);
}
