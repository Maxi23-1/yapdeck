//! Two songs that were not taken apart. They take turns, and only play together where one of them
//! has nobody singing.

use crate::{
    arrange::sections,
    chance::{noise, share},
    fit::{groove, pace, shift_cost, Harmony, MOST_SHIFT},
    plan::{
        mood, Beats, Change, Clip, Effect, Kind, Lane, Plan, Reason, Section, Stem, Warning, LEVEL,
        VERSION,
    },
    study::{Details, REST},
    view::View,
    Error, Source, Wish,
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
    /// First bar of the other song, if it can carry this one.
    under: Option<usize>,
    fit: f32,
}

pub fn plan(pair: [&Source; 2], details: [&Details; 2], wish: &Wish) -> Result<Plan, Error> {
    let own = details.map(|details| {
        let beats = &details.beats;
        60.0 * (beats.len() - 1) as f64 / (beats[beats.len() - 1] - beats[0])
    });
    let first = wish
        .first_voice
        .map_or_else(|| usize::from(share(&[wish.seed, 3]) < 0.5), |n| n.min(1));
    let mut pace = pace(own[1 - first], own[first], true);
    // Both are heard as a whole, so both give in the same.
    pace.bpm = own[1 - first] * (pace.apart / 2.0).exp();
    let mut times = [1.0; 2];
    times[first] = pace.times;
    let views = [0, 1].map(|n| View::new(&pair[n].song, details[n], times[n]));

    // The whole songs have to fit, as nothing can be left out of them.
    let most = 1 + (wish.chaos * 3.0).round() as i32;
    let best = (-most..=most)
        .map(|by| {
            let harmony = Harmony::new(&views[0], &views[1], by);
            let mut score = -shift_cost(by, true);
            let keys = views[0].song.key.zip(views[1].song.key);
            if let Some((a, b)) = keys {
                score += 0.3 * (1.0 - a.shifted(by).distance(b) / 2.0).max(0.0);
            }
            let count = views[0].len().min(views[1].len());
            (score + harmony.score(0, 0, count), by, harmony)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let (_, by, harmony) = best.ok_or(Error::NothingFits)?;
    let shift = if by.abs() > 1 {
        [by - by / 2, -(by / 2)]
    } else {
        [by, 0]
    };
    debug_assert!(by.abs() <= MOST_SHIFT);

    let seconds = f64::from(wish.seconds.unwrap_or(180.0)).clamp(40.0, 600.0);
    let parts = sections(pace.bpm, seconds, true, false);
    let mut used: [Vec<usize>; 2] = Default::default();
    let mut turns: Vec<Turn> = Vec::new();
    let mut song = 1 - first;
    for (number, (kind, bars)) in parts.iter().enumerate() {
        // A build leads into the drop of the same song, everything else changes hands.
        let goes_on = turns.last().is_some_and(|turn| turn.kind == Kind::Build);
        if number > 0 && !goes_on {
            song = 1 - song;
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
                + (0.03 + 0.08 * wish.chaos) * noise(&[wish.seed, number as u64, at as u64])
        };
        let (fit, bar) = (0..view.len().saturating_sub(bars - 1))
            .filter(|at| view.since[*at] % 4 == 0 || last == Some(*at))
            .map(|at| (fits(at), at))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .ok_or(Error::NothingFits)?;
        used[song].extend(bar..bar + bars);

        // The other song may play along, if it has nothing to say.
        let other = &views[1 - song];
        let under = (0..other.len().saturating_sub(bars - 1))
            .filter(|_| matches!(kind, Kind::Drop | Kind::Final | Kind::Verse))
            .filter(|at| other.since[*at] % 4 == 0 && sung(other, *at, bars) < 0.1)
            .filter(|at| {
                other.has_drums[*at..*at + bars]
                    .iter()
                    .filter(|x| **x)
                    .count()
                    * 10
                    >= bars * 9
            })
            .filter(|at| groove(view, bar, other, *at, bars) > 0.6)
            .map(|at| {
                (
                    if song == 0 {
                        harmony.score(bar, at, bars)
                    } else {
                        harmony.score(at, bar, bars)
                    },
                    at,
                )
            })
            .filter(|(score, _)| *score > 0.55)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1);
        turns.push(Turn {
            kind: *kind,
            song,
            bar,
            bars,
            under,
            fit: fit.clamp(0.0, 1.0),
        });
    }

    Ok(write_down(
        pair, &views, turns, shift, wish, pace.bpm, pace.apart,
    ))
}

fn write_down(
    pair: [&Source; 2],
    views: &[View; 2],
    turns: Vec<Turn>,
    shift: [i32; 2],
    wish: &Wish,
    bpm: f64,
    apart: f64,
) -> Plan {
    let beats = Beats(bpm);
    let beat = 60.0 / bpm;
    let reference = pair[0].song.tuning;
    let songs = [0, 1].map(|n| {
        let off = (reference - pair[n].song.tuning) / 100.0;
        Change {
            id: pair[n].id.clone(),
            title: pair[n].title.clone(),
            pitch: shift[n] as f32 + if off.abs() > 0.08 { off } else { 0.0 },
            speed: (bpm / views[n].bpm()) as f32,
            times: views[n].times,
        }
    });
    let mut lanes: [Lane; 2] = [0, 1].map(|song| Lane {
        song,
        stem: Stem::Full,
        lead: false,
        clips: Vec::new(),
        gain: vec![(0.0, -90.0)],
        low_cut: vec![(0.0, 20.0)],
        high_cut: vec![(0.0, 20_000.0)],
        duck: 0.0,
    });
    let quick = beats.of(0.012);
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
            });
        }
        if turn.kind == Kind::Drop {
            effects.push(Effect::Impact { at, deep: false });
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
        if let Some(under) = turn.under {
            let other = &views[1 - turn.song];
            // One bass and one set of words: the other song gives the ground, this one the rest.
            set(&mut lanes[turn.song].low_cut, at, 210.0);
            let lane = &mut lanes[1 - turn.song];
            lane.clips.push(Clip {
                from: other.bar_beat(under) - quick,
                at: at - quick,
                beats: end - at + quick,
                fade_in: quick,
                fade_out: quick,
            });
            set(&mut lane.gain, at, LEVEL - other.loud - 3.0);
            set(&mut lane.low_cut, at, 20.0);
        }
        sections.push(Section {
            kind: turn.kind,
            from: at * beat,
            to: end * beat,
            voice: Some(turn.song).filter(|_| sung(view, turn.bar, turn.bars) > 0.15),
            drums: Some(if turn.under.is_some() {
                1 - turn.song
            } else {
                turn.song
            }),
            music: Some(turn.song),
            fit: turn.fit,
            harmony: 1.0,
        });
        at = end;
    }
    // Where both lanes were given something for the same moment, the order got mixed up.
    for lane in &mut lanes {
        lane.clips.sort_by(|a, b| a.at.total_cmp(&b.at));
        lane.clips.retain(|clip| clip.beats > 0.0);
        for curve in [&mut lane.gain, &mut lane.low_cut, &mut lane.high_cut] {
            curve.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
    }
    let keys = pair[0].song.key.zip(pair[1].song.key);
    let fits = keys.is_none_or(|(a, b)| a.shifted(shift[0]).fits(b.shifted(shift[1])));
    let reasons = vec![
        if apart.abs() < 0.1 {
            Reason::TempoClose
        } else {
            Reason::TempoFar
        },
        match (fits, shift) {
            (false, _) => Reason::KeysClash,
            (true, [0, 0]) => Reason::KeysFit,
            _ => Reason::KeysTuned,
        },
    ];
    let mut warnings = vec![Warning::NoParts];
    if pair.iter().any(|source| source.song.sure < 0.4) {
        warnings.push(Warning::UnsureBeat);
    }
    let fit =
        sections.iter().map(|section| section.fit).sum::<f32>() / sections.len().max(1) as f32;
    Plan {
        version: VERSION,
        seed: wish.seed,
        duration: at * beat + 2.0,
        bpm,
        key: pair[0].song.key.map(|key| key.shifted(shift[0])),
        used: [0, 1],
        songs,
        sections,
        lanes: lanes
            .into_iter()
            .filter(|lane| !lane.clips.is_empty())
            .collect(),
        effects,
        pump: Vec::new(),
        loud: wish.loud,
        verdict: (0.3 + 0.4 * fit - apart.abs() as f32 + if fits { 0.15 } else { 0.0 })
            .clamp(0.0, 1.0),
        reasons,
        warnings,
        drops: Vec::new(),
    }
}
