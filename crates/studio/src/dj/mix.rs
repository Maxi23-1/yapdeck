//! A way from one song into the next, or through a whole row of them.

use super::{
    edit::{Edit, Moves},
    lines,
    sounds::{Recipe, Turn},
    style::{breath, choose, Match, Style},
    tune::{song_of, Run, Tune, BAR},
    whole, Error, Extra, Names, Note, Songs,
};
use crate::{Clip, Line, Project};
use serde::{Deserialize, Serialize};
use yapdeck_beat::Song;
use yapdeck_dsp::EffectConfig;

/// Further apart than this, as the logarithm of their ratio, tempos are not brought together.
const FAR: f64 = 0.115;
/// A beat without one, in seconds.
const USUAL: f64 = 0.5;
/// The new song begins this much before its first beat, so that no drum loses its attack.
const EARLY: f64 = 0.012;
/// Beats in which a song goes back to its own tempo.
const GLIDE: f64 = 32.0;
/// Seconds in which one piece blends into the next where the tempo begins to move.
const JOINT: f64 = 0.02;
/// Closer than this, a tempo is the same.
const SAME: f64 = 2e-4;
/// Beats in which a tape stops.
const TAPE: f64 = 3.0;

/// What the user wants between two songs. Whatever is left open is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Join {
    pub style: Option<Style>,
    pub beats: Option<f64>,
    /// The new song comes in with its best part instead of its beginning.
    pub best: Option<bool>,
    /// The new song goes back to its own tempo afterwards.
    pub back: Option<bool>,
}

/// What was done between two songs.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Joined {
    /// A clip of each song.
    pub clips: [String; 2],
    pub style: Style,
    pub beats: f64,
    pub best: bool,
    pub back: bool,
    /// Seconds of the project in which it happens.
    pub from: f64,
    pub to: f64,
    /// How much faster the new song had to go, 1 for not at all.
    pub tempo: f64,
    /// How much louder it was made, in dB.
    pub level: f32,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug)]
pub struct Mixed {
    pub project: Project,
    pub joins: Vec<Joined>,
    pub extras: Vec<Extra>,
}

/// Mixes each song of `row` into the next. Each is any clip of it. Everything that comes later on
/// the timeline moves along.
pub fn mix(
    project: &Project,
    songs: &Songs,
    row: &[String],
    joins: &[Join],
    names: &Names,
    new_id: &mut dyn FnMut() -> String,
) -> Result<Mixed, Error> {
    let mut edit = Edit::new(project, names, new_id);
    let mut done = Vec::new();
    let mut old = row.first().ok_or(Error::Gone)?.clone();
    for (turn, new) in row.iter().skip(1).enumerate() {
        let join = joins.get(turn).copied().unwrap_or_default();
        let (joined, last) = one(&mut edit, songs, &old, new, join, turn)?;
        done.push(joined);
        old = last;
    }
    let (project, extras) = edit.done();
    Ok(Mixed {
        project,
        joins: done,
        extras,
    })
}

/// Longest way of four, eight, ... beats that is not longer than `most`, down to one bar.
fn round_down(most: f64) -> f64 {
    let mut beats = 64.0;
    while beats > most && beats > BAR as f64 {
        beats /= 2.0;
    }
    beats
}

/// How loud a song is where it lies, in dB.
fn loudness(edit: &Edit, run: &Run, song: &Song) -> f32 {
    let holds = |clip: &Clip| clip.id == run.lead.id;
    let track = edit
        .project
        .tracks
        .iter()
        .find(|track| track.clips.iter().any(holds));
    let track = track.map_or(1.0, |track| track.volume);
    song.loudness + 20.0 * (run.lead.gain * track).max(1e-3).log10()
}

/// How much faster the new song has to go to be as fast as the old one, and how many of the old
/// one's beats go to one of its own. Half and double are the same pulse.
fn fold(old: f64, new: f64) -> (f64, f64) {
    let (mut factor, mut each) = (new / old, 1.0);
    while factor > std::f64::consts::SQRT_2 && each < 4.0 {
        factor /= 2.0;
        each *= 2.0;
    }
    while factor < std::f64::consts::FRAC_1_SQRT_2 && each > 0.25 {
        factor *= 2.0;
        each /= 2.0;
    }
    (factor, each)
}

fn keys_fit(old: (&Run, Option<&Song>), new: (&Run, Option<&Song>)) -> bool {
    const SURE: f32 = 0.35;
    let key = |(run, song): (&Run, Option<&Song>)| {
        let song = song.filter(|song| song.key_sure >= SURE)?;
        Some(song.key?.shifted(run.lead.pitch.round() as i32))
    };
    match (key(old), key(new)) {
        (Some(old), Some(new)) => old.fits(new),
        _ => true,
    }
}

/// The best bar line of the old song for a way of `beats` beats: late, at the start of a phrase, and
/// while it is still loud enough that nobody notices it leaving.
fn leave(tune: &Tune, run: &Run, beats: f64) -> Option<f64> {
    let last = tune.beat(run.end.min(tune.heard.1)) + 0.15;
    // A bar of the song on its own comes first, if there is that much of it.
    let first = tune.beat(run.start) - 0.2;
    let first = first + (BAR as f64).min((last - beats - first) / 2.0);
    let mut at = tune.first as f64 + ((last - beats - tune.first as f64) / 4.0).floor() * 4.0;
    let mut best: Option<(f64, f32)> = None;
    // Not more than this many beats of the song are given up.
    let lowest = first.max(at - 64.0).max(first + (at - first) * 0.6);
    while at >= lowest {
        let energy = |beat: f64| {
            let section = tune.section(tune.time(beat));
            section.map_or(0.5, |section| section.energy)
        };
        let quiet = (0.45 - energy(at + beats * 0.25)).max(0.0) * 6.0;
        let lost = (last - beats - at) as f32 / 16.0;
        let score = tune.phrase(at) - quiet - lost;
        if best.is_none_or(|best| score > best.1) {
            best = Some((at, score));
        }
        at -= BAR as f64;
    }
    best.map(|best| best.0)
}

/// Where the new song starts: its first bar, or one a little later if its phrases count from there.
fn enter(tune: &Tune, run: &Run) -> f64 {
    let first = tune.bar_after(run.start.max(tune.heard.0));
    let next = |beat: f64| {
        let later = tune
            .sections
            .iter()
            .map(|section| tune.beat(section.from).round());
        later
            .filter(|from| *from >= beat - 0.5)
            .fold(f64::MAX, f64::min)
    };
    let part = next(first);
    if part == f64::MAX {
        return first;
    }
    // An odd bar at the start would put all that follows between the phrases of the other song.
    let odd = (part - first).rem_euclid(16.0);
    if odd > 0.5 && odd < 12.5 && part - first < 64.0 {
        first + (odd / 4.0).round() * 4.0
    } else {
        first
    }
}

/// Where the new song gets going, if it has a quiet beginning. `first` is where it could start.
fn wake(tune: &Tune, run: &Run, first: f64, least: f32) -> f64 {
    // Nobody wants to lose half of a song because all of it is calm.
    let last = tune.beat(run.start + run.length() * 0.45);
    let loud = tune.sections.iter().filter(|part| part.energy >= least);
    let bars = loud
        .map(|part| ((tune.beat(part.from) - first) / BAR as f64).round())
        .find(|bars| *bars >= 0.0);
    bars.map(|bars| first + bars * BAR as f64)
        .filter(|beat| *beat <= last)
        .unwrap_or(first)
}

/// `line` counts beats from the beat `start` on, the result seconds of the project.
fn on_time(tune: &Tune, start: f64, line: &Line) -> Line {
    line.iter()
        .map(|(beat, value)| (tune.time(start + beat), *value))
        .collect()
}

fn timed(tune: &Tune, start: f64, moves: Moves) -> Moves {
    let line = |line: Line| on_time(tune, start, &line);
    Moves {
        volume: line(moves.volume),
        bass: line(moves.bass),
        sweep: line(moves.sweep),
        parts: moves.parts.map(line),
        whole: line(moves.whole),
    }
}

fn effect(kind: &str, params: &[(&str, f64)]) -> EffectConfig {
    EffectConfig {
        kind: kind.into(),
        enabled: true,
        params: params
            .iter()
            .map(|(id, value)| ((*id).to_owned(), *value as f32))
            .collect(),
    }
}

fn one(
    edit: &mut Edit,
    songs: &Songs,
    old: &str,
    new: &str,
    join: Join,
    turn: usize,
) -> Result<(Joined, String), Error> {
    const LEAST: f64 = 1.0;
    let (a, mut b) = (edit.run(old)?, edit.run(new)?);
    if a.ids.iter().any(|id| b.ids.contains(id)) {
        return Err(Error::Gone);
    }
    if a.length() < LEAST || b.length() < LEAST {
        return Err(Error::TooShort);
    }
    let known = |run: &Run| {
        let song = song_of(&edit.project, &run.lead.media);
        let song = songs.get(song).or_else(|| songs.get(&run.lead.media));
        song.cloned()
    };
    let (song_a, song_b) = (known(&a), known(&b));
    let (song_a, song_b) = (song_a.as_deref(), song_b.as_deref());
    let was = b.clone();
    let later = edit.later(was.start, &[&a, &b]);
    let mut notes = Vec::new();

    // Tempo
    let tune_a = song_a.and_then(|song| a.tune(song));
    let tune_b = song_b.and_then(|song| b.tune(song));
    let has_beat = tune_a.is_some() && tune_b.is_some();
    if !has_beat {
        notes.push(Note::NoBeat);
    }
    let pace = tune_a.as_ref().map_or(USUAL, |tune| tune.pace(a.end));
    let tune_a = tune_a.unwrap_or_else(|| a.even(song_a, pace, true));
    let (factor, each) = match &tune_b {
        Some(tune) if has_beat => fold(pace, tune.pace(b.start)),
        _ => (1.0, 1.0),
    };
    let in_time = has_beat && factor.ln().abs() < FAR;
    if has_beat && !in_time {
        notes.push(Note::FarTempo);
    }

    // Style
    let is_sung = |song: &Song| {
        let end = a.moment(a.end - 12.0);
        let section = song.sections.iter().rfind(|section| section.from <= end);
        section.is_some_and(|section| section.voice > 0.3)
    };
    let has_best = song_b.is_some_and(|song| song.sections.len() > 2);
    let style = join.style.unwrap_or_else(|| {
        let songs = Match {
            in_time,
            has_beat,
            keys_fit: keys_fit((&a, song_a), (&b, song_b)),
            singer: a.has_parts && b.has_parts && song_a.is_some_and(is_sung),
            has_best,
        };
        choose(songs, turn)
    });
    if style == Style::Singer && !a.has_parts {
        return Err(Error::NeedsParts);
    }
    // Without a common beat the new one waits until the old one is gone.
    let overlaps = style.overlaps() && (in_time || style != Style::Epic);
    let best = join.best.unwrap_or(style.wants_best()) && has_best;

    // The new one goes as fast as the old one where both are heard.
    let own_speed = b.lead.speed;
    let follows = in_time && (overlaps || style == Style::Cut || edit.project.tempo.is_some());
    if follows && (factor - 1.0).abs() > SAME {
        edit.speed(&b, factor);
        b = edit.run(new)?;
    }
    let tune_of = |run: &Run| {
        let tune = song_b.and_then(|song| run.tune(song));
        tune.unwrap_or_else(|| run.even(song_b, pace, false))
    };
    let mut tune_b = tune_of(&b);

    // How long
    let wanted = join.beats.unwrap_or(style.beats()).clamp(4.0, 64.0);
    let room_a = tune_a.beat(a.end.min(tune_a.heard.1)) - tune_a.beat(a.start);
    let room_b = (tune_b.beat(b.end) - tune_b.beat(b.start)) * each;
    let first = enter(&tune_b, &b);
    let peak = best
        .then(|| tune_b.best(tune_b.time(first), b.end - b.length() * 0.15))
        .flatten()
        .filter(|peak| *peak > first + 0.5);
    let mut most = room_a * 0.6;
    if overlaps {
        most = most.min(room_b * 0.5);
        if let Some(peak) = peak {
            most = most.min((peak - first) * each);
        }
        if !has_beat {
            most = most.min(16.0);
        } else if !in_time {
            // Beats that do not fit are only heard together for a moment.
            most = most.min(4.0);
        }
    }
    let beats = round_down(wanted.min(most + 0.1));
    if beats < wanted && (in_time || !overlaps) {
        notes.push(Note::Shorter);
    }
    let start = leave(&tune_a, &a, beats).ok_or(Error::TooShort)?;
    let landing = start + beats;
    let (from, to) = (tune_a.time(start), tune_a.time(landing));
    // Its best part comes when the old one is gone.
    let entry = match peak {
        Some(peak) if overlaps => peak - beats / each,
        Some(peak) => peak,
        None if join.best.is_some() => first,
        // The old one leaves while the new one is still quiet.
        None => {
            let awake = wake(&tune_b, &b, first, style.lands_on());
            let early = if overlaps { beats / each } else { 0.0 };
            (awake - early).max(first)
        }
    };
    if peak.is_none() && tune_b.time(entry) - tune_b.time(first) > 4.0 {
        notes.push(Note::Skipped);
    }

    // Beat on beat
    let (meets, early) = if overlaps {
        (start, 0.0)
    } else {
        (landing, EARLY)
    };
    let mut by = tune_a.time(meets) - tune_b.time(entry);
    if follows && overlaps {
        let pairs = |tune: &Tune| -> Vec<(f64, f64)> {
            let count = (beats / each).floor().max(1.0) as usize;
            let pair = |n: f64| (tune_a.time(start + n * each), tune.time(entry + n));
            (0..=count).map(|n| pair(n as f64)).collect()
        };
        let slope = slope(&pairs(&tune_b));
        if (slope - 1.0).abs() > SAME / 2.0 && (slope - 1.0).abs() < 0.05 {
            edit.speed(&b, slope);
            b = edit.run(new)?;
            tune_b = tune_of(&b);
        }
        let pairs = pairs(&tune_b);
        by = pairs.iter().map(|(old, new)| old - new).sum::<f64>() / pairs.len() as f64;
    }
    // Cut before it moves, as its beginning could end up before the start of the project.
    b = edit.trim(&b, (tune_b.time(entry) - early).max(b.start), f64::MAX)?;
    edit.shift(&b, by);
    b = edit.run(&b.lead.id)?;

    // What is heard of the old one
    let tape = TAPE.min(beats);
    let stops = match style {
        Style::Tape => tune_a.time(landing - tape),
        Style::Singer => tune_a.time(start + beats * 0.76),
        Style::Riser | Style::Epic => tune_a.time(landing - breath(beats)),
        Style::Echo | Style::Wash | Style::Cut => to - early,
        Style::Smooth | Style::Bass | Style::Filter => to,
    };
    edit.each(&a, |clip| clip.fade_out = 0.0);
    edit.each(&b, |clip| clip.fade_in = 0.0);
    let slowed =
        (style == Style::Tape).then(|| edit.bounce(&a, stops, to - early, "tape", Turn::Stops));
    let a = edit.trim(&a, f64::MIN, stops)?;
    let (moves_a, moves_b) = style.moves(beats);
    edit.play(&a, &timed(&tune_a, start, moves_a));
    if overlaps {
        edit.play(&b, &timed(&tune_a, start, moves_b));
    }

    // As loud as the one before
    let mut level = 0.0;
    if let (Some(song_a), Some(song_b)) = (song_a, song_b) {
        let off = loudness(edit, &a, song_a) - loudness(edit, &b, song_b);
        if off.abs() > 1.0 && off.is_finite() {
            level = off.clamp(-9.0, 6.0);
            edit.each(&b, |clip| clip.gain *= 10f32.powf(level / 20.0));
        }
    }
    edit.make_way(&b);

    // Sounds of their own
    let beat = (to - from) / beats;
    let last = |count: f64| tune_a.time(landing - count);
    match style {
        Style::Echo => {
            let time = (beat * 750.0).clamp(60.0, 1400.0);
            let params = [
                ("time", time),
                ("feedback", 62.0),
                ("tone", 5200.0),
                ("mix", 50.0),
            ];
            let from = last(2f64.min(beats / 2.0));
            edit.tail(&a, from, &effect("echo", &params));
        }
        Style::Wash => {
            let params = [
                ("size", 100.0),
                ("decay", 5.0),
                ("damping", 7000.0),
                ("mix", 58.0),
            ];
            let from = last(4f64.min(beats / 2.0));
            edit.tail(&a, from, &effect("reverb", &params));
        }
        Style::Riser | Style::Epic => {
            let rise = if style == Style::Epic {
                (beats / 2.0).max(4.0)
            } else {
                beats
            };
            edit.build(&tune_a, landing, rise, breath(beats), 0.85, 0.6);
            edit.hit(to, beat);
        }
        Style::Tape => {
            edit.sound(slowed.ok_or(Error::TooShort)?, stops, 1.0);
        }
        _ => {}
    }

    // Back to its own tempo
    let tempo = b.lead.speed / own_speed;
    let is_other = (tempo - 1.0).abs() > SAME;
    let usual = edit.project.tempo.is_none() && (tempo - 1.0).abs() > 0.008;
    let moments = (b.moment(b.start), b.moment(b.end));
    let mut knots = vec![(moments.0, b.start), (moments.1, b.end)];
    let mut back = false;
    if is_other && join.back.unwrap_or(usual) {
        if let Some((last, way)) = go_back(edit, &b, &tune_b, by, to, own_speed) {
            knots.splice(1.., way);
            knots.push((moments.1, last.end));
            b = last;
            back = true;
        }
    }

    // Whatever lies on the song or after it goes along.
    let end = b.end;
    edit.follow(&later, |time| {
        if time > was.end - 0.001 {
            time - was.end + end
        } else {
            follow_song(&knots, was.moment(time))
        }
    });

    let joined = Joined {
        clips: [a.lead.id.clone(), b.lead.id.clone()],
        style,
        beats,
        best: peak.is_some(),
        back,
        from: whole(from),
        to: whole(to),
        tempo,
        level,
        notes,
    };
    Ok((joined, b.lead.id))
}

/// How much faster the second of each pair has to go to keep up with the first.
fn slope(pairs: &[(f64, f64)]) -> f64 {
    let count = pairs.len() as f64;
    let x0 = pairs.iter().map(|pair| pair.0).sum::<f64>() / count;
    let y0 = pairs.iter().map(|pair| pair.1).sum::<f64>() / count;
    let (mut xy, mut xx) = (0.0, 0.0);
    for (x, y) in pairs {
        xy += (x - x0) * (y - y0);
        xx += (x - x0) * (x - x0);
    }
    if xx > 0.0 {
        xy / xx
    } else {
        1.0
    }
}

/// When a moment of a song is heard now. `knots` are moments and their times.
fn follow_song(knots: &[(f64, f64)], moment: f64) -> f64 {
    let way = |pair: &[(f64, f64)]| (moment - pair[0].0) / (pair[1].0 - pair[0].0);
    let first = knots[0].1;
    let last = knots[knots.len() - 1].1;
    let on = knots
        .windows(2)
        .find(|pair| (0.0..=1.0).contains(&way(pair)))
        .map(|pair| pair[0].1 + (pair[1].1 - pair[0].1) * way(pair));
    on.unwrap_or_else(|| if way(&knots[..2]) < 0.0 { first } else { last })
}

/// Lets a song glide to another speed at a phrase line after `after`. Returns its last piece, and
/// moments of the song on the way with their new times. `None` if there is not enough of it left.
fn go_back(
    edit: &mut Edit,
    run: &Run,
    tune: &Tune,
    by: f64,
    after: f64,
    speed: f64,
) -> Option<(Run, Vec<(f64, f64)>)> {
    const HALF: f64 = JOINT / 2.0;
    if run.lead.reverse || run.lead.pitch.abs() > 12.0 {
        return None;
    }
    // The beats were counted before the song was moved.
    let least = tune.bar_after(after - by) + 16.0;
    let phrase = (0..8).map(|bar| least + f64::from(bar * 4));
    let first = phrase.clone().find(|beat| tune.phrase(*beat) >= 1.0);
    let first = first.unwrap_or(least);
    let (from, to) = (tune.time(first) + by, tune.time(first + GLIDE) + by);
    if tune.beat(run.end - by) < first + GLIDE + 16.0 {
        return None;
    }
    let clips: Vec<Clip> = run
        .ids
        .iter()
        .filter_map(|id| edit.clip(id))
        .filter(|clip| clip.end() > from - JOINT && clip.start < to + JOINT)
        .cloned()
        .collect();
    let covers = |clip: &Clip| clip.start < from - JOINT && clip.end() > to + JOINT;
    if clips.is_empty() || !clips.iter().all(covers) {
        return None;
    }
    let speeds = (run.lead.speed, speed);
    let (m0, m1) = (run.moment(from), run.moment(to));
    let length = 2.0 * (m1 - m0) / (speeds.0 + speeds.1);
    let mut last = None;
    for clip in clips {
        let inside = |time: f64| time - clip.start;
        let mut before = lines::slice(&clip, 0.0, inside(from + HALF));
        before.fade_out = JOINT;

        let (a, b) = (m0 - speeds.0 * HALF, m1 + speeds.1 * HALF);
        let recipe = Recipe::Glide {
            media: clip.media.clone(),
            part: edit.part(&clip.media),
            from: a,
            to: b,
            speeds,
            pitch: clip.pitch,
        };
        let media = edit.need(recipe);
        let on_way = lines::slice(&clip, inside(from - HALF), inside(run.when(b)));
        let mut glide = Clip {
            speed: on_way.length / media.duration,
            ..on_way
        };
        lines::at_speed(&mut glide, 1.0);
        glide = Clip {
            id: edit.new_id(),
            media: media.id,
            start: whole(from - HALF),
            length: media.duration,
            from: 0.0,
            pitch: 0.0,
            fade_in: JOINT,
            fade_out: JOINT,
            ..glide
        };

        let mut after = lines::slice(&clip, inside(run.when(b - speeds.1 * JOINT)), clip.length);
        lines::at_speed(&mut after, speed);
        after.id = edit.new_id();
        after.start = whole(glide.end() - JOINT);
        after.fade_in = JOINT;
        last = Some(after.id.clone());
        edit.replace(&clip.id, vec![before, glide, after]);
    }
    let last = edit.run(&last?).ok()?;
    let way = (0..=8).map(|n| {
        let t = length * f64::from(n) / 8.0;
        let moment = m0 + speeds.0 * t + (speeds.1 - speeds.0) * t * t / (2.0 * length);
        (moment, from + t)
    });
    Some((last, way.collect()))
}
