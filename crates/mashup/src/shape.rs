//! The skeleton of a mashup: which kind of moment follows which, for how long and with whom.

use crate::{
    arrange::Slot,
    cast::{Cast, Stage},
    chance::share,
    plan::Kind,
    study::{BASS, DRUMS, REST},
    wish::{DropKind, Preset, Taste, Weave},
};

/// Which of the two lists of a [`Cast`] it is taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Scene(usize),
    Bridge(usize),
}

/// When somebody sings in a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sung {
    Nobody,
    All,
    /// After so many bars.
    From(usize),
    /// Only for so many bars.
    Until(usize),
    /// Two singers, who change places after so many bars.
    Turns(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: Kind,
    pub bars: usize,
    pub who: Who,
    pub sung: Sung,
}

fn part(kind: Kind, bars: usize, scene: usize, sung: Sung) -> Part {
    Part {
        kind,
        bars,
        who: Who::Scene(scene),
        sung,
    }
}

/// How many skeletons there are to choose from.
pub fn variants(taste: &Taste, singers: usize) -> usize {
    match taste.preset {
        // The last ones are for singers who trade.
        Preset::Auto if singers > 1 => 8,
        Preset::Auto => 6,
        Preset::Vocal | Preset::Party | Preset::Chill | Preset::Festival => 3,
        Preset::Duel => 2,
        _ => 1,
    }
}

/// One of the skeletons for `scenes` pairs of singer and band, at its full length.
fn skeleton(taste: &Taste, variant: usize, scenes: usize) -> Vec<Part> {
    use {Kind::*, Sung::*};
    let more = 2..scenes.max(2);
    let mut parts = Vec::new();
    let mut add = |kind, bars, scene: usize, sung| parts.push(part(kind, bars, scene, sung));
    match (taste.preset, variant) {
        // Verse, build-up and drop, and the same again with changed places.
        (Preset::Auto, 0) => {
            add(Intro, 8, 0, Nobody);
            for scene in 0..scenes.max(2) {
                if scene > 0 {
                    add(Break, 8, scene, All);
                }
                add(Verse, if scene < 2 { 16 } else { 8 }, scene, All);
                add(Build, 8, scene, All);
                add(Drop, 16, scene, All);
            }
            add(Final, 16, 1, Turns(8));
            add(Outro, 8, 1, All);
        }
        // A voice almost alone, then a whole verse, and the drop when everybody is there.
        (Preset::Auto, 1) => {
            add(Break, 8, 0, All);
            add(Verse, 16, 0, All);
            add(Build, 8, 0, All);
            add(Drop, 16, 0, All);
            add(Verse, 16, 1, All);
            add(Chorus, 8, 1, All);
            for scene in more {
                add(Verse, 8, scene, All);
                add(Chorus, 8, scene, All);
            }
            add(Break, 8, 0, All);
            add(Build, 8, 1, Until(4));
            add(Drop, 16, 1, All);
            add(Outro, 8, 0, All);
        }
        // A song like on the radio, whose drop comes late.
        (Preset::Auto, 2) => {
            add(Intro, 8, 0, Nobody);
            add(Verse, 16, 0, All);
            add(Chorus, 16, 0, All);
            add(Verse, 16, 1, All);
            add(Build, 8, 1, All);
            add(Drop, 16, 1, All);
            for scene in more {
                add(Verse, 8, scene, All);
                add(Chorus, 8, scene, All);
            }
            add(Break, 8, 0, All);
            add(Build, 8, 0, Until(4));
            add(Drop, 16, 0, All);
            add(Outro, 8, 1, All);
        }
        // The drops belong to the music: nobody sings when they land.
        (Preset::Auto, 3) => {
            add(Intro, 8, 0, Nobody);
            add(Verse, 16, 0, All);
            add(Build, 8, 0, Until(4));
            add(Drop, 16, 0, From(8));
            add(Verse, 16, 1, All);
            add(Build, 8, 1, Until(4));
            add(Drop, 16, 1, From(8));
            for scene in more {
                add(Break, 8, scene, All);
                add(Build, 8, scene, Until(4));
                add(Drop, 16, scene, From(8));
            }
            add(Break, 8, 0, All);
            add(Final, 16, 0, All);
            add(Outro, 8, 0, Nobody);
        }
        // It takes its time, and everything leads to one huge drop.
        (Preset::Auto, 4) => {
            add(Intro, 8, 0, Nobody);
            add(Verse, 16, 0, All);
            add(Break, 8, 1, All);
            add(Chorus, 16, 1, All);
            for scene in more {
                add(Verse, 8, scene, All);
                add(Chorus, 8, scene, All);
            }
            add(Break, 8, 0, All);
            add(Build, 16, 0, Until(8));
            add(Drop, 24, 0, All);
            add(Final, 16, 1, All);
            add(Outro, 8, 1, All);
        }
        // Chorus into chorus: one song hands over to the other while everything keeps moving.
        (Preset::Auto, 5) => {
            add(Intro, 8, 0, Nobody);
            add(Verse, 8, 0, All);
            add(Chorus, 16, 0, All);
            add(Switch, 8, 1, All);
            add(Chorus, 16, 1, All);
            for scene in more {
                add(Switch, 8, scene, All);
                add(Chorus, 16, scene, All);
            }
            add(Break, 8, 0, All);
            add(Build, 8, 0, All);
            add(Drop, 16, 1, All);
            add(Final, 16, 0, All);
            add(Outro, 8, 0, All);
        }
        // Both singers from the beginning.
        (Preset::Auto, 6) => {
            add(Intro, 8, 0, Nobody);
            add(Duel, 16, 0, Turns(8));
            add(Chorus, 8, 0, All);
            add(Build, 8, 0, All);
            add(Drop, 16, 0, All);
            add(Break, 8, 1, All);
            for scene in more {
                add(Verse, 8, scene, All);
                add(Chorus, 8, scene, All);
            }
            add(Duel, 16, 1, Turns(8));
            add(Build, 8, 1, All);
            add(Drop, 16, 1, All);
            add(Outro, 8, 1, All);
        }
        // Calm at first, and in the end the two trade over the biggest moment.
        (Preset::Auto, _) => {
            add(Break, 8, 0, All);
            add(Verse, 16, 0, All);
            add(Chorus, 16, 0, All);
            add(Break, 8, 1, All);
            add(Build, 8, 1, All);
            add(Drop, 16, 1, All);
            for scene in more {
                add(Verse, 8, scene, All);
                add(Chorus, 8, scene, All);
            }
            add(Verse, 8, 0, All);
            add(Final, 16, 0, Turns(8));
            add(Outro, 8, 1, All);
        }
        (Preset::Vocal, variant) => {
            if variant == 1 {
                add(Break, 8, 0, All);
            } else {
                add(Intro, 8, 0, Nobody);
            }
            add(Verse, 16, 0, All);
            add(Chorus, 16, 0, All);
            for scene in 1..scenes.max(2) {
                add(Verse, 16, scene, All);
                add(if variant == 2 { Final } else { Chorus }, 16, scene, All);
            }
            add(Break, 8, 0, All);
            add(Build, 4, 0, All);
            add(Drop, 16, 0, All);
            add(Outro, 8, 0, All);
        }
        (Preset::Duel, variant) => {
            add(Intro, 8, 0, Nobody);
            if variant == 1 {
                add(Verse, 8, 0, All);
                add(Verse, 8, 1, All);
            }
            add(Duel, 16, 0, Turns(8));
            add(Build, 8, 0, Until(4));
            add(Drop, 16, 0, Turns(8));
            for scene in 1..scenes.max(2) {
                add(Break, 8, scene, All);
                add(Duel, 16, scene, Turns(4));
                add(Build, 8, scene, Until(4));
                add(Drop, 16, scene, Turns(8));
            }
            add(Final, 8, 0, Turns(4));
            add(Outro, 8, 0, All);
        }
        (Preset::Party, variant) => {
            add(Intro, 8, 0, Nobody);
            if variant == 1 {
                add(Tease, 4, 0, All);
            } else {
                add(Verse, 8, 0, All);
            }
            add(Build, 8, 0, Until(4));
            add(Drop, 16, 0, All);
            for scene in 1..scenes.max(2) {
                add(Verse, 8, scene, All);
                add(Build, 4, scene, Nobody);
                add(Drop, 16, scene, if variant == 2 { From(8) } else { All });
            }
            add(Break, 4, 0, All);
            add(Build, 4, 0, Nobody);
            add(Drop, 16, 0, Turns(8));
            add(Final, 8, 1, All);
            add(Outro, 8, 1, All);
        }
        (Preset::Festival, variant) => {
            if variant == 1 {
                add(Break, 8, 0, All);
            } else {
                add(Intro, 8, 0, Nobody);
            }
            add(Verse, 8, 0, All);
            for scene in 0..scenes.max(2) {
                if scene > 0 {
                    add(Break, 16, scene, All);
                }
                add(Build, 16, scene, Until(8));
                let sung = if variant == 2 && scene > 0 {
                    All
                } else {
                    From(8)
                };
                add(Drop, 16, scene, sung);
            }
            add(Final, 8, 1, All);
            add(Outro, 8, 1, All);
        }
        (Preset::Chill, variant) => {
            if variant == 2 {
                add(Break, 8, 0, All);
            } else {
                add(Intro, 8, 0, Nobody);
            }
            for scene in 0..scenes.max(2) {
                if scene > 0 || variant == 1 {
                    add(Break, 8, scene, All);
                }
                add(Verse, 16, scene, All);
                add(Chorus, 16, scene, All);
            }
            add(Outro, 8, 1, All);
        }
        (Preset::Medley, _) => {
            add(Intro, 8, 0, Nobody);
            add(Verse, 8, 0, All);
            for scene in 0..scenes {
                if scene > 0 {
                    parts.push(Part {
                        who: Who::Bridge(scene - 1),
                        ..part(Switch, 8, 0, All)
                    });
                }
                parts.push(part(Drop, 16, scene, All));
            }
            parts.push(part(Outro, 8, scenes - 1, All));
        }
        (Preset::Short, _) => {
            add(Build, 4, 0, All);
            add(Drop, 8, 0, All);
            add(Verse, 8, 1, All);
            add(Build, 4, 1, All);
            add(Drop, 16, 1, All);
            add(Outro, 4, 1, All);
        }
    }
    parts
}

/// Makes as many drops as were asked for, and leaves the later ones if there are too many.
fn drops(parts: &mut Vec<Part>, wanted: usize) {
    let count = |parts: &[Part]| parts.iter().filter(|part| part.kind == Kind::Drop).count();
    while count(parts) > wanted {
        let Some(at) = parts.iter().position(|part| part.kind == Kind::Drop) else {
            return;
        };
        parts[at].kind = Kind::Chorus;
        if at > 0 && parts[at - 1].kind == Kind::Build {
            parts[at - 1].kind = Kind::Verse;
            parts[at - 1].sung = Sung::All;
        }
    }
    while count(parts) < wanted {
        let chorus = parts.iter().rposition(|part| part.kind == Kind::Chorus);
        let (at, who) = match chorus {
            Some(at) => (at, parts[at].who),
            None => {
                // One more round before the end.
                let end = |part: &Part| matches!(part.kind, Kind::Final | Kind::Outro);
                let at = parts.iter().position(end).unwrap_or(parts.len());
                let who = parts.first().map_or(Who::Scene(0), |part| part.who);
                parts.insert(at, part(Kind::Drop, 16, 0, Sung::All));
                (at, who)
            }
        };
        parts[at].kind = Kind::Drop;
        parts[at].who = who;
        if at == 0 || parts[at - 1].kind != Kind::Build {
            let build = Part {
                who,
                ..part(Kind::Build, 8, 0, Sung::Until(4))
            };
            parts.insert(at, build);
        }
    }
}

/// It drops, takes it back, and drops once more with the other song.
fn double(parts: &mut Vec<Part>, scenes: usize) {
    let Some(at) = parts.iter().rposition(|part| part.kind == Kind::Drop) else {
        return;
    };
    let first = parts[at];
    let Who::Scene(scene) = first.who else { return };
    parts[at].bars = 8;
    parts.insert(at + 1, part(Kind::Build, 4, scene, Sung::Nobody));
    let bars = first.bars.saturating_sub(8).max(8);
    let again = part(Kind::Drop, bars, (scene + 1) % scenes, first.sung);
    parts.insert(at + 2, again);
}

/// What a section can be cut down to, and how much it would be missed.
fn shorter(part: &Part, preset: Preset) -> Option<(usize, f32)> {
    use Kind::*;
    let build = if preset == Preset::Festival { 0.3 } else { 0.0 };
    let is_short = preset == Preset::Short;
    Some(match (part.kind, part.bars) {
        (Outro, 4) if is_short => (0, 0.9),
        (Drop, 8) if is_short => (4, 1.1),
        (Intro, 8) => (4, 0.45),
        (Intro, _) => (0, 0.9),
        (Outro, 8) => (4, 0.58),
        (Final, 16) => (8, 0.2),
        (Final, _) => (0, 0.45),
        (Break, 16) => (8, 0.25),
        (Break, 8) => (4, 0.57),
        (Break | Tease, _) => (0, 0.95),
        (Verse, 24) => (16, 0.05),
        (Verse, 16) => (8, 0.3),
        (Verse, 8) => (4, 0.8),
        (Verse, _) => (0, 1.0),
        (Build, 16) => (8, 0.4 + build),
        (Build, 8) => (4, 0.35 + build),
        (Chorus, 24) | (Drop, 24) => (16, 0.1),
        (Chorus, 16) => (8, 0.55),
        (Drop, 16) => (8, 0.6),
        (Duel, 16) => (8, 0.4),
        (Switch, 8) => (4, 0.5),
        _ => return None,
    })
}

fn longer(part: &Part) -> Option<(usize, f32)> {
    use Kind::*;
    Some(match (part.kind, part.bars) {
        (Verse, 4) | (Build, 4) => (8, 0.2),
        (Verse, 8) | (Drop, 8) | (Chorus, 8) | (Duel, 8) => (16, 0.3),
        (Intro | Outro | Break, 4) => (8, 0.25),
        (Verse, 16) => (24, 0.6),
        (Drop | Chorus, 16) => (24, 0.7),
        _ => return None,
    })
}

/// Seconds that everybody gets to arrive before the first drop.
fn patience(taste: &Taste) -> f64 {
    let (share, most) = match taste.preset {
        Preset::Short => return 0.0,
        Preset::Party => (0.12, 20.0),
        _ => (0.2, 34.0),
    };
    (taste.seconds * share).min(most)
}

/// Seconds before the first drop. Nothing if there is none.
fn lead_in(parts: &[Part], seconds: &dyn Fn(&Part) -> f64) -> Option<f64> {
    let drop = parts.iter().position(|part| part.kind == Kind::Drop)?;
    Some(parts[..drop].iter().map(seconds).sum())
}

/// Brings it to about the length that is wanted.
fn fit(parts: &mut Vec<Part>, taste: &Taste, seconds: &dyn Fn(&Part) -> f64) {
    let total = |parts: &[Part]| parts.iter().map(seconds).sum::<f64>();
    let pick = |parts: &[Part], change: &dyn Fn(&Part) -> Option<(usize, f32)>| {
        let begins = lead_in(parts, seconds);
        let drop = parts.iter().position(|part| part.kind == Kind::Drop);
        let options = parts.iter().enumerate().filter_map(|(at, part)| {
            let (bars, pain) = change(part)?;
            // Nobody should be hit by a drop before they know what they are listening to.
            let gone = seconds(part) - seconds(&Part { bars, ..*part });
            let is_before = drop.is_some_and(|drop| at < drop);
            let hurries = begins.is_some_and(|begins| begins - gone < patience(taste));
            if gone > 0.0 && is_before && hurries {
                return None;
            }
            // Of two that are alike, the later one is missed less.
            Some((at, bars, pain - at as f32 * 1e-3))
        });
        options.min_by(|a, b| a.2.total_cmp(&b.2))
    };
    while total(parts) > taste.seconds * 1.08 {
        let Some((at, bars, pain)) = pick(parts, &|part| shorter(part, taste.preset)) else {
            break;
        };
        // Rather one round less than nothing but crumbs.
        let hits: Vec<usize> = (0..parts.len())
            .filter(|at| matches!(parts[*at].kind, Kind::Drop | Kind::Chorus))
            .collect();
        if pain > 0.5 && hits.len() > 2 && taste.drops.is_none() && taste.preset != Preset::Medley {
            // The only drop has to stay.
            let is_drop = |hit: usize| parts[hits[hit]].kind == Kind::Drop;
            let several = (0..hits.len()).filter(|hit| is_drop(*hit)).count() > 1;
            let last = (1..hits.len()).rfind(|hit| several || !is_drop(*hit));
            if let Some(hit) = last {
                parts.drain(hits[hit - 1] + 1..=hits[hit]);
                continue;
            }
        }
        let sung = parts[at].sung;
        parts[at].sung = match sung {
            Sung::From(_) | Sung::Until(_) if bars < 8 => Sung::Nobody,
            Sung::From(from) => Sung::From(from.min(bars / 2)),
            Sung::Until(to) => Sung::Until(to.min(bars / 2)),
            Sung::Turns(turn) => Sung::Turns(turn.min(bars / 2).max(2)),
            sung => sung,
        };
        parts[at].bars = bars;
        // Without what it leads to, a build-up is only a disappointment.
        if bars == 0 && at > 0 && parts[at - 1].kind == Kind::Build {
            parts[at - 1].bars = 0;
        }
        parts.retain(|part| part.bars > 0);
    }
    for _ in 0..40 {
        if total(parts) >= taste.seconds * 0.92 {
            break;
        }
        if let Some((at, bars, _)) = pick(parts, &longer) {
            parts[at].bars = bars;
            continue;
        }
        // Everything is as long as it can be, so there is another round.
        let round = parts
            .iter()
            .position(|part| matches!(part.kind, Kind::Drop | Kind::Chorus))
            .map_or(0, |at| at + 1);
        let next = parts[round..]
            .iter()
            .position(|part| matches!(part.kind, Kind::Drop | Kind::Chorus));
        let Some(next) = next else { break };
        let mut again = parts[round..=round + next].to_vec();
        if taste.drops.is_some() {
            drops(&mut again, 0);
        }
        let at = round + next + 1;
        parts.splice(at..at, again);
    }
}

/// Seconds without a voice after which everybody waits for one.
pub const QUIET: f64 = 26.0;

/// A build-up and its drop may do without a voice, but not for so long that everybody forgets that
/// somebody was singing.
fn waits(parts: &mut [Part], seconds: &dyn Fn(&Part) -> f64) {
    for at in 1..parts.len() {
        let (last, next) = (parts[at - 1], parts[at]);
        let mut before = match last.sung {
            Sung::Nobody => last.bars,
            Sung::Until(to) => last.bars.saturating_sub(to),
            _ => continue,
        };
        let Sung::From(mut after) = next.sung else {
            continue;
        };
        if last.kind != Kind::Build {
            continue;
        }
        while before as f64 * seconds(&last) + after as f64 * seconds(&next) > QUIET {
            if before > 4 {
                before -= 4;
            } else if after > 4 {
                after -= 4;
            } else {
                break;
            }
        }
        if before < last.bars {
            parts[at - 1].sung = Sung::Until(last.bars - before);
        }
        parts[at].sung = Sung::From(after);
    }
}

/// The sections of a mashup with this cast.
pub fn sections(taste: &Taste, cast: &Cast, variant: usize) -> Vec<Part> {
    let scenes = cast.scenes.len();
    let mut parts = skeleton(taste, variant, scenes);
    for part in &mut parts {
        if let Who::Scene(scene) = &mut part.who {
            *scene %= scenes;
        }
    }
    let usual = match taste.preset {
        Preset::Chill => Some(0),
        _ => None,
    };
    if let Some(wanted) = taste.drops.or(usual) {
        drops(&mut parts, wanted);
    }
    let seconds = |part: &Part| {
        let scene = scene(cast, part.who);
        part.bars as f64 * 240.0 / cast.acts[scene.act].bpm
    };
    fit(&mut parts, taste, &seconds);
    // With one singer for everybody, the others are only heard if their own melody has its moment.
    let mut singers: Vec<usize> = cast.scenes.iter().filter_map(|x| x.voice).collect();
    singers.dedup();
    if singers.len() == 1 && taste.preset == Preset::Auto {
        let mut drops = parts.iter_mut().filter(|part| part.kind == Kind::Drop);
        if let Some(first) = drops.next().filter(|x| x.bars >= 16 && x.sung == Sung::All) {
            first.sung = Sung::From(8);
        }
    }
    let bar = |part: &Part| seconds(part) / part.bars as f64;
    waits(&mut parts, &bar);
    if taste.drop_kind == Some(DropKind::Double) {
        double(&mut parts, scenes);
    }
    // Nobody changes the tempo once more only to say goodbye.
    if let [.., last, end] = &mut parts[..] {
        if end.kind == Kind::Outro && cast.acts.len() > 1 {
            end.who = last.who;
        }
    }
    parts
}

fn scene(cast: &Cast, who: Who) -> &crate::cast::Scene {
    match who {
        Who::Scene(at) => &cast.scenes[at % cast.scenes.len()],
        Who::Bridge(at) => &cast.bridges[at % cast.bridges.len()],
    }
}

/// Bars after which somebody else sings, over the music of somebody else.
fn turn(part: &Part, taste: &Taste, section: usize) -> usize {
    // Whoever sings gets the time to say something. Only those who trade are quicker.
    let long = share(&[taste.seed, 21, section as u64]) < 0.45;
    match (part.sung, taste.weave) {
        (Sung::Turns(turn), _) => turn.max(4),
        (_, Weave::Always) if !long => 8,
        _ => 16,
    }
}

/// Slots in which every song is there all the time: whoever sings does it over somebody else's
/// music, and after a few bars they change places. The beat stays through a section.
fn woven(parts: &[Part], stage: &Stage, cast: &Cast, taste: &Taste) -> Vec<Slot> {
    let mut slots: Vec<Slot> = Vec::new();
    for (section, part) in parts.iter().enumerate() {
        let Who::Scene(first) = part.who else {
            continue;
        };
        let scene = |turn: usize| &cast.scenes[(first + turn) % cast.scenes.len()];
        let begins = scene(0);
        let seats = &cast.acts[begins.act].seats;
        let player = |song: usize| seats[song].player;
        // Somebody whose drums carry the music of the first one.
        let other = (0..seats.len())
            .map(|n| (n + section) % seats.len())
            .filter(|song| *song != begins.music && seats[*song].can_play())
            .find(|song| stage.players[player(*song)].offers[DRUMS]);
        // If all that the others have is a voice, it cannot be missed for long.
        let is_bare = other.is_none() && begins.drums == begins.music;
        let is_sung = |bar: usize| match part.sung {
            Sung::Nobody => false,
            _ if is_bare => true,
            Sung::From(from) => bar >= from,
            Sung::Until(to) => bar < to,
            _ => true,
        };
        let is_silent = (0..part.bars).step_by(4).any(|bar| !is_sung(bar));
        // The beat may change hands in the middle, even if everybody else keeps their part.
        let drums = |bar: usize| {
            let chance = share(&[taste.seed, 22, section as u64, bar as u64 / 8]);
            match other {
                Some(other) if (is_silent || chance < 0.5) && taste.beat.is_none() => other,
                _ => begins.drums,
            }
        };
        let turn = turn(part, taste, section);
        for bar in (0..part.bars).step_by(4) {
            let sung = is_sung(bar);
            // An end belongs to the one whose end it is.
            let is_end = part.kind == Kind::Outro;
            let scene = scene(if sung && !is_end { bar / turn } else { 0 });
            // So does a beginning, until the first of the others comes in.
            let begins_alone = || {
                let view = &stage.players[player(scene.music)].view;
                section == 0
                    && part.kind == Kind::Intro
                    && bar < 4
                    && view.gaps(&[DRUMS, BASS, REST], view.begins, 4) < 0.25
            };
            let is_pure = is_end || begins_alone();
            let is_pure = is_pure && taste.beat.is_none();
            slots.push(Slot {
                kind: part.kind,
                section,
                bars: 4,
                done: bar,
                left: part.bars - bar,
                act: begins.act,
                voice: scene.voice.filter(|_| sung).map(player),
                music: player(scene.music),
                drums: player(if is_pure { scene.music } else { drums(bar) }),
                spare: other
                    .filter(|_| taste.beat.is_none() && !is_pure)
                    .map(player),
            });
        }
    }
    slots
}

/// Cuts the sections into pieces of four or eight bars that can be filled one by one.
pub fn slots(parts: &[Part], stage: &Stage, cast: &Cast, taste: &Taste) -> Vec<Slot> {
    if taste.is_woven() {
        return woven(parts, stage, cast, taste);
    }
    let mut slots = Vec::new();
    for (section, part) in parts.iter().enumerate() {
        let scene = scene(cast, part.who);
        let player = |song: usize| cast.player(scene.act, song);
        let first = scene.voice.map(player);
        // Somebody else who can sing at this tempo.
        let other = cast
            .scenes
            .iter()
            .filter_map(|other| other.voice)
            .filter(|song| Some(*song) != scene.voice)
            .find(|song| {
                let seat = cast.acts[scene.act].seats[*song];
                if stage.sings(*song) {
                    seat.can_sing()
                } else {
                    seat.can_play()
                }
            })
            .map(player);
        // In a medley, the beat of the next song comes in while this one still sings, and that of the
        // one before stays for a while with the last one.
        let is_verse = part.kind == Kind::Verse;
        let is_long = part.bars > 8 || is_verse;
        let near = match part.who {
            Who::Scene(at) if taste.preset == Preset::Medley && is_long => {
                let is_last = at + 1 >= cast.scenes.len();
                let near = if is_last {
                    at.checked_sub(1)
                } else {
                    Some(at + 1)
                };
                near.map(|at| (cast.scenes[at].music, is_last))
            }
            _ => None,
        };
        let near = near.filter(|(song, _)| {
            let seat = cast.acts[scene.act].seats[*song];
            taste.beat.is_none()
                && *song != scene.music
                && seat.can_play()
                && stage.players[seat.player].offers[DRUMS]
        });
        let mut done = 0;
        while done < part.bars {
            let left = part.bars - done;
            let (bars, voice) = match part.sung {
                Sung::Nobody => (left.min(8), None),
                Sung::All => (left.min(8), first),
                Sung::From(from) if done < from => (left.min(from - done).min(8), None),
                Sung::From(_) => (left.min(8), first),
                Sung::Until(to) if done < to => (left.min(to - done).min(8), first),
                Sung::Until(_) => (left.min(8), None),
                Sung::Turns(turn) => {
                    let is_first = (done / turn) % 2 == 0;
                    let voice = if is_first { first } else { other.or(first) };
                    (left.min(turn), voice)
                }
            };
            let is_end = part.kind == Kind::Outro && taste.beat.is_none();
            let helps = near.filter(|(_, is_last)| is_verse || (done < 8) == *is_last);
            let drums = helps.map_or(scene.drums, |near| near.0);
            slots.push(Slot {
                kind: part.kind,
                section,
                bars,
                done,
                left: part.bars - done,
                act: scene.act,
                voice,
                music: player(scene.music),
                drums: player(if is_end { scene.music } else { drums }),
                spare: None,
            });
            done += bars;
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cast::{Act, Scene, Seat},
        wish::Wish,
    };

    fn cast(bpm: f64, songs: usize, medley: bool) -> Cast {
        let seat = |player| Seat {
            player,
            off: 0.0,
            wide: false,
        };
        let scenes: Vec<Scene> = (0..songs)
            .map(|song| Scene {
                act: 0,
                voice: Some(song),
                music: if medley { song } else { (song + 1) % songs },
                drums: song,
            })
            .collect();
        Cast {
            acts: vec![Act {
                bpm,
                seats: (0..songs).map(seat).collect(),
            }],
            bridges: scenes[1..].to_vec(),
            scenes,
            shifts: vec![0; songs],
            pieces: Vec::new(),
            score: 0.0,
        }
    }

    #[test]
    fn every_preset_lasts_as_long_as_wanted() {
        for preset in Preset::ALL {
            for songs in 2..=4 {
                for bpm in [70.0, 95.0, 128.0, 174.0] {
                    for seconds in [None, Some(50.0), Some(120.0), Some(300.0)] {
                        let wish = Wish {
                            preset,
                            seconds,
                            ..Wish::default()
                        };
                        let taste = wish.taste(songs);
                        let cast = cast(bpm, songs, preset == Preset::Medley);
                        for variant in 0..variants(&taste, songs) {
                            let parts = sections(&taste, &cast, variant);
                            let bars: usize = parts.iter().map(|part| part.bars).sum();
                            let is = bars as f64 * 240.0 / bpm;
                            let wanted = taste.seconds;
                            // Four songs cannot all have their best moment in no time.
                            let least = songs as f64 * 28.0 * 240.0 / bpm;
                            assert!(
                                is > wanted * 0.6 && is < (wanted * 1.45).max(least),
                                "{preset:?} {songs} {bpm} {wanted}: {is} {parts:?}"
                            );
                            assert!(parts.iter().all(|part| part.bars % 4 == 0));
                            // Nobody is hit by a drop out of nowhere.
                            let seconds = |part: &Part| part.bars as f64 * 240.0 / bpm;
                            if let Some(lead) = lead_in(&parts, &seconds) {
                                let least = patience(&taste) * 0.9;
                                assert!(lead > least, "{preset:?} {bpm} {wanted}: {parts:?}");
                            }
                            assert!(!matches!(parts[0].kind, Kind::Drop | Kind::Final));
                            let has_drop = parts.iter().any(|part| part.kind == Kind::Drop);
                            assert_eq!(has_drop, preset != Preset::Chill, "{preset:?} {parts:?}");
                            let lands =
                                |kind| matches!(kind, Kind::Drop | Kind::Final | Kind::Chorus);
                            let mut pairs = parts.windows(2);
                            assert!(
                                pairs.all(|x| x[0].kind != Kind::Build || lands(x[1].kind)),
                                "{preset:?} {songs} {bpm} {wanted}: {parts:?}"
                            );
                            assert!(preset != Preset::Short || is < 66.0, "{bpm}: {is}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn nobody_waits_forever_for_a_voice() {
        let silent = |parts: &[Part]| {
            let before = match parts[0].sung {
                Sung::Until(to) => parts[0].bars - to,
                _ => parts[0].bars,
            };
            let Sung::From(after) = parts[1].sung else {
                panic!("{parts:?}");
            };
            (before, after)
        };
        // Beats in a minute, how the build-up is sung, and bars without a voice before and after.
        for (bpm, sung, wanted) in [
            (128.0, Sung::Until(8), (4, 8)),
            (174.0, Sung::Until(8), (8, 8)),
            (90.0, Sung::Until(8), (4, 4)),
            (120.0, Sung::Nobody, (4, 8)),
        ] {
            let mut parts = [
                part(Kind::Build, 16, 0, sung),
                part(Kind::Drop, 16, 0, Sung::From(8)),
            ];
            waits(&mut parts, &|_| 240.0 / bpm);
            assert_eq!(silent(&parts), wanted, "{bpm} {sung:?}");
        }
    }

    #[test]
    fn there_are_as_many_drops_as_wanted() {
        for preset in Preset::ALL {
            for wanted in 0..=3u8 {
                let wish = Wish {
                    preset,
                    drops: Some(wanted),
                    ..Wish::default()
                };
                let taste = wish.taste(2);
                let cast = cast(120.0, 2, preset == Preset::Medley);
                let parts = sections(&taste, &cast, 0);
                let is = parts.iter().filter(|part| part.kind == Kind::Drop).count();
                assert_eq!(is, usize::from(wanted), "{preset:?} {parts:?}");
            }
        }
    }
}
