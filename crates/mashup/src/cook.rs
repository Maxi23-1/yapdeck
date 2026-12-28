//! What a producer tries once the arrangement stands: a bar in which only the voice is left, a bar
//! of drums before everything comes back, filters where songs change hands, chords that are chopped
//! in a build-up, a last part that is higher than the rest. Every idea is made and listened to, and
//! only stays if the whole does not suffer.

use crate::{
    chance::share,
    ear::{listen, Heard},
    lanes::{has_drums, value_at, words, Lanes, CLOSED, OFF},
    plan::{Clip, Curve, Effect, Kind, Lane, Plan, Stem},
    study::{DRUMS, REST},
    wish::Preset,
};

/// Decibels that nothing is heard of any more.
const GONE: f32 = -50.0;

/// Moves a curve up and down by another one, which begins and ends with nothing. What is closed
/// stays closed.
fn bend(curve: &mut Curve, shape: &[(f64, f32)]) {
    let mut points = curve.clone();
    points.extend(
        shape
            .iter()
            .map(|point| (point.0, value_at(curve, point.0))),
    );
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    for point in &mut points {
        if point.1 > CLOSED + 10.0 {
            point.1 += value_at(shape, point.0);
        }
    }
    *curve = points;
}

/// Lets a filter move for a while and come back to where it was. False if it is busy.
fn sweep(curve: &mut Curve, path: &[(f64, f32)]) -> bool {
    let (Some(first), Some(last)) = (path.first(), path.last()) else {
        return false;
    };
    let rests = value_at(curve, first.0);
    let inside = |point: &(f64, f32)| (first.0..=last.0).contains(&point.0);
    let is_busy = curve.iter().any(|point| inside(point) && point.1 != rests);
    if is_busy || value_at(curve, last.0) != rests {
        return false;
    }
    let mut points: Curve = curve
        .iter()
        .copied()
        .filter(|point| !inside(point))
        .collect();
    points.push((first.0, rests));
    points.extend(&path[1..path.len() - 1]);
    points.push((last.0, rests));
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    *curve = points;
    true
}

/// Hertz on the way from one to another, as the ear hears it.
fn between(from: f32, to: f32, t: f32) -> f32 {
    from * (to / from).powf(t)
}

fn plays(lane: &Lane, from: f64, to: f64) -> bool {
    let covers = |clip: &Clip| clip.at <= from + 0.05 && clip.at + clip.beats >= to - 0.05;
    lane.clips.iter().any(covers)
}

fn is_music(lane: &Lane) -> bool {
    !lane.lead && !lane.guest
}

#[derive(Clone, Copy, Debug)]
enum Move {
    /// The last bar before this beat belongs to the voice alone.
    Bare(f64),
    /// Or to the drums.
    Beat(f64),
    /// The chords that leave at the end of a section sink under water, and the new ones rise.
    Filter(usize),
    /// The chords of a build-up are chopped into eighths.
    Gate(usize),
    /// Everything from this section on is higher.
    Lift(usize),
}

struct Idea {
    act: Move,
    span: usize,
    /// How much it is worth if nothing speaks against it.
    worth: f32,
}

pub fn cook(base: &Lanes, plan: Plan, heard: Heard) -> (Plan, Heard) {
    let taste = base.taste;
    let together = taste.preset != Preset::Medley;
    let mut best = (plan, heard);
    // One that stands alone for long after all is told to step back for the others.
    for (from, to) in best.1.lonely.clone() {
        for song in best.0.used.clone() {
            let mut next = best.0.clone();
            let shape = [(from, 0.0), (from + 1.0, 5.0), (to - 1.0, 5.0), (to, 0.0)];
            for lane in next.lanes.iter_mut().filter(|lane| lane.song == song) {
                bend(&mut lane.gain, &shape);
            }
            let heard = listen(base.stage, &next, together);
            if heard.lonely.len() < best.1.lonely.len() {
                best = (next, heard);
                break;
            }
        }
    }
    let mut next = best.0.clone();
    ride(base, &mut next);
    let heard = listen(base.stage, &next, together);
    if heard.score > best.1.score - 0.005 && heard.lonely.len() <= best.1.lonely.len() {
        best = (next, heard);
    }

    let mut ideas = ideas(base, &best.0);
    ideas.sort_by(|a, b| b.worth.total_cmp(&a.worth));
    let mut left = 1 + (taste.effects * 7.0).round() as usize;
    let mut busy: Vec<usize> = Vec::new();
    for idea in ideas {
        // More than one thing at a time would only be confusing.
        if left == 0 || busy.contains(&idea.span) {
            continue;
        }
        let mut next = best.0.clone();
        if !make(base, &mut next, idea.act) {
            continue;
        }
        let heard = listen(base.stage, &next, together);
        let is_fine = heard.lonely.len() <= best.1.lonely.len();
        if is_fine && heard.score + idea.worth > best.1.score {
            best = (next, heard);
            busy.push(idea.span);
            left -= 1;
        }
    }
    best
}

/// When a lead is heard, in beats.
fn leads(plan: &Plan) -> Vec<(f64, f64)> {
    let mut leads: Vec<(f64, f64)> = plan
        .lanes
        .iter()
        .filter(|lane| lane.lead && lane.stem == Stem::Voice)
        .flat_map(words)
        .collect();
    leads.sort_by(|a, b| a.0.total_cmp(&b.0));
    leads
}

/// Share of some beats in which somebody sings.
fn sung(leads: &[(f64, f64)], from: f64, to: f64) -> f64 {
    let inside = |word: &(f64, f64)| (word.1.min(to) - word.0.max(from)).max(0.0);
    leads.iter().map(inside).sum::<f64>() / (to - from)
}

/// The instruments come forward while whoever leads takes a breath, and step back again in time.
fn ride(base: &Lanes, plan: &mut Plan) {
    let leads = leads(plan);
    let answers: Vec<(f64, f64)> = plan
        .lanes
        .iter()
        .filter(|lane| lane.guest)
        .flat_map(|lane| {
            lane.clips
                .iter()
                .map(|clip| (clip.at, clip.at + clip.beats))
        })
        .collect();
    for span in &base.spans {
        if !matches!(
            span.kind,
            Kind::Verse | Kind::Chorus | Kind::Duel | Kind::Drop | Kind::Final | Kind::Switch
        ) {
            continue;
        }
        let end = span.to - span.breath;
        let mut edges = vec![span.from];
        for word in leads
            .iter()
            .filter(|word| word.1 > span.from && word.0 < end)
        {
            edges.extend([word.0, word.1]);
        }
        edges.push(end);
        for gap in edges.as_chunks::<2>().0 {
            let (from, to) = (gap[0] + 0.3, gap[1] - 0.3);
            let is_answered = answers.iter().any(|word| word.0 < to && word.1 > from);
            if to - from < 3.0 || is_answered {
                continue;
            }
            // In a long pause the drums make way too, so that it becomes a solo.
            let is_solo = to - from > 14.0 && !span.hits;
            for lane in plan.lanes.iter_mut().filter(|lane| is_music(lane)) {
                let by = match lane.stem {
                    Stem::Rest => 2.0,
                    Stem::Drums if is_solo => -1.5,
                    _ => continue,
                };
                let shape = [(from, 0.0), (from + 1.0, by), (to - 1.0, by), (to, 0.0)];
                bend(&mut lane.gain, &shape);
            }
        }
    }
}

/// Everything that could be done, and how much it would suit the moment.
fn ideas(base: &Lanes, plan: &Plan) -> Vec<Idea> {
    let taste = base.taste;
    let leads = leads(plan);
    let mut ideas = Vec::new();
    let luck = |what: u64, n: usize| 0.02 * share(&[taste.seed, what, n as u64]);
    for (n, span) in base.spans.iter().enumerate() {
        let mut add = |act: Move, worth: f32| {
            ideas.push(Idea {
                act,
                span: n,
                worth,
            });
        };
        let next = base.spans.get(n + 1);
        let hits_next = next.is_some_and(|next| next.hits);
        let is_full = matches!(
            span.kind,
            Kind::Verse | Kind::Chorus | Kind::Duel | Kind::Drop | Kind::Final
        );
        if is_full {
            // Half way through a long section, or right before the next one.
            let long = span.to - span.from;
            let mut places: Vec<f64> = Vec::new();
            if long > 40.0 {
                places.push(span.from + (long / 64.0).ceil() * 32.0);
            }
            let next_has_drums = next.is_some_and(|next| has_drums(next.kind));
            if next_has_drums && long > 24.0 {
                places.push(span.to - span.breath);
            }
            for at in places {
                let sung = sung(&leads, at - 4.0, at) as f32;
                let cell = base
                    .starts
                    .partition_point(|start| *start < at - 0.5)
                    .max(1)
                    - 1;
                let cell = &base.cells[cell.min(base.cells.len() - 1)];
                if sung > 0.6 {
                    // The better known the words are, the better they stand on their own.
                    let hook = cell.slot.voice.map_or(0.0, |voice| {
                        let hook = &base.view(voice).hook;
                        let bar = cell.voice + cell.slot.bars - 1;
                        hook.get(bar).copied().unwrap_or(0.0)
                    });
                    add(Move::Bare(at), 0.015 + 0.03 * hook + luck(101, n));
                } else if sung < 0.15 && base.heard(cell, DRUMS).is_some() {
                    let is_big = if hits_next { 0.02 } else { 0.0 };
                    add(Move::Beat(at), 0.02 + is_big + luck(102, n));
                }
            }
        }
        if let Some(next) = next.filter(|next| !next.hits && span.breath == 0.0) {
            let owner = |cell: usize| base.source(&base.cells[cell], REST).map(|x| x.0);
            let (before, after) = (owner(span.last - 1), owner(next.first));
            let is_place = !matches!(span.kind, Kind::Build | Kind::Intro | Kind::Tease);
            if is_place && next.kind != Kind::Outro && before.is_some() && before != after {
                add(Move::Filter(n), 0.01 + 0.03 * taste.effects + luck(103, n));
            }
        }
        if span.kind == Kind::Build && hits_next && taste.energy > 0.45 {
            add(Move::Gate(n), 0.03 * taste.effects + luck(104, n));
        }
    }
    // The oldest trick there is for a last chorus, if there is time to get used to the first key.
    let last = base.spans.iter().rposition(|span| span.hits);
    let suits = matches!(
        taste.preset,
        Preset::Auto | Preset::Vocal | Preset::Duel | Preset::Party | Preset::Festival
    );
    if let Some(n) = last.filter(|_| suits && taste.chaos > 0.35 && taste.energy > 0.45) {
        let is_late = base.spans[n].from > 0.6 * base.end();
        if is_late && share(&[taste.seed, 105]) < 0.35 + 0.4 * taste.chaos {
            ideas.push(Idea {
                act: Move::Lift(n),
                span: n,
                worth: 0.07,
            });
        }
    }
    ideas
}

/// Does it. False if it is not possible.
fn make(base: &Lanes, plan: &mut Plan, act: Move) -> bool {
    match act {
        Move::Bare(at) => {
            quiet(plan, at, is_music);
            back(base, plan, at);
            true
        }
        Move::Beat(at) => {
            quiet(plan, at, |lane| {
                !lane.guest && matches!(lane.stem, Stem::Bass | Stem::Rest)
            });
            back(base, plan, at);
            true
        }
        Move::Filter(n) => filter(base, plan, base.spans[n].to),
        Move::Gate(n) => gate(plan, base.spans[n].to - base.spans[n].breath),
        Move::Lift(n) => lift(base, plan, base.spans[n].from),
    }
}

/// Silences some lanes for the bar before a beat.
fn quiet(plan: &mut Plan, at: f64, is: impl Fn(&Lane) -> bool) {
    let from = at - 4.0;
    let shape = [
        (from - 0.06, 0.0),
        (from, GONE),
        (at - 0.05, GONE),
        (at, 0.0),
    ];
    for lane in plan.lanes.iter_mut().filter(|lane| is(lane)) {
        bend(&mut lane.gain, &shape);
    }
}

/// Everything comes back with a splash, unless there is one already.
fn back(base: &Lanes, plan: &mut Plan, at: f64) {
    let is_there =
        |effect: &Effect| matches!(effect, Effect::Impact { at: is, .. } if (*is - at).abs() < 2.1);
    if base.taste.effects > 0.3 && !plan.effects.iter().any(is_there) {
        plan.effects.push(Effect::Impact {
            at,
            deep: false,
            level: -8.0 + 3.0 * base.taste.effects,
        });
        plan.effects.sort_by(|a, b| a.at().total_cmp(&b.at()));
    }
}

fn filter(base: &Lanes, plan: &mut Plan, at: f64) -> bool {
    /// Beats in which the old chords sink, and in which the new ones rise.
    const SINK: usize = 8;
    const RISE: usize = 8;
    let mut done = false;
    let chords = |lane: &&mut Lane| is_music(lane) && lane.stem == Stem::Rest;
    for lane in plan.lanes.iter_mut().filter(chords) {
        let leaves = plays(lane, at - SINK as f64, at) && !plays(lane, at, at + 4.0);
        let comes = plays(lane, at, at + RISE as f64) && !plays(lane, at - 4.0, at);
        if leaves {
            let top = value_at(&lane.high_cut, at - SINK as f64);
            let mut path: Vec<(f64, f32)> = (0..=SINK)
                .map(|n| {
                    let t = n as f32 / SINK as f32;
                    (at - (SINK - n) as f64, between(top, 700.0, t))
                })
                .collect();
            path.extend([(at + 2.6, 700.0), (at + 2.7, top)]);
            done |= sweep(&mut lane.high_cut, &path);
        } else if comes {
            let mut path = vec![(at - 2.2, 20.0), (at - 2.1, 420.0)];
            path.extend((0..=RISE).map(|n| {
                let t = n as f32 / RISE as f32;
                (at + n as f64, between(420.0, 20.0, t))
            }));
            done |= sweep(&mut lane.low_cut, &path);
        }
    }
    done && base.taste.effects > 0.1
}

fn gate(plan: &mut Plan, to: f64) -> bool {
    /// Beats that it takes, and those of one chop.
    const LONG: usize = 8;
    const STEP: f64 = 0.5;
    let from = to - LONG as f64;
    let shape: Vec<(f64, f32)> = (0..LONG * 2)
        .flat_map(|n| {
            let at = from + n as f64 * STEP;
            // It bites deeper and deeper.
            let deep = -8.0 - 20.0 * n as f32 / (LONG * 2) as f32;
            [
                (at, 0.0),
                (at + 0.27, 0.0),
                (at + 0.32, deep),
                (at + 0.46, deep),
            ]
        })
        .chain([(to, 0.0)])
        .collect();
    let mut done = false;
    for lane in plan.lanes.iter_mut().filter(|lane| is_music(lane)) {
        // Not if it is chopped already.
        if lane.stem == Stem::Rest && plays(lane, from, to) {
            bend(&mut lane.gain, &shape);
            done = true;
        }
    }
    done
}

/// Tunes everything but the drums up by a semitone from a beat on.
fn lift(base: &Lanes, plan: &mut Plan, at: f64) -> bool {
    const BY: f32 = 1.0;
    let is_high = |song: &usize| {
        let most = if base.stage.sings(*song) { 2.5 } else { 3.5 };
        plan.songs[*song].pitch + BY > most
    };
    if plan.used.iter().any(is_high) {
        return false;
    }
    let mut higher: Vec<Lane> = Vec::new();
    for lane in plan
        .lanes
        .iter_mut()
        .filter(|lane| lane.stem != Stem::Drums)
    {
        let mut cut = at;
        if lane.lead && lane.stem == Stem::Voice {
            // A line that begins a little early already belongs to what follows.
            let last = words(lane).into_iter().rfind(|word| word.0 < at - 2.0);
            let ends = last.map_or(0.0, |word| word.1);
            if ends > at + 0.25 {
                return false;
            }
            cut = ends.max(at - 2.0);
        }
        let (mut low, mut high) = (Vec::new(), Vec::new());
        for clip in &lane.clips {
            let gone = cut - clip.at;
            // What only rings on for a moment stays where it was.
            if gone >= clip.beats - 1.0 {
                low.push(*clip);
            } else if gone <= 0.3 {
                high.push(*clip);
            } else {
                low.push(Clip {
                    beats: gone,
                    fade_out: 0.02,
                    ..*clip
                });
                high.push(Clip {
                    from: clip.from + gone,
                    at: cut,
                    beats: clip.beats - gone,
                    fade_in: 0.02,
                    ..*clip
                });
            }
        }
        if high.is_empty() {
            continue;
        }
        if low.is_empty() {
            lane.tune += BY;
            continue;
        }
        let level = value_at(&lane.gain, cut);
        let mut gain = vec![
            (0.0, OFF),
            (cut - 0.4, OFF),
            (cut - 0.35, level),
            (cut, level),
        ];
        gain.extend(lane.gain.iter().copied().filter(|point| point.0 > cut));
        higher.push(Lane {
            clips: high,
            tune: lane.tune + BY,
            gain,
            ..lane.clone()
        });
        lane.gain.retain(|point| point.0 < cut);
        lane.gain.extend([(cut, level), (cut + 0.1, OFF)]);
        lane.clips = low;
    }
    let done = !higher.is_empty();
    plan.lanes.extend(higher);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_can_be_taken_out_and_what_is_closed_stays_so() {
        let mut curve = vec![(0.0, -3.0), (16.0, -3.0), (16.1, -90.0), (24.0, -90.0)];
        bend(
            &mut curve,
            &[(7.9, 0.0), (8.0, GONE), (11.9, GONE), (12.0, 0.0)],
        );
        assert!(curve.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        let at = |beat: f64| value_at(&curve, beat);
        assert_eq!((at(4.0), at(10.0), at(14.0)), (-3.0, -3.0 + GONE, -3.0));
        assert_eq!(at(20.0), -90.0);
    }

    #[test]
    fn a_filter_comes_back_and_does_not_disturb_another_one() {
        let path = [(4.0, 0.0), (6.0, 800.0), (8.0, 0.0)];
        let mut free = vec![(0.0, 20_000.0)];
        assert!(sweep(&mut free, &path));
        assert_eq!(value_at(&free, 6.0), 800.0);
        assert_eq!(
            (value_at(&free, 3.0), value_at(&free, 9.0)),
            (20_000.0, 20_000.0)
        );
        let mut busy = vec![(0.0, 20_000.0), (5.0, 500.0), (7.0, 20_000.0)];
        assert!(!sweep(&mut busy, &path));
    }
}
