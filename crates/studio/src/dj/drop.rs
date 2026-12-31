//! Tension, a breath of silence, and something big that lands.

use super::{
    edit::{is_effect, Edit, Moves},
    lines,
    sounds::{step, Recipe, Turn},
    style::breath,
    tune::{song_of, Run, Tune, BAR},
    whole, Error, Extra, Names, Note, Songs,
};
use crate::{Clip, Line, Project, Track};
use serde::{Deserialize, Serialize};
use yapdeck_beat::Label;

/// A beat without one, in seconds.
const USUAL: f64 = 0.5;
/// Beats after the drop in which there is more of everything.
const LANDING: f64 = 16.0;
/// Parts of a beat in which something ends or begins without a click.
const EDGE: f64 = 0.03;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Noise and a chord that rise, while the song gets thinner.
    Riser,
    /// A snare that gets faster and faster.
    Snare,
    /// The song repeats itself in shorter and shorter pieces.
    Stutter,
    /// Everything but the voice goes away.
    Vocal,
    /// The song stops like a tape.
    Tape,
    /// It seems to land, stops, and lands for real.
    Double,
    /// The song sinks under water.
    Filter,
    /// The song gets lost in its own echo.
    Echo,
    /// The record is thrown backwards.
    Spin,
    /// A fast rhythm is cut into the song.
    Gate,
    /// The song goes far away, and a heart beats faster and faster.
    Heart,
    /// A siren wails above the song.
    Siren,
}

/// Sixteenths of a bar that a gate lets through. Off the beat, so that it drives.
const GATE: [bool; 16] = {
    const O: bool = false;
    const X: bool = true;
    [X, O, X, X, O, X, X, O, X, O, X, X, O, X, X, X]
};

/// What the user wants.
#[derive(Clone, Debug, Deserialize)]
pub struct Drop {
    /// Where it lands. The closest bar line is taken.
    pub at: f64,
    pub kind: Kind,
    /// Beats it takes to build up.
    pub beats: f64,
    /// Clips it is meant for. Every song that plays there if it is empty.
    #[serde(default)]
    pub clips: Vec<String>,
    /// Goes on with the best part of the song.
    #[serde(default)]
    pub jump: bool,
}

#[derive(Clone, Debug)]
pub struct Dropped {
    pub project: Project,
    pub extras: Vec<Extra>,
    /// Where the tension begins, where it lands, and where everything is back to normal.
    pub from: f64,
    pub at: f64,
    pub until: f64,
    pub beats: f64,
    /// The song goes on with a later part.
    pub jumped: bool,
    pub notes: Vec<Note>,
}

/// A good place for a drop.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Moment {
    pub at: f64,
    /// A clip of the song.
    pub clip: String,
    /// How good it is, against the others.
    pub score: f32,
}

/// All songs that are heard, but no sounds that were made here.
fn runs(project: &Project) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for track in project
        .tracks
        .iter()
        .filter(|track| project.is_heard(track))
    {
        for clip in track.clips.iter().filter(|clip| !is_effect(&clip.media)) {
            if !runs.iter().any(|run| run.ids.contains(&clip.id)) {
                runs.extend(Run::of(project, &clip.id));
            }
        }
    }
    runs
}

fn tune(project: &Project, songs: &Songs, run: &Run) -> Option<Tune> {
    let song = songs.get(song_of(project, &run.lead.media));
    run.tune(song.or_else(|| songs.get(&run.lead.media))?)
}

/// Where the parts begin that everybody waits for, in the order in which they come.
pub fn moments(project: &Project, songs: &Songs) -> Vec<Moment> {
    const MOST: usize = 8;
    let mut found: Vec<Moment> = Vec::new();
    for run in runs(project) {
        let Some(tune) = tune(project, songs, &run) else {
            continue;
        };
        for pair in tune.sections.windows(2) {
            let (before, section) = (&pair[0], &pair[1]);
            let rises = section.energy - before.energy;
            let is_peak = section.label == Label::Peak && before.label != Label::Peak;
            if !is_peak && (rises < 0.2 || section.energy < 0.6) {
                continue;
            }
            let beat = tune.bar_near(section.from);
            let at = tune.time(beat);
            if at < tune.time(tune.beat(run.start) + 4.0) || at > run.end - 4.0 {
                continue;
            }
            found.push(Moment {
                at: whole(at),
                clip: run.lead.id.clone(),
                score: section.energy + rises.max(0.0) + if is_peak { 0.5 } else { 0.0 },
            });
        }
    }
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    found.truncate(MOST);
    found.sort_by(|a, b| a.at.total_cmp(&b.at));
    found
}

fn line(points: &[(f64, f64)]) -> Line {
    points
        .iter()
        .map(|(at, value)| (*at, *value as f32))
        .collect()
}

/// Goes on as it was until the beat `from`, is gone until `to`, and is there again on it.
fn gone(before: &[(f64, f64)], from: f64, to: f64) -> Line {
    let level = before.last().map_or(1.0, |point| point.1);
    let mut points = before.to_vec();
    points.retain(|point| point.0 < from - EDGE);
    points.extend([
        (from - EDGE, level),
        (from, 0.0),
        (to - EDGE, 0.0),
        (to - EDGE / 4.0, 1.0),
    ]);
    line(&points)
}

pub fn drop(
    project: &Project,
    songs: &Songs,
    wish: &Drop,
    names: &Names,
    new_id: &mut dyn FnMut() -> String,
) -> Result<Dropped, Error> {
    let mut edit = Edit::new(project, names, new_id);
    let mut notes = Vec::new();

    // The songs it is about, and the one whose beat counts.
    let all = runs(project);
    let ends_after = |run: &Run| run.start < wish.at - 0.5 && run.end > wish.at - 0.15;
    let is_wanted = |run: &Run| run.ids.iter().any(|id| wish.clips.contains(id));
    let only_wanted = all.iter().any(|run| is_wanted(run) && ends_after(run));
    let with_beat = |run: &Run| tune(project, songs, run);
    let leader = all
        .iter()
        .filter(|run| ends_after(run) && (!only_wanted || is_wanted(run)))
        .max_by(|a, b| {
            let rank = |run: &Run| (with_beat(run).is_some(), run.length());
            let (a, b) = (rank(a), rank(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
        .ok_or(Error::TooShort)?;
    let tune = with_beat(leader).unwrap_or_else(|| {
        notes.push(Note::NoBeat);
        let beat = project.tempo.map_or(USUAL, |tempo| 60.0 / tempo.bpm);
        let at = project.tempo.map_or(wish.at, |tempo| {
            let bar = beat * BAR as f64;
            tempo.start + ((wish.at - tempo.start) / bar).round() * bar
        });
        Tune {
            beats: (0..=128)
                .map(|n| at + (f64::from(n) - 64.0) * beat)
                .collect(),
            first: 0,
            sections: Vec::new(),
            heard: (leader.start, leader.end),
        }
    });

    // On a bar line that has something before it
    let mut landing = tune.bar_near(wish.at);
    let start = tune.beat(leader.start);
    if tune.time(landing) > leader.end + 0.1 {
        landing -= BAR as f64;
    }
    let room = landing - start + 0.1;
    let lengths = [16.0, 8.0, 4.0, 2.0];
    let wanted = wish.beats.clamp(2.0, 16.0);
    let beats = lengths.into_iter().find(|beats| *beats <= wanted.min(room));
    let beats = beats.ok_or(Error::TooShort)?;
    if beats < wanted {
        notes.push(Note::Shorter);
    }
    let first = landing - beats;
    let time = |beat: f64| tune.time(first + beat);
    let (from, at) = (time(0.0), time(beats));
    let beat = (at - from) / beats;

    // Everybody who plays there, but not somebody who only talks.
    let concerns = |run: &&Run| {
        let near = run.start < at + beat && run.end > from + beat / 2.0;
        let is_music = run.ids == leader.ids || with_beat(run).is_some();
        near && if only_wanted {
            is_wanted(run)
        } else {
            is_music
        }
    };
    let band: Vec<Run> = all.iter().filter(concerns).cloned().collect();
    let mut every = band[0].clone();
    every.ids = band.iter().flat_map(|run| run.ids.clone()).collect();
    if wish.kind == Kind::Vocal && !band.iter().any(|run| run.has_parts) {
        return Err(Error::NeedsParts);
    }

    // On to the best part
    let is_best = tune
        .section(at + 0.1)
        .is_some_and(|section| section.label == Label::Peak);
    let goal = (wish.jump && !is_best)
        .then(|| tune.best(time(beats + 4.0), leader.end - 8.0 * beat))
        .flatten();
    if let Some(goal) = goal {
        let to = tune.time(goal);
        let later = edit.later(at, &band.iter().collect::<Vec<_>>());
        every.ids.extend(edit.leave_out(&every, at, to));
        edit.follow(&later, |time| at + (time - to).max(0.0));
    }

    // What happens to the song
    let quiet = breath(beats);
    let end = beats - quiet;
    let mut moves = Moves::default();
    // Afterwards there is more bass for a while.
    let lift = [
        (beats - EDGE / 4.0, 1.22),
        (beats + LANDING / 2.0, 1.22),
        (beats + LANDING, 1.0),
    ];
    let lifted = |before: &[(f64, f64)]| {
        let mut points = before.to_vec();
        points.extend(lift);
        line(&points)
    };
    let steady = [(beats - EDGE, 1.0)];
    let bass = |from: f64, to: f64| lifted(&[(from, 1.0), (to, 0.0), (beats - EDGE, 0.0)]);
    let swept = |most: f64| {
        line(&[
            (0.0, 0.0),
            (end, most),
            (beats - EDGE, most),
            (beats - EDGE / 4.0, 0.0),
        ])
    };
    let thinner = [(0.0, 1.0), (end - 0.1, 0.8)];
    match wish.kind {
        Kind::Riser => {
            moves.volume = gone(&thinner, end, beats);
            moves.bass = bass(beats * 0.4, beats * 0.7);
            moves.sweep = swept(0.62);
            edit.build(&tune, landing, beats, quiet, 1.0, 0.0);
        }
        Kind::Snare => {
            moves.volume = gone(&thinner, end, beats);
            moves.bass = bass(beats * 0.5, beats * 0.75);
            moves.sweep = swept(0.42);
            edit.build(&tune, landing, beats, quiet, 0.45, 0.0);
            let recipe = Recipe::Roll {
                beats: end,
                beat: (time(end) - from) / end,
            };
            edit.sound(recipe, from, 0.75);
        }
        Kind::Stutter => {
            let length = (beats / 2.0).max(4.0).min(beats);
            let since = beats - length;
            if since > 0.5 {
                moves.sweep = line(&[
                    (0.0, 0.0),
                    (since, 0.3),
                    (beats - EDGE, 0.3),
                    (beats - EDGE / 4.0, 0.0),
                ]);
            }
            moves.volume = gone(&[(0.0, 1.0)], since, beats);
            let mut on = Vec::new();
            let mut done = 0.0;
            while done < length - quiet - 0.01 {
                let step = step(length - quiet - done);
                on.push((time(since + done), time(since + done + step)));
                done += step;
            }
            let recipe = again(&edit, &every, &on, "stutter", 1.0);
            edit.sound(recipe, time(since), 0.95);
            moves.bass = lifted(&steady);
            edit.build(&tune, landing, beats, quiet, 0.5, 0.0);
        }
        Kind::Vocal => {
            let since = beats / 2.0;
            let music = gone(&[(0.0, 1.0)], since, beats);
            // A song that is not split has no voice to be left alone with.
            moves.whole = music.clone();
            moves.parts = [Vec::new(), music.clone(), music.clone(), music];
            moves.bass = lifted(&steady);
            edit.build(&tune, landing, beats, 0.0, 0.5, 0.0);
        }
        Kind::Tape => {
            let length = 3f64.min(beats - quiet);
            let since = end - length;
            let recipe = edit.bounce(&every, time(since), time(end), "tape", Turn::Stops);
            edit.sound(recipe, time(since), 1.0);
            moves.volume = gone(&[], since, beats);
            moves.bass = lifted(&steady);
            if since > 1.5 {
                edit.build(&tune, landing, beats, quiet + length, 0.45, 0.0);
            }
        }
        Kind::Double => {
            let (rest, taste) = if beats < 6.0 { (2.0, 1.0) } else { (4.0, 2.0) };
            let fake = beats - rest;
            let hush = breath(fake);
            moves.volume = gone(&thinner[..1], fake - hush, beats);
            moves.bass = bass(fake * 0.3, fake * 0.7);
            moves.sweep = line(&[
                (0.0, 0.0),
                (fake - hush, 0.55),
                (beats - EDGE, 0.55),
                (beats - EDGE / 4.0, 0.0),
            ]);
            let recipe = edit.bounce(&every, at, time(beats + taste), "tease", Turn::Steady);
            edit.sound(recipe, time(fake), 0.95);
            edit.sound(Recipe::Impact { deep: false }, time(fake), 0.55);
            edit.build(&tune, landing - rest, fake, hush, 0.9, 0.5);
        }
        Kind::Filter => {
            // Down at once, and then deeper and deeper.
            moves.volume = gone(&thinner[..1], end, beats);
            moves.sweep = line(&[
                (0.0, 0.0),
                (beats / 8.0, -0.34),
                (end, -0.74),
                (beats - EDGE, -0.74),
                (beats - EDGE / 4.0, 0.0),
            ]);
            moves.bass = lifted(&steady);
            edit.build(&tune, landing, beats, quiet, 0.5, 0.0);
        }
        Kind::Echo => {
            const APART: f64 = 0.75;
            let since = (end - 3.0).max(end / 2.0);
            let count = ((end - since) / APART).ceil() as usize;
            let on: Vec<_> = (0..count)
                .map(|n| since + n as f64 * APART)
                .map(|from| (time(from), time((from + 0.5).min(end))))
                .collect();
            let recipe = again(&edit, &every, &on, "echo", 0.62);
            edit.sound(recipe, time(since), 1.0);
            moves.volume = gone(&thinner[..1], since, beats);
            moves.bass = lifted(&steady);
            edit.build(&tune, landing, beats, quiet, 0.6, 0.0);
        }
        Kind::Spin => {
            let since = end - 1.5f64.min(end / 2.0);
            let long = time(end) - time(since);
            let recipe = edit.bounce(&every, time(since) - long, time(since), "spin", Turn::Back);
            edit.sound(recipe, time(since), 1.0);
            moves.volume = gone(&thinner[..1], since, beats);
            moves.bass = bass(beats * 0.4, since);
            edit.build(&tune, landing, beats, quiet, 0.7, 0.4);
        }
        Kind::Gate => {
            let mut open = vec![(0.0, 1.0)];
            for step in 0..(end * 4.0).round() as usize {
                let at = step as f64 / 4.0;
                let long = 0.2 - 0.08 * at / end;
                if GATE[step % 16] {
                    let ways = [
                        (0.0, 0.0),
                        (EDGE / 2.0, 1.0),
                        (long, 1.0),
                        (long + EDGE, 0.0),
                    ];
                    // The first one is open already.
                    let ways = if step == 0 { &ways[2..] } else { &ways[..] };
                    open.extend(ways.iter().map(|(after, level)| (at + after, *level)));
                }
            }
            moves.volume = gone(&open, end, beats);
            moves.bass = bass(beats * 0.3, beats * 0.7);
            moves.sweep = swept(0.34);
            edit.build(&tune, landing, beats, quiet, 0.8, 0.0);
        }
        Kind::Heart => {
            let away = (beats / 4.0).min(2.0);
            moves.volume = gone(&[(0.0, 1.0), (away, 0.55), (end - 0.1, 0.35)], end, beats);
            moves.sweep = line(&[
                (0.0, 0.0),
                (away, -0.45),
                (end, -0.56),
                (beats - EDGE, -0.56),
                (beats - EDGE / 4.0, 0.0),
            ]);
            moves.bass = lifted(&steady);
            let beat = (time(end) - from) / end;
            edit.sound(Recipe::Heart { beats: end, beat }, from, 0.9);
            edit.build(&tune, landing, beats, quiet, 0.3, 0.0);
        }
        Kind::Siren => {
            moves.volume = gone(&[(0.0, 1.0), (end - 0.1, 0.65)], end, beats);
            moves.bass = bass(beats * 0.2, beats * 0.6);
            moves.sweep = swept(0.42);
            let beat = (time(end) - from) / end;
            edit.sound(Recipe::Siren { beats: end, beat }, from, 0.8);
            edit.build(&tune, landing, beats, quiet, 0.35, 0.55);
        }
    }
    let on_time = |line: Line| -> Line {
        line.into_iter()
            .map(|(beat, value)| (time(beat), value))
            .collect()
    };
    let moves = Moves {
        volume: on_time(moves.volume),
        bass: on_time(moves.bass),
        sweep: on_time(moves.sweep),
        parts: moves.parts.map(on_time),
        whole: on_time(moves.whole),
    };
    edit.play(&every, &moves);

    // And how it lands
    edit.hit(at, beat);
    let last = band.iter().map(|run| run.end).fold(0.0, f64::max);
    let left = (last - at) / beat;
    let until = time(beats + LANDING);
    if !notes.contains(&Note::NoBeat) && left > LANDING {
        let recipe = Recipe::Groove {
            beats: LANDING,
            beat: (until - at) / LANDING,
        };
        edit.sound(recipe, at, 0.5);
        edit.sound(Recipe::Impact { deep: false }, until, 0.22);
    }

    let (project, extras) = edit.done();
    Ok(Dropped {
        project,
        extras,
        from: whole(from),
        at: whole(at),
        until: whole(until),
        beats,
        jumped: goal.is_some(),
        notes,
    })
}

/// The beginning of a stretch again and again, each time for as long as one of `on` lasts, and
/// each time at `less` of its level before.
fn again(edit: &Edit, run: &Run, on: &[(f64, f64)], key: &'static str, less: f32) -> Recipe {
    let first = on[0].0;
    let end = on[on.len() - 1].1;
    let again = |track: &Track| {
        let mut clips = Vec::new();
        for clip in track.clips.iter().filter(|clip| run.ids.contains(&clip.id)) {
            for (n, (from, to)) in on.iter().enumerate() {
                let (a, b) = (first - clip.start, first - clip.start + to - from);
                if a < 0.0 || b > clip.length {
                    continue;
                }
                let piece = lines::slice(clip, a, b);
                clips.push(Clip {
                    id: String::new(),
                    name: String::new(),
                    start: from - first,
                    gain: piece.gain * less.powi(n as i32),
                    ..piece
                });
            }
        }
        // Thinner and thinner.
        for clip in &mut clips {
            lines::filter(clip, &vec![(0.0, 0.0), (end - first, 0.45)]);
        }
        (!clips.is_empty()).then(|| Track {
            volume: track.volume,
            pan: track.pan,
            effects: track.effects.clone(),
            clips,
            ..Track::default()
        })
    };
    Recipe::Bounce {
        key,
        project: Box::new(Project {
            tracks: edit.project.tracks.iter().filter_map(again).collect(),
            ..Project::default()
        }),
        turn: Turn::Steady,
    }
}
