//! Songs that were not taken apart. They take turns, and only play together where one of them has
//! nobody singing.

use crate::{
    cast::tempo,
    chance::{noise, share},
    fit::{groove, shift_cost, Harmony},
    plan::{
        self, mood, Change, Clip, Effect, Kind, Lane, Plan, Reason, Section, Stem, Warning, Way,
        LEVEL, VERSION,
    },
    pulse::Pulse,
    study::{Details, REST},
    view::View,
    wish::{Taste, MOST_SONGS},
    Error, Source,
};

/// Bars in which one song leaves while the next one comes in.
const BLEND: usize = 4;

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

struct Turn {
    kind: Kind,
    song: usize,
    bar: usize,
    bars: usize,
    /// Another song that carries this one, and its first bar.
    under: Option<(usize, usize)>,
    fit: f32,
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
    // They are heard as a whole, so if they do not meet easily, each one keeps its own tempo.
    let (common, times) = tempo(&own, &[[1.0, 1.0]; MOST_SONGS][..count], None, false);
    let off = |song: usize| (common / (own[song] * f64::from(times[song]))).ln();
    let apart = (0..count).map(|song| off(song).abs()).fold(0.0, f64::max);
    let together = apart < 0.08;
    let bpms: Vec<f64> = (0..count)
        .map(|song| if together { common } else { own[song] })
        .collect();
    let views: Vec<View> = (0..count)
        .map(|song| {
            let times = if together { times[song] } else { 1.0 };
            View::new(&sources[song].song, details[song], times, false)
        })
        .collect();

    // The whole songs have to fit, as nothing can be left out of them.
    let most = 1 + (taste.chaos * 3.0).round() as i32;
    let mut shifts = vec![0; count];
    let mut harmony: Vec<Option<Harmony>> = vec![None];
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
                (score + harmony.score(0, 0, count), by, harmony)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let (_, by, best) = best.ok_or(Error::NothingFits)?;
        shifts[song] = by;
        harmony.push(Some(best));
    }

    let usual = bpms.iter().sum::<f64>() / count as f64;
    let parts = sections(usual, taste.seconds);
    let mut used: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut turns: Vec<Turn> = Vec::new();
    let mut song = first;
    for (number, (kind, bars)) in parts.iter().enumerate() {
        // A build leads into the drop of the same song, everything else changes hands.
        let goes_on = turns.last().is_some_and(|turn| turn.kind == Kind::Build);
        if number > 0 && !goes_on {
            song = (song + 1) % count;
        }
        let view = &views[song];
        let last = turns
            .last()
            .filter(|turn| turn.song == song)
            .map(|turn| turn.bar + turn.bars);
        let bars = (*bars).min(16);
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
            let next = if last == Some(at) { 0.6 } else { 0.0 };
            fit + phase + next - again as f32 / bars as f32
                + (0.03 + 0.08 * taste.chaos) * noise(&[taste.seed, number as u64, at as u64])
        };
        let (fit, bar) = (0..view.len().saturating_sub(bars - 1))
            .filter(|at| view.since[*at] % 4 == 0 || last == Some(*at))
            .map(|at| (fits(at), at))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .ok_or(Error::NothingFits)?;
        used[song].extend(bar..bar + bars);

        // Another song may play along, if it has nothing to say.
        let other = (song + 1) % count;
        let below = &views[other];
        let score = |at: usize| {
            // Everybody was compared with the first one.
            match (&harmony[song], &harmony[other]) {
                (Some(harmony), None) => harmony.score(bar, at, bars),
                (None, Some(harmony)) => harmony.score(at, bar, bars),
                _ => 0.0,
            }
        };
        let under = (0..below.len().saturating_sub(bars - 1))
            .filter(|_| together && matches!(kind, Kind::Drop | Kind::Verse))
            .filter(|at| below.since[*at] % 4 == 0 && sung(below, *at, bars) < 0.1)
            .filter(|at| {
                let drums = below.has_drums[*at..*at + bars].iter();
                drums.filter(|x| **x).count() * 10 >= bars * 9
            })
            .filter(|at| groove(view, bar, below, *at, bars) > 0.6)
            .map(|at| (score(at), at))
            .filter(|(score, _)| *score > 0.55)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| (other, x.1));
        turns.push(Turn {
            kind: *kind,
            song,
            bar,
            bars,
            under,
            fit: fit.clamp(0.0, 1.0),
        });
    }

    Ok(write_down(sources, &views, turns, &shifts, taste, &bpms))
}

fn write_down(
    sources: &[Source],
    views: &[View],
    turns: Vec<Turn>,
    shifts: &[i32],
    taste: &Taste,
    bpms: &[f64],
) -> Plan {
    let count = sources.len();
    let together = bpms.iter().all(|bpm| *bpm == bpms[0]);
    let mut tempo: Vec<(f64, f64)> = Vec::new();
    let mut start = 0.0;
    for turn in &turns {
        if tempo.last().is_none_or(|last| last.1 != bpms[turn.song]) {
            tempo.push((start, bpms[turn.song]));
        }
        start += turn.bars as f64 * 4.0;
    }
    let pulse = Pulse::new(&tempo);
    let reference = sources[0].song.tuning;
    let songs: Vec<Change> = (0..count)
        .map(|n| {
            let off = (reference - sources[n].song.tuning) / 100.0;
            Change {
                id: sources[n].id.clone(),
                title: sources[n].title.clone(),
                pitch: shifts[n] as f32 + if off.abs() > 0.08 { off } else { 0.0 },
                speed: (bpms[n] / views[n].bpm()) as f32,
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
        })
        .collect();
    let quick = 0.012 / pulse.length(0.0);
    let set = |curve: &mut Vec<(f64, f32)>, at: f64, value: f32| {
        let last = curve.last().map_or(value, |x| x.1);
        curve.push(((at - quick).max(0.0), last));
        curve.push((at, value));
    };
    let mut sections = Vec::new();
    let mut effects = Vec::new();
    let mut at = 0.0;
    for (n, turn) in turns.iter().enumerate() {
        let end = at + turn.bars as f64 * 4.0;
        let view = &views[turn.song];
        let last = n.checked_sub(1).map(|n| &turns[n]);
        let next = turns.get(n + 1);
        let runs_on =
            last.is_some_and(|last| last.song == turn.song && last.bar + last.bars == turn.bar);
        let lane = &mut lanes[turn.song];
        let is = view.loudness(turn.bar..turn.bar + turn.bars, &[REST]);
        let level = (LEVEL + mood(turn.kind) * 0.7 - is).clamp(-20.0, 6.0 + LEVEL - view.loud);
        if runs_on {
            if let Some(clip) = lane.clips.last_mut() {
                clip.beats += end - at;
            }
        } else {
            // It can be heard coming, unless there would be two singers.
            let blend = BLEND.min(turn.bar);
            let early = last.is_some_and(|last| last.song != turn.song && last.under.is_none())
                && together
                && blend == BLEND
                && sung(view, turn.bar - blend, blend) < 0.1;
            let lead = if early {
                blend as f64 * 4.0
            } else if n > 0 {
                quick
            } else {
                0.0
            };
            lane.clips.push(Clip {
                from: view.bar_beat(turn.bar) - lead,
                at: at - lead,
                beats: end - at + lead,
                fade_in: if early { 4.0 } else { lead },
                fade_out: quick,
                way: Way::Tied,
            });
            if early {
                set(&mut lane.gain, at - lead, level - 8.0);
                lane.gain.push((at - quick, level - 3.0));
                set(&mut lane.low_cut, at - lead, 350.0);
            }
        }
        set(&mut lane.gain, at, level);
        set(&mut lane.low_cut, at, 20.0);
        if turn.kind == Kind::Intro {
            lane.high_cut = vec![(0.0, 400.0), ((end / 2.0).max(8.0), 20_000.0)];
        }
        if turn.kind == Kind::Build {
            lane.low_cut.push((end - 8.0, 20.0));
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
                level: 0.0,
            });
        }
        if let Some(next) = next.filter(|next| next.song != turn.song) {
            lane.low_cut.push((end - 8.0, 20.0));
            lane.low_cut.push((
                end - quick,
                if next.kind == Kind::Break {
                    120.0
                } else {
                    450.0
                },
            ));
            effects.push(Effect::Echo {
                song: turn.song,
                at: end - 1.0,
                beats: 1.0,
                level: -11.0,
            });
        }
        if next.is_none() {
            lane.gain.push((end - 8.0, level));
            lane.gain.push((end, -70.0));
        }
        if let Some((song, under)) = turn.under {
            let other = &views[song];
            // One bass and one set of words: the other song gives the ground, this one the rest.
            set(&mut lanes[turn.song].low_cut, at, 210.0);
            let lane = &mut lanes[song];
            lane.clips.push(Clip {
                from: other.bar_beat(under) - quick,
                at: at - quick,
                beats: end - at + quick,
                fade_in: quick,
                fade_out: quick,
                way: Way::Tied,
            });
            set(&mut lane.gain, at, LEVEL - other.loud - 3.0);
            set(&mut lane.low_cut, at, 20.0);
        }
        let voice = Some(turn.song).filter(|_| sung(view, turn.bar, turn.bars) > 0.15);
        let ground = Some(turn.under.map_or(turn.song, |under| under.0));
        sections.push(Section {
            kind: turn.kind,
            from: pulse.time(at),
            to: pulse.time(end),
            voices: voice.into_iter().collect(),
            drums: ground,
            music: Some(turn.song),
            bpm: bpms[turn.song],
            fit: turn.fit,
            harmony: 1.0,
            turns: vec![plan::Turn {
                from: pulse.time(at),
                to: pulse.time(end),
                voice,
                drums: ground,
                bass: ground,
                music: Some(turn.song),
            }],
        });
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
    let verdict = 0.25 + 0.3 * fit - 2.0 * strained + if fits { 0.1 } else { 0.0 }
        - if together { 0.0 } else { 0.15 };
    Plan {
        version: VERSION,
        seed: taste.seed,
        duration: pulse.time(at) + 2.0,
        bpm: bpms[turns[0].song],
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
