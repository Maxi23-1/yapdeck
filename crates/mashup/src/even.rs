//! Songs were made at different levels, and so are their parts. What was made is measured, and then
//! every section gets the loudness that suits it, and every voice its place in front of its music.

use crate::{
    lanes::above,
    plan::{mood, Kind, Lane, Section},
    study::db,
    tone::{Levels, LEVEL_STEP},
    RATE,
};

/// Decibels by which the first beats of a drop are louder than the last ones before it.
const LANDS: f32 = 3.0;
/// Share of a difference that is taken away.
const PULL: f32 = 0.9;
/// Seconds before a section in which the level moves to that of the new one.
const MOVE: f64 = 0.06;
/// Decibels by which words should stand out from the music where they are understood, most of the
/// time and in their weaker moments.
const CLEAR: [f32; 2] = [1.5, -3.0];

/// Decibels for every section. `level` tells how loud a stretch of seconds is.
pub fn even(sections: &[Section], contrast: f32, level: impl Fn(f64, f64) -> f32) -> Vec<f32> {
    let levels: Vec<f32> = sections
        .iter()
        .map(|part| level(part.from, part.to))
        .collect();
    let highest = sections
        .iter()
        .map(|part| mood(part.kind))
        .fold(f32::MIN, f32::max);
    let mut strong: Vec<f32> = sections
        .iter()
        .zip(&levels)
        .filter(|(part, _)| mood(part.kind) > highest - 0.5)
        .map(|(_, level)| *level)
        .collect();
    if strong.is_empty() {
        return Vec::new();
    }
    strong.sort_by(f32::total_cmp);
    // Of two, the louder one is what the others are measured by.
    let top = strong[strong.len() / 2];
    let mut moves: Vec<f32> = sections
        .iter()
        .zip(levels)
        .map(|(part, is)| {
            let wanted = top + (mood(part.kind) - highest) * contrast;
            ((wanted - is) * PULL).clamp(-8.0, 5.0)
        })
        .collect();
    // What counts is the moment itself, so whatever comes before a thin beginning steps back.
    for (n, pair) in sections.windows(2).enumerate() {
        let (build, drop) = (&pair[0], &pair[1]);
        let most = match (build.kind, drop.kind) {
            (Kind::Build, _) => 3.0,
            (_, Kind::Drop) => 1.5,
            _ => 0.0,
        };
        if most > 0.0 {
            let beats = |part: &Section, count: f64| count * 60.0 / part.bpm;
            let (from, to) = (beats(build, 10.0), beats(build, 2.0));
            let before = level(build.to - from, build.to - to) + moves[n];
            let after = level(drop.from, drop.from + beats(drop, 8.0)) + moves[n + 1];
            moves[n] -= (LANDS - (after - before)).clamp(0.0, most);
        }
    }
    moves
}

/// Decibels for each voice in each section, so that it stands where it should over the music.
pub fn place(sections: &[Section], lanes: &[&Lane], levels: &[Levels]) -> Vec<Vec<f32>> {
    let step = |time: f64| (time * f64::from(RATE) / LEVEL_STEP as f64) as usize;
    let is_voice = |lane: &Lane| lane.lead || lane.guest;
    let mut moves = vec![vec![0.0; sections.len()]; lanes.len()];
    for (at, section) in sections.iter().enumerate() {
        let steps = step(section.from)..step(section.to);
        let sum = |wanted: &dyn Fn(&Lane) -> bool| -> Vec<[f32; 2]> {
            let mut sum = vec![[0.0; 2]; steps.len()];
            let chosen = lanes.iter().zip(levels).filter(|(lane, _)| wanted(lane));
            for (_, levels) in chosen {
                for (sum, x) in sum.iter_mut().zip(levels.steps.iter().skip(steps.start)) {
                    sum[0] += x[0];
                    sum[1] += x[1];
                }
            }
            sum
        };
        let (voice, music) = (sum(&|lane| lane.lead), sum(&|lane| !is_voice(lane)));
        let top = voice.iter().map(|x| x[0]).fold(0.0, f32::max);
        let (mut a, mut b) = (1e-9f32, 1e-9f32);
        let mut words: Vec<f32> = Vec::new();
        for (voice, music) in voice
            .iter()
            .zip(&music)
            .filter(|(voice, _)| voice[0] > top * 0.05)
        {
            a += voice[0];
            b += music[0];
            words.push(db(voice[1]) - db(music[1]));
        }
        if words.len() < 10 || top < 1e-6 {
            continue;
        }
        let loud = above(section.kind) - (db(a) - db(b));
        words.sort_by(f32::total_cmp);
        let [usual, weak] = [2, 5].map(|part| words[words.len() / part]);
        let clear = (CLEAR[0] - usual).max(CLEAR[1] - weak);
        // It may come forward for the words, but not until it is all there is.
        let by = loud.max(clear.min(loud + 3.0)).clamp(-6.0, 6.0);
        for (moves, lane) in moves.iter_mut().zip(lanes) {
            if is_voice(lane) {
                moves[at] = by;
            }
        }
    }
    moves
}

/// The gain at a moment, from the decibels of each section.
pub fn gain_at(sections: &[Section], moves: &[f32], time: f64) -> f32 {
    let at = sections.partition_point(|part| part.to <= time);
    let get = |at: usize| moves.get(at).or(moves.last()).copied().unwrap_or(0.0);
    let left = sections.get(at).map_or(f64::MAX, |part| part.to - time);
    let t = if at + 1 < sections.len() {
        (1.0 - left / MOVE).max(0.0) as f32
    } else {
        0.0
    };
    10f32.powf((get(at) + (get(at + 1) - get(at)) * t) / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_are_equally_strong_and_nothing_is_louder() {
        let kinds = [
            Kind::Intro,
            Kind::Verse,
            Kind::Drop,
            Kind::Build,
            Kind::Drop,
        ];
        let levels = [-20.0, -11.0, -13.0, -11.0, -16.0];
        let sections: Vec<Section> = kinds
            .iter()
            .enumerate()
            .map(|(n, kind)| Section {
                kind: *kind,
                from: n as f64 * 10.0,
                to: (n + 1) as f64 * 10.0,
                voices: Vec::new(),
                drums: None,
                music: None,
                bpm: 120.0,
                fit: 1.0,
                harmony: 1.0,
                turns: Vec::new(),
            })
            .collect();
        let moves = even(&sections, 1.0, |from, _| levels[(from / 10.0) as usize]);
        let after: Vec<f32> = levels.iter().zip(&moves).map(|(a, b)| a + b).collect();
        assert!((after[2] - after[4]).abs() < 1.0, "{after:?}");
        // A drop is clearly louder than what leads to it.
        assert!(
            after[4] - after[3] > 2.5 && after[1] < after[2] - 2.0,
            "{after:?}"
        );

        let gain = |time| 20.0 * gain_at(&sections, &moves, time).log10();
        assert!((gain(35.0) - moves[3]).abs() < 1e-3);
        assert!((gain(39.97) - (moves[3] + moves[4]) / 2.0).abs() < 0.01);
        assert!((gain(40.0) - moves[4]).abs() < 1e-3 && (gain(60.0) - moves[4]).abs() < 1e-3);
    }
}
