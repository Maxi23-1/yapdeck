//! Cutting clips, and putting another line over the one that a clip has already.

use crate::{project::line_at, Clip, Line};

/// Closer than this is the same moment.
pub const CLOSE: f64 = 0.000_05;

/// Points that a straight line would pass through anyway go, and so does a line that does nothing.
fn simplified(line: Line, rest: f32) -> Line {
    let mut kept: Line = Vec::with_capacity(line.len());
    for point in line {
        while let [.., a, b] = kept[..] {
            let t = ((b.0 - a.0) / (point.0 - a.0).max(1e-9)) as f32;
            if (a.1 + (point.1 - a.1) * t - b.1).abs() > 2e-4 {
                break;
            }
            kept.pop();
        }
        kept.push(point);
    }
    if kept.iter().all(|point| (point.1 - rest).abs() < 2e-4) {
        kept.clear();
    }
    kept
}

fn cut(line: &Line, a: f64, b: f64, rest: f32) -> Line {
    if line.is_empty() {
        return Vec::new();
    }
    let inner = line
        .iter()
        .filter(|point| point.0 > a + CLOSE && point.0 < b - CLOSE);
    let mut kept = vec![(0.0, line_at(line, a, rest))];
    kept.extend(inner.map(|point| (point.0 - a, point.1)));
    kept.push((b - a, line_at(line, b, rest)));
    simplified(kept, rest)
}

/// Only what is heard between `a` and `b`, seconds after the start of the clip.
pub fn slice(clip: &Clip, a: f64, b: f64) -> Clip {
    let length = b - a;
    let from = if clip.reverse {
        clip.from + (clip.length - b) * clip.speed
    } else {
        clip.from + a * clip.speed
    };
    let (is_start, is_end) = (a <= CLOSE, b >= clip.length - CLOSE);
    Clip {
        start: clip.start + a,
        length,
        from: from.max(0.0),
        points: cut(&clip.points, a, b, 1.0),
        sweep: cut(&clip.sweep, a, b, 0.0),
        bass: cut(&clip.bass, a, b, 1.0),
        fade_in: if is_start {
            clip.fade_in.min(length)
        } else {
            0.0
        },
        fade_out: if is_end {
            clip.fade_out.min(length)
        } else {
            0.0
        },
        ..clip.clone()
    }
}

/// The same clip at another speed. Its start stays.
pub fn at_speed(clip: &mut Clip, speed: f64) {
    let factor = clip.speed / speed;
    clip.speed = speed;
    clip.length *= factor;
    clip.fade_in *= factor;
    clip.fade_out *= factor;
    for line in [&mut clip.points, &mut clip.sweep, &mut clip.bass] {
        line.iter_mut().for_each(|point| point.0 *= factor);
    }
}

/// `old` together with `new`, whose moments are seconds of the project.
fn combine(
    clip: &Clip,
    old: &Line,
    new: &Line,
    rest: f32,
    together: impl Fn(f32, f32) -> f32,
) -> Line {
    let inside = |at: f64| at > CLOSE && at < clip.length - CLOSE;
    let mut moments = vec![0.0, clip.length];
    moments.extend(old.iter().map(|point| point.0).filter(|at| inside(*at)));
    let moved = new.iter().map(|point| point.0 - clip.start);
    moments.extend(moved.filter(|at| inside(*at)));
    moments.sort_by(f64::total_cmp);
    moments.dedup_by(|a, b| *a - *b < CLOSE);
    if !old.is_empty() {
        // Where both lines move, the result is a curve.
        let between: Vec<f64> = moments
            .windows(2)
            .flat_map(|pair| [0.25, 0.5, 0.75].map(|t| pair[0] + (pair[1] - pair[0]) * t))
            .collect();
        moments.extend(between);
        moments.sort_by(f64::total_cmp);
    }
    let both = moments.into_iter().map(|at| {
        let new = line_at(new, clip.start + at, rest);
        (at, together(line_at(old, at, rest), new))
    });
    simplified(both.collect(), rest)
}

/// Turns a clip up and down along a line, on top of what it does already.
pub fn turn(clip: &mut Clip, line: &Line) {
    if !line.is_empty() {
        clip.points = combine(clip, &clip.points, line, 1.0, |a, b| a * b);
    }
}

pub fn turn_bass(clip: &mut Clip, line: &Line) {
    if !line.is_empty() {
        clip.bass = combine(clip, &clip.bass, line, 1.0, |a, b| a * b);
    }
}

pub fn filter(clip: &mut Clip, line: &Line) {
    if !line.is_empty() {
        clip.sweep = combine(clip, &clip.sweep, line, 0.0, |a, b| {
            (a + b).clamp(-1.0, 1.0)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> Clip {
        Clip {
            start: 10.0,
            length: 8.0,
            from: 4.0,
            points: vec![(2.0, 1.0), (6.0, 0.5)],
            fade_out: 1.0,
            ..Clip::default()
        }
    }

    #[test]
    fn a_slice_sounds_like_the_same_stretch_of_the_whole() {
        for reverse in [false, true] {
            let whole = Clip { reverse, ..clip() };
            let part = slice(&whole, 3.0, 8.0);
            assert_eq!((part.start, part.length), (13.0, 5.0));
            assert_eq!(part.from, if reverse { 4.0 } else { 7.0 });
            for n in 0..=50 {
                let at = f64::from(n) / 10.0;
                assert!((part.envelope(at) - whole.envelope(at + 3.0)).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn a_new_line_keeps_what_the_user_drew() {
        let mut changed = clip();
        turn(&mut changed, &vec![(12.0, 1.0), (16.0, 0.0), (17.0, 1.0)]);
        let level = |at: f64| line_at(&changed.points, at, 1.0);
        assert_eq!(level(1.0), 1.0);
        assert!((level(4.0) - 0.75 * 0.5).abs() < 0.01);
        assert!(level(6.0).abs() < 1e-3);
        assert!((level(7.5) - 0.5).abs() < 1e-3);
        // One that does nothing leaves nothing behind.
        let mut same = Clip {
            points: Vec::new(),
            ..clip()
        };
        turn(&mut same, &vec![(11.0, 1.0), (12.0, 1.0)]);
        assert!(same.points.is_empty());
    }

    #[test]
    fn another_speed_moves_everything_along() {
        let mut fast = clip();
        at_speed(&mut fast, 2.0);
        assert_eq!((fast.start, fast.length, fast.fade_out), (10.0, 4.0, 0.5));
        assert_eq!(fast.points, vec![(1.0, 1.0), (3.0, 0.5)]);
    }
}
