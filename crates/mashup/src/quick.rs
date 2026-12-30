//! Songs that were not taken apart. One of them gives the bass and the kick and another one all the
//! rest, and every few bars they change places, so that two are heard nearly all the time.

use crate::{
    cast::{tempo, WIDE_ROOM},
    chance::{noise, share},
    fit::{groove, shift_cost, Harmony},
    plan::{
        self, mood, Change, Clip, Effect, Kind, Lane, Plan, Reason, Section, Stem, Warning, Way,
        LEVEL, VERSION,
    },
    pulse::Pulse,
    study::{Details, BASS, DRUMS, REST},
    view::View,
    wish::{Taste, MOST_SONGS},
    Error, Source,
};
use std::collections::HashMap;

/// Bars in which one song leaves while the next one comes in.
const BLEND: usize = 4;
/// Where the ground of one song ends and the rest of another one begins, in hertz.
const CROSS: f32 = 190.0;
/// How far a song may be from its own speed if all of it is heard, as a logarithm.
const TOP_ROOM: f64 = 0.08;
/// The same if only its bass and its kick are, which hide much more.
const DEEP_ROOM: f64 = 0.25;

/// Share of some bars in which somebody seems to sing.
fn sung(view: &View, from: usize, bars: usize) -> f32 {
    let sum: f32 = (from..from + bars)
        .map(|bar| {
            let time = view.time(view.bar_beat(bar) + 2.0);
            let section = view
                .song
                .sections
                .iter()
                .find(|s| (s.from..s.to).contains(&time));
            section.map_or(1.0, |section| section.voice)
        })
        .sum();
    sum / bars as f32
}

/// Another song below the one that is in front.
#[derive(Clone, Copy)]
struct Ground {
    song: usize,
    bar: usize,
    /// All of it is heard, as nobody sings there. Otherwise only what is deep.
    whole: bool,
}

struct Turn {
    /// Which section it belongs to.
    part: usize,
    kind: Kind,
    song: usize,
    bar: usize,
    bars: usize,
    under: Option<Ground>,
    bpm: f64,
    fit: f32,
}

impl Turn {
    /// The bar at which a song begins in it, if it is heard at all.
    fn place(&self, song: usize) -> Option<usize> {
        if self.song == song {
            return Some(self.bar);
        }
        let under = self.under.filter(|under| under.song == song);
        under.map(|under| under.bar)
    }

    /// The bar with which a song would go on after it.
    fn next(&self, song: usize) -> Option<usize> {
        self.place(song).map(|bar| bar + self.bars)
    }
}

/// The usual order of things, cut down or repeated until it is as long as it should be.
fn sections(bpm: f64, seconds: f64) -> Vec<(Kind, usize)> {
    use Kind::*;
    let round = [(Break, 8), (Verse, 16), (Build, 8), (Drop, 16)];
    let mut parts = vec![(Intro, 8), (Verse, 16), (Build, 8), (Drop, 16)];
    let long = |parts: &[(Kind, usize)]| {
        parts.iter().map(|part| part.1).sum::<usize>() as f64 * 240.0 / bpm
    };
    while long(&parts) < seconds * 0.8 {
        parts.extend(round);
    }
    parts.push((Outro, 8));
    // What is missed least goes first.
    for (kind, bars) in [
        (Intro, 4),
        (Outro, 4),
        (Verse, 8),
        (Build, 4),
        (Break, 4),
        (Drop, 8),
    ] {
        for at in (0..parts.len()).rev() {
            if parts[at].0 == kind && parts[at].1 > bars && long(&parts) > seconds * 1.1 {
                parts[at].1 = bars;
            }
        }
    }
    parts
}

pub fn plan(sources: &[Source], details: &[&Details], taste: &Taste) -> Result<Plan, Error> {
    let count = sources.len();
    let own: Vec<f64> = details
        .iter()
        .map(|details| {
            let beats = &details.beats;
            60.0 * (beats.len() - 1) as f64 / (beats[beats.len() - 1] - beats[0])
        })
        .collect();
    let first = taste
        .lead
        .unwrap_or_else(|| (share(&[taste.seed, 3]) * count as f32) as usize % count);
    // They are heard as a whole, so if they do not meet easily, the one in front sets the tempo.
    let (common, times) = tempo(&own, &[[1.0, 1.0]; MOST_SONGS][..count], None, false);
    let counted: Vec<f64> = (0..count)
        .map(|song| own[song] * f64::from(times[song]))
        .collect();
    let together = counted
        .iter()
        .all(|bpm| (common / bpm).ln().abs() < TOP_ROOM);
    let views: Vec<View> = (0..count)
        .map(|song| View::new(&sources[song].song, details[song], times[song], false))
        .collect();

    // The whole songs have to fit, as nothing can be left out of them.
    let most = 1 + (taste.chaos * 3.0).round() as i32;
    let mut shifts = vec![0; count];
    for song in 1..count {
        let best = (-most..=most)
            .map(|by| {
                let harmony = Harmony::new(&views[song], &views[0], by);
                let mut score = -shift_cost(by, true);
                let keys = views[song].song.key.zip(views[0].song.key);
                if let Some((a, b)) = keys {
                    score += 0.3 * (1.0 - a.shifted(by).distance(b) / 2.0).max(0.0);
                }
                let count = views[song].len().min(views[0].len());
                (score + harmony.score(0, 0, count), by)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        shifts[song] = best.ok_or(Error::NothingFits)?.1;
    }
    let mut harmony: HashMap<(usize, usize), Harmony> = HashMap::new();
    for a in 0..count {
        for b in (0..count).filter(|b| *b != a) {
            let by = shifts[a] - shifts[b];
            harmony.insert((a, b), Harmony::new(&views[a], &views[b], by));
        }
    }

    let usual = counted.iter().sum::<f64>() / count as f64;
    let mut used: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut turns: Vec<Turn> = Vec::new();
    let mut song = first;
    // Long drops change hands in the middle.
    let mut parts: Vec<(usize, Kind, usize)> = Vec::new();
    for (part, (kind, bars)) in sections(usual, taste.seconds).into_iter().enumerate() {
        if kind == Kind::Drop && bars == 16 && together {
            parts.extend([(part, kind, 8), (part, kind, 8)]);
        } else {
            parts.push((part, kind, bars));
        }
    }
    for (number, (part, kind, bars)) in parts.into_iter().enumerate() {
        // A build leads into the drop of the same song, everything else changes hands.
        let last = turns.last();
        let goes_on = last.is_some_and(|turn| turn.kind == Kind::Build);
        if number > 0 && !goes_on {
            let ground = last.and_then(|turn| turn.under).map(|under| under.song);
            song = match last {
                // Whoever was below comes up, and the other one goes down.
                Some(last) if last.part == part => ground.unwrap_or(song),
                _ => (song + 1) % count,
            };
        }
        let view = &views[song];
        let runs_on = last.and_then(|last| last.next(song));
        // It begins and ends the way that a song does.
        let edge = match kind {
            Kind::Intro => Some(view.begins),
            Kind::Outro => view.ends.checked_sub(bars),
            _ => None,
        };
        let fits = |at: usize| {
            let mean = |x: &[f32]| x[at..at + bars].iter().sum::<f32>() / bars as f32;
            let fit = match kind {
                Kind::Drop | Kind::Final => mean(&view.hook),
                Kind::Intro => 1.0 - at as f32 / view.len() as f32,
                Kind::Outro => at as f32 / view.len() as f32,
                Kind::Break => 1.0 - mean(&view.energy),
                _ => 1.0 - 0.5 * mean(&view.hook),
            };
            let phase = if view.since[at] % 8 == 0 { 0.3 } else { 0.0 };
            let again = used[song]
                .iter()
                .filter(|bar| (at..at + bars).contains(bar))
                .count();
            let next = if runs_on == Some(at) { 0.6 } else { 0.0 };
            let fit = fit + if edge == Some(at) { 1.5 } else { 0.0 };
            fit + phase + next - again as f32 / bars as f32
                + (0.03 + 0.08 * taste.chaos) * noise(&[taste.seed, number as u64, at as u64])
        };
        let (fit, bar) = (0..view.len().saturating_sub(bars - 1))
            .filter(|at| view.since[*at] % 4 == 0 || [runs_on, edge].contains(&Some(*at)))
            .map(|at| (fits(at), at))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .ok_or(Error::NothingFits)?;
        used[song].extend(bar..bar + bars);

        // Another song below it, unless this is a moment to breathe.
        let mut best: Option<(f32, Ground, f64)> = None;
        let others = (1..count).map(|n| (song + n) % count);
        for (n, other) in others.enumerate() {
            if matches!(kind, Kind::Intro | Kind::Break) {
                break;
            }
            let bpm = if together {
                common
            } else {
                // The one in front gives in a little, and the other one as much as nobody hears.
                let gap = (counted[other] / counted[song]).ln();
                counted[song] * (0.35 * gap).clamp(-TOP_ROOM, TOP_ROOM).exp()
            };
            let off = (bpm / counted[other]).ln().abs();
            if off > DEEP_ROOM {
                continue;
            }
            let below = &views[other];
            let over = harmony.get(&(song, other));
            let runs_on = last.and_then(|last| last.next(other));
            for at in 0..below.len().saturating_sub(bars - 1) {
                if below.since[at] % 4 != 0 && runs_on != Some(at) {
                    continue;
                }
                let drums = below.there(DRUMS, at, bars);
                let deep = below.there(BASS, at, bars).max(drums);
                if deep < 0.7 {
                    continue;
                }
                let suits = over.map_or(0.5, |over| over.score(bar, at, bars));
                let groove = groove(view, bar, below, at, bars);
                // All of it is only good where it has nothing to say and goes along with the rest.
                let whole = off < f64::from(WIDE_ROOM)
                    && sung(below, at, bars) < 0.1
                    && drums > 0.9
                    && groove > 0.6
                    && suits > 0.55
                    && matches!(kind, Kind::Drop | Kind::Verse);
                let score = suits + 0.4 * groove + 0.4 * deep - 0.1 * n as f32
                    + if whole { 0.15 } else { 0.0 }
                    + if runs_on == Some(at) { 0.3 } else { 0.0 }
                    + 0.05 * noise(&[taste.seed, 90 + number as u64, at as u64]);
                if best.as_ref().is_none_or(|best| score > best.0) {
                    let ground = Ground {
                        song: other,
                        bar: at,
                        whole,
                    };
                    best = Some((score, ground, bpm));
                }
            }
        }
        let alone = if together { common } else { counted[song] };
        turns.push(Turn {
            part,
            kind,
            song,
            bar,
            bars,
            under: best.as_ref().map(|best| best.1),
            bpm: best.as_ref().map_or(alone, |best| best.2),
            fit: fit.clamp(0.0, 1.0),
        });
    }

    Ok(write_down(sources, &views, &turns, &shifts, taste))
}

/// All parts that a whole song is made of, as far as they are known.
fn parts(view: &View) -> &'static [usize] {
    if view.details.split {
        &[0, 1, 2, 3]
    } else {
        &[REST]
    }
}

fn write_down(
    sources: &[Source],
    views: &[View],
    turns: &[Turn],
    shifts: &[i32],
    taste: &Taste,
) -> Plan {
    let count = sources.len();
    let mut tempo: Vec<(f64, f64)> = Vec::new();
    let mut start = 0.0;
    for turn in turns {
        if tempo.last().is_none_or(|last| last.1 != turn.bpm) {
            tempo.push((start, turn.bpm));
        }
        start += turn.bars as f64 * 4.0;
    }
    let together = tempo.len() == 1;
    let pulse = Pulse::new(&tempo);
    let reference = sources[0].song.tuning;
    let songs: Vec<Change> = (0..count)
        .map(|n| {
            let off = (reference - sources[n].song.tuning) / 100.0;
            let speeds = turns
                .iter()
                .filter(|turn| turn.place(n).is_some())
                .map(|turn| turn.bpm / views[n].bpm());
            let speed = speeds.max_by(|a, b| a.ln().abs().total_cmp(&b.ln().abs()));
            Change {
                id: sources[n].id.clone(),
                title: sources[n].title.clone(),
                pitch: shifts[n] as f32 + if off.abs() > 0.08 { off } else { 0.0 },
                speed: speed.unwrap_or(1.0) as f32,
            }
        })
        .collect();
    let mut lanes: Vec<Lane> = (0..count)
        .map(|song| Lane {
            song,
            times: views[song].times,
            stem: Stem::Full,
            lead: false,
            guest: false,
            tune: 0.0,
            wide: vec![(0.0, 0.0)],
            clips: Vec::new(),
            gain: vec![(0.0, -90.0)],
            low_cut: vec![(0.0, 20.0)],
            high_cut: vec![(0.0, 20_000.0)],
            duck: 0.0,
            spots: Vec::new(),
        })
        .collect();
    let quick = 0.012 / pulse.length(0.0);
    let set = |curve: &mut Vec<(f64, f32)>, at: f64, value: f32| {
        let last = curve.last().map_or(value, |x| x.1);
        curve.push(((at - quick).max(0.0), last));
        curve.push((at, value));
    };
    let mut sections: Vec<Section> = Vec::new();
    let mut effects = Vec::new();
    let mut at = 0.0;
    let mut part = usize::MAX;
    let mut rings = 2.0;
    for (n, turn) in turns.iter().enumerate() {
        let end = at + turn.bars as f64 * 4.0;
        let last = n.checked_sub(1).map(|n| &turns[n]);
        let next = turns.get(n + 1);
        let opens = turn.part != part;
        part = turn.part;

        let view = &views[turn.song];
        let is = view.loudness(turn.bar..turn.bar + turn.bars, parts(view));
        let level = (LEVEL + mood(turn.kind) * 0.7 - is).clamp(-20.0, 6.0 + LEVEL - view.loud);
        let front = (turn.song, turn.bar, level);
        let ground = turn.under.map(|under| {
            let level = LEVEL - views[under.song].loud - if under.whole { 3.0 } else { 1.0 };
            (under.song, under.bar, level)
        });
        for (song, bar, level) in [Some(front), ground].into_iter().flatten() {
            let view = &views[song];
            let lane = &mut lanes[song];
            let runs_on = last.and_then(|last| last.next(song)) == Some(bar);
            // It can be heard coming, unless there would be two singers.
            let blend = BLEND.min(bar);
            let early = last.is_some_and(|last| last.place(song).is_none() && last.bpm == turn.bpm)
                && blend == BLEND
                && sung(view, bar - blend, blend) < 0.1;
            let lead = if early {
                blend as f64 * 4.0
            } else if n > 0 {
                quick
            } else {
                0.0
            };
            match lane.clips.last_mut().filter(|_| runs_on) {
                Some(clip) => clip.beats += end - at,
                None => lane.clips.push(Clip {
                    from: view.bar_beat(bar) - lead,
                    at: at - lead,
                    beats: end - at + lead,
                    fade_in: if early { 4.0 } else { lead },
                    fade_out: quick,
                    way: Way::Tied,
                }),
            }
            if early {
                set(&mut lane.gain, at - lead, level - 8.0);
                lane.gain.push((at - quick, level - 3.0));
                set(&mut lane.low_cut, at - lead, 350.0);
                set(&mut lane.high_cut, at - lead, 20_000.0);
            }
            set(&mut lane.gain, at, level);
        }
        // One bass and one set of words: the other song gives the ground, this one the rest.
        let edge = if turn.under.is_some() { CROSS } else { 20.0 };
        let lane = &mut lanes[turn.song];
        set(&mut lane.low_cut, at, edge);
        if turn.kind == Kind::Intro && turn.bar == view.begins {
            lane.gain.insert(0, (0.0, level - 12.0));
            lane.gain
                .retain(|point| point.0 > 0.0 || point.1 == level - 12.0);
            lane.gain.push((4.0, level));
        } else if turn.kind == Kind::Intro {
            lane.high_cut = vec![(0.0, 400.0), ((end / 2.0).max(8.0), 20_000.0)];
        } else {
            set(&mut lane.high_cut, at, 20_000.0);
        }
        if turn.kind == Kind::Build {
            lane.low_cut.push((end - 8.0, edge));
            lane.low_cut.push((end - 1.0, 400.0));
            set(&mut lane.gain, end - 1.0, -90.0);
            effects.push(Effect::Riser {
                at: end - 1.0,
                beats: (end - at).min(16.0) - 1.0,
                level: 0.0,
            });
        }
        if turn.kind == Kind::Drop {
            effects.push(Effect::Impact {
                at,
                deep: false,
                level: if opens { 0.0 } else { -5.0 },
            });
        }
        if let Some(next) = next.filter(|next| next.song != turn.song) {
            // Whoever leaves gets thinner and thinner. Whoever only goes down does not.
            if next.place(turn.song).is_none() {
                lane.low_cut.push((end - 8.0, edge));
                lane.low_cut.push((
                    end - quick,
                    if next.kind == Kind::Break {
                        edge.max(120.0)
                    } else {
                        450.0
                    },
                ));
            }
            effects.push(Effect::Echo {
                song: turn.song,
                at: end - 1.0,
                beats: 1.0,
                level: -11.0,
            });
        }
        if next.is_none() && turn.bar + turn.bars == view.ends {
            // Until its last note is gone.
            let tail = view.tail().clamp(0.4, 8.0);
            rings = tail + 0.3;
            if let Some(clip) = lane.clips.last_mut() {
                clip.beats += tail / pulse.length(end);
                clip.fade_out = tail.min(1.5) / pulse.length(end);
            }
        } else if next.is_none() {
            lane.gain.push((end - 8.0, level));
            lane.gain.push((end, -70.0));
        }
        if let Some(under) = turn.under {
            let lane = &mut lanes[under.song];
            set(&mut lane.low_cut, at, 20.0);
            let top = if under.whole { 20_000.0 } else { CROSS };
            set(&mut lane.high_cut, at, top);
            if turn.kind == Kind::Build {
                // Without its bass, everybody waits for what comes.
                set(&mut lane.gain, end - 4.0, -90.0);
            } else if next.is_none() {
                set(&mut lane.gain, at + (end - at) / 2.0, -90.0);
            }
        }
        let voice = (sung(view, turn.bar, turn.bars) > 0.15).then_some(turn.song);
        let ground = Some(turn.under.map_or(turn.song, |under| under.song));
        let (from, to) = (pulse.time(at), pulse.time(end));
        let who = plan::Turn {
            from,
            to,
            voice,
            drums: ground,
            bass: ground,
            music: Some(turn.song),
        };
        match sections.last_mut().filter(|_| !opens) {
            Some(section) => {
                section.to = to;
                let is_new = voice.filter(|voice| !section.voices.contains(voice));
                section.voices.extend(is_new);
                section.turns.push(who);
            }
            None => sections.push(Section {
                kind: turn.kind,
                from,
                to,
                voices: voice.into_iter().collect(),
                drums: ground,
                music: Some(turn.song),
                bpm: turn.bpm,
                fit: turn.fit,
                harmony: 1.0,
                turns: vec![who],
            }),
        }
        at = end;
    }
    // Where two lanes were given something for the same moment, the order got mixed up.
    for lane in &mut lanes {
        lane.clips.sort_by(|a, b| a.at.total_cmp(&b.at));
        lane.clips.retain(|clip| clip.beats > 0.0);
        for curve in [&mut lane.gain, &mut lane.low_cut, &mut lane.high_cut] {
            curve.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
    }
    let mut used: Vec<usize> = lanes
        .iter()
        .filter(|lane| !lane.clips.is_empty())
        .map(|lane| lane.song)
        .collect();
    used.dedup();
    let key = |song: usize| sources[song].song.key.map(|key| key.shifted(shifts[song]));
    let fits = used.windows(2).all(|pair| {
        let keys = key(pair[0]).zip(key(pair[1]));
        keys.is_none_or(|(a, b)| a.fits(b))
    });
    let strained = songs
        .iter()
        .map(|song| song.speed.ln().abs())
        .fold(0.0, f32::max);
    let reasons = vec![
        if together {
            Reason::TempoClose
        } else {
            Reason::TempoChanges
        },
        match (fits, shifts.iter().all(|by| *by == 0)) {
            (false, _) => Reason::KeysClash,
            (true, true) => Reason::KeysFit,
            _ => Reason::KeysTuned,
        },
    ];
    let mut warnings = vec![Warning::NoParts];
    if sources.iter().any(|source| source.song.sure < 0.4) {
        warnings.push(Warning::UnsureBeat);
    }
    if used.len() < count {
        warnings.push(Warning::LeftOut);
    }
    let fit =
        sections.iter().map(|section| section.fit).sum::<f32>() / sections.len().max(1) as f32;
    let verdict = 0.25 + 0.3 * fit - 1.2 * strained + if fits { 0.1 } else { 0.0 }
        - if together { 0.0 } else { 0.15 };
    Plan {
        version: VERSION,
        seed: taste.seed,
        duration: pulse.time(at) + rings,
        bpm: turns[0].bpm,
        tempo,
        key: key(0),
        used,
        songs,
        sections,
        lanes: lanes
            .into_iter()
            .filter(|lane| !lane.clips.is_empty())
            .collect(),
        effects,
        pump: Vec::new(),
        loud: -12.5 + 3.0 * taste.energy,
        contrast: 0.8,
        verdict: verdict.clamp(0.05, 0.6),
        reasons,
        warnings,
        drops: Vec::new(),
    }
}
