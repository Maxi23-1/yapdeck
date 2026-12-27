//! Songs were made at different levels, and so are their parts. Drops have to be equally strong, and
//! nothing may be louder than they are.

use crate::plan::{Kind, Section};

/// Share of a difference between drops that is taken away.
const PULL: f32 = 0.85;
/// Seconds before a section in which the level moves to that of the new one.
const MOVE: f64 = 0.06;

/// Decibels for every section. `level` tells how loud a stretch of seconds is.
pub fn even(sections: &[Section], level: impl Fn(f64, f64) -> f32) -> Vec<f32> {
    let levels: Vec<f32> = sections
        .iter()
        .map(|part| level(part.from, part.to))
        .collect();
    let is_strong = |part: &Section| matches!(part.kind, Kind::Drop | Kind::Final);
    let mut strong: Vec<f32> = sections
        .iter()
        .zip(&levels)
        .filter(|(part, _)| is_strong(part))
        .map(|(_, level)| *level)
        .collect();
    if strong.is_empty() {
        return vec![0.0; sections.len()];
    }
    strong.sort_by(f32::total_cmp);
    // Of two, the louder one is what the others are measured by.
    let top = strong[strong.len() / 2];
    sections
        .iter()
        .zip(levels)
        .map(|(part, is)| match part.kind {
            Kind::Drop | Kind::Final => ((top - is) * PULL).clamp(-3.0, 4.5),
            Kind::Verse | Kind::Build if is < top - 6.0 => (top - 6.0 - is).min(3.0),
            Kind::Verse | Kind::Build => (top - 1.5 - is).clamp(-3.0, 0.0),
            _ => (top - 2.0 - is).clamp(-3.0, 0.0),
        })
        .collect()
}

/// The gain at a moment, from what [`even`] found.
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
            Kind::Verse,
            Kind::Final,
        ];
        let levels = [-20.0, -11.0, -13.0, -25.0, -18.0];
        let sections: Vec<Section> = kinds
            .iter()
            .enumerate()
            .map(|(n, kind)| Section {
                kind: *kind,
                from: n as f64 * 10.0,
                to: (n + 1) as f64 * 10.0,
                voice: None,
                drums: None,
                music: None,
                fit: 1.0,
                harmony: 1.0,
            })
            .collect();
        let moves = even(&sections, |from, _| levels[(from / 10.0) as usize]);
        let after: Vec<f32> = levels.iter().zip(&moves).map(|(a, b)| a + b).collect();
        assert!((after[2] - after[4]).abs() < 1.0, "{after:?}");
        assert!(after[1] < after[2] && after[3] > levels[3], "{after:?}");
        assert_eq!(moves[0], 0.0);

        let gain = |time| 20.0 * gain_at(&sections, &moves, time).log10();
        assert!((gain(35.0) - moves[3]).abs() < 1e-3);
        assert!((gain(39.97) - (moves[3] + moves[4]) / 2.0).abs() < 0.01);
        assert!((gain(40.0) - moves[4]).abs() < 1e-3 && (gain(60.0) - moves[4]).abs() < 1e-3);
    }
}
