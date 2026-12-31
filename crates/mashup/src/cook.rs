//! What a producer tries once the arrangement stands: a bar in which only the voice is left, a bar
//! of drums before everything comes back, filters where songs change hands, chords that are chopped
//! in a build-up, a voice out of a telephone, a line that comes back an octave lower, a break in
//! another key, a last part that is higher than the rest. What suits a moment depends on what the
//! songs do there. Every idea is made and listened to, and only stays if the whole does not suffer.

use crate::{
    chance::share,
    ear::{listen, Heard},
    lanes::{bend, between, has_drums, sweep, value_at, words, Lanes, OFF},
    plan::{Clip, Curve, Effect, Kind, Lane, Look, Plan, Spot, Stem},
    study::{DRUMS, REST},
    wish::{Preset, Voices},
};

/// Decibels that nothing is heard of any more.
const GONE: f32 = -50.0;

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
    /// A section that is lower than everything around it, as if somebody held the record back.
    Low(usize),
    /// Some lanes sound like something else between two beats.
    Dye(Who, Spot),
    /// The voice of a section has another one below it, an octave lower.
    Deep(usize),
    /// A line is heard once more in the pause after it, so many semitones away.
    Again((f64, f64), f64, f32),
}

/// Whom a look is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    Voice,
    Chords,
    Drums,
    /// The chords and the drums.
    Band,
}

impl Who {
    fn is(self, lane: &Lane) -> bool {
        match self {
            Self::Voice => lane.lead && lane.stem == Stem::Voice,
            Self::Chords => is_music(lane) && lane.stem == Stem::Rest,
            Self::Drums => lane.stem == Stem::Drums,
            Self::Band => is_music(lane) && lane.stem != Stem::Bass,
        }
    }
}

impl Move {
    /// Moves that nobody should hear twice in a row have the same number.
    fn family(&self) -> usize {
        match self {
            Self::Bare(_) => 0,
            Self::Beat(_) => 1,
            Self::Filter(_) => 2,
            Self::Gate(_) => 3,
            Self::Lift(_) => 4,
            Self::Low(_) => 5,
            Self::Deep(_) => 6,
            Self::Again(..) => 7,
            Self::Dye(_, spot) => 8 + spot.look as usize,
        }
    }

    /// Whether it is about the voice, the music or the key. One of each can happen at once.
    fn place(&self) -> usize {
        match self {
            Self::Dye(Who::Voice, _) | Self::Deep(_) | Self::Again(..) => 0,
            Self::Lift(_) | Self::Low(_) => 1,
            _ => 2,
        }
    }
}

struct Idea {
    act: Move,
    span: usize,
    /// How much it is worth if nothing speaks against it.
    worth: f32,
}

pub fn cook(base: &Lanes, plan: Plan) -> (Plan, Heard) {
    let taste = base.taste;
    let together = taste.preset != Preset::Medley;
    // Listened to again, as the score of a draft also tells how well its songs go together.
    let heard = listen(base.stage, &plan, together);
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
    let mut left = 1 + (taste.effects * 11.0).round() as usize;
    let mut busy: Vec<(usize, usize)> = Vec::new();
    let mut done: Vec<usize> = Vec::new();
    while left > 0 && !ideas.is_empty() {
        // What was done already is worth less the second time.
        let worth = |idea: &Idea| {
            let again = done.iter().filter(|x| **x == idea.act.family()).count();
            idea.worth - 0.03 * again as f32
        };
        let next = (0..ideas.len()).max_by(|a, b| worth(&ideas[*a]).total_cmp(&worth(&ideas[*b])));
        let Some(next) = next else { break };
        let idea = ideas.swap_remove(next);
        let again = done.iter().filter(|x| **x == idea.act.family()).count();
        let near = busy.iter().filter(|x| x.0 == idea.span).count();
        // More than two things at a time would only be confusing.
        if again > 1 || near > 1 || busy.contains(&(idea.span, idea.act.place())) {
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
            busy.push((idea.span, idea.act.place()));
            done.push(idea.act.family());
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

/// The longest silence of the lead in some beats.
fn silence(leads: &[(f64, f64)], from: f64, to: f64) -> f64 {
    let mut last = from;
    let mut most = 0.0f64;
    for word in leads.iter().filter(|word| word.1 > from && word.0 < to) {
        most = most.max(word.0 - last);
        last = last.max(word.1);
    }
    most.max(to - last)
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
    let luck = |what: u64, n: usize| 0.035 * share(&[taste.seed, what, n as u64]);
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
                // Between two words there would be nothing at all.
                if sung > 0.6 && silence(&leads, at - 4.0, at) < 0.8 {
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
        looks(base, &leads, n, &mut add);
        if span.kind == Kind::Build && !span.own && hits_next && taste.energy > 0.45 {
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

/// What could be done to the voice and to the sound of a section.
fn looks(base: &Lanes, leads: &[(f64, f64)], n: usize, add: &mut dyn FnMut(Move, f32)) {
    let taste = base.taste;
    let span = &base.spans[n];
    let next = base.spans.get(n + 1);
    let luck = |what: u64| 0.035 * share(&[taste.seed, what, n as u64]);
    let cells = &base.cells[span.first..span.last];
    let mean = |of: &dyn Fn(&crate::arrange::Cell) -> f32| {
        cells.iter().map(of).sum::<f32>() / cells.len() as f32
    };
    let energy = mean(&|cell| base.view(cell.slot.music).energy[cell.music]);
    let busy = mean(&|cell| base.view(cell.slot.music).busy[cell.music]);
    let hook = mean(&|cell| {
        let voice = cell
            .slot
            .voice
            .map(|voice| base.view(voice).hook[cell.voice]);
        voice.unwrap_or(0.0)
    });
    let spot = |from: f64, to: f64, look: Look| Spot { from, to, look };
    let end = span.to - span.breath;
    let words: Vec<(f64, f64)> = leads
        .iter()
        .copied()
        .filter(|word| word.0 > span.from - 1.0 && word.1 < span.to + 1.5)
        .collect();

    // A voice from far away, until the band is there. It changes back between two lines.
    let is_calm = matches!(span.kind, Kind::Verse | Kind::Duel | Kind::Switch);
    if let Some(first) = words.first().filter(|_| is_calm && n > 0) {
        let to = words
            .windows(2)
            .map(|pair| (pair[0].1 + pair[1].0) / 2.0)
            .filter(|to| (3.0..9.5).contains(&(to - span.from)))
            .max_by(|a, b| a.total_cmp(b));
        if let Some(to) = to {
            let worth = 0.015 + 0.03 * (1.0 - energy) + luck(111);
            add(
                Move::Dye(Who::Voice, spot(first.0 - 0.1, to, Look::Phone)),
                worth,
            );
        }
    }
    // The last words of a section fly away if something quieter or something big follows.
    if let Some(word) = words
        .last()
        .filter(|word| word.1 > end - 7.0 && next.is_some())
    {
        let falls = next.is_some_and(|next| next.hits || !has_drums(next.kind));
        if falls {
            let from = word.0.max(word.1 - 5.0) - 0.05;
            let worth = 0.03 + luck(112);
            add(
                Move::Dye(Who::Voice, spot(from, word.1 + 0.2, Look::Hall)),
                worth,
            );
        }
    }
    let is_long = end - span.from > 14.0;
    if let Some(next) = next.filter(|_| is_long && has_drums(span.kind)) {
        // Dense music has something for the jet to fly through.
        let worth = 0.03 * taste.effects + 0.03 * (energy - 0.4) + luck(113);
        let who = if busy > 0.5 { Who::Chords } else { Who::Band };
        add(Move::Dye(who, spot(end - 8.0, end, Look::Jet)), worth);
        if next.hits && taste.chaos > 0.45 {
            let worth = 0.02 * taste.effects + luck(114);
            add(
                Move::Dye(Who::Drums, spot(end - 4.0, end, Look::Crush)),
                worth,
            );
        }
    }
    if matches!(span.kind, Kind::Break | Kind::Verse) && busy < 0.6 {
        let worth = 0.01 + 0.03 * (0.6 - busy) + luck(115);
        add(
            Move::Dye(Who::Chords, spot(span.from, end, Look::Waves)),
            worth,
        );
    }
    // It makes something bigger that was heard without it before, so it is not for the first time.
    let is_later = base.spans[..n].iter().any(|span| span.hits);
    let is_big = is_later && matches!(span.kind, Kind::Drop | Kind::Final);
    if is_big && !words.is_empty() && taste.voices != Some(Voices::Together) {
        add(Move::Deep(n), 0.01 + 0.04 * hook + luck(116));
    }
    let is_inside = n > 0 && next.is_some_and(|next| next.kind != Kind::Outro);
    if span.kind == Kind::Break && is_inside && taste.chaos > 0.3 {
        add(
            Move::Low(n),
            0.02 + 0.04 * taste.chaos * (1.0 - energy) + luck(117),
        );
    }

    // A line that is worth hearing twice, and the time to do it.
    let answers = words.iter().filter_map(|word| {
        let long = word.1 - word.0;
        let next = leads.iter().find(|other| other.0 > word.0 + 0.01);
        let until = next.map_or(span.to, |next| next.0).min(end);
        let by = (long + 0.3).ceil();
        let fits = (1.2..6.5).contains(&long) && word.1 + by + 0.3 < until;
        fits.then_some((*word, by))
    });
    let best = answers.max_by(|a, b| {
        let luck = |x: &((f64, f64), f64)| share(&[taste.seed, 118, (x.0 .0 * 4.0) as u64]);
        luck(a).total_cmp(&luck(b))
    });
    if let Some((word, by)) = best {
        let which = (share(&[taste.seed, 119, n as u64]) * 3.0) as usize;
        let tune = [-12.0, 0.0, 12.0][which.min(2)];
        add(Move::Again(word, by, tune), 0.03 + 0.03 * hook + luck(120));
    }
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
        Move::Low(n) => low(base, plan, &base.spans[n]),
        Move::Dye(who, spot) => {
            let is_new = |lane: &Lane| {
                let near = |old: &&Spot| old.from < spot.to && old.to > spot.from;
                !lane.spots.iter().any(|old| near(&old))
            };
            let is_there = |lane: &&mut Lane| who.is(lane) && is_heard(lane, spot) && is_new(lane);
            let mut done = false;
            for lane in plan.lanes.iter_mut().filter(is_there) {
                lane.spots.push(spot);
                done = true;
            }
            done
        }
        Move::Deep(n) => deep(plan, &base.spans[n]),
        Move::Again(word, by, tune) => again(base, plan, word, by, tune),
    }
}

/// Whether a lane plays while a look is on.
fn is_heard(lane: &Lane, spot: Spot) -> bool {
    let near = |clip: &Clip| clip.at < spot.to && clip.at + clip.beats > spot.from;
    lane.clips.iter().any(near)
}

/// What a gain is between two beats, and nothing outside of them, or the other way round. Both are
/// moments in which nobody sings.
fn mask(gain: &Curve, from: f64, to: f64, inside: bool) -> Curve {
    const EDGE: f64 = 0.01;
    let mut curve: Curve = Vec::new();
    if inside {
        if from > 0.02 {
            curve.extend([(0.0, OFF), (from - EDGE, OFF)]);
        }
        curve.push((from, OFF));
        curve.extend(gain.iter().filter(|x| x.0 > from && x.0 < to));
        curve.push((to, OFF));
    } else {
        curve.extend(gain.iter().filter(|x| x.0 < from - EDGE));
        curve.extend([(from, OFF), (to, OFF)]);
        curve.extend(gain.iter().filter(|x| x.0 > to + EDGE));
    }
    curve
}

/// Takes a stretch out of a lane and gives it a lane of its own. Nothing if there is nothing, and
/// an error if somebody would be cut off.
fn carve(lane: &mut Lane, from: f64, to: f64) -> Result<Option<Lane>, ()> {
    /// Beats that chords come in early or ring on.
    const RINGS: f64 = 2.2;
    let (mut from, mut to) = (from, to);
    let is_sung = lane.stem == Stem::Voice;
    if is_sung {
        let words = words(lane);
        for edge in [&mut from, &mut to] {
            // Also those that begin just there, or they would lose their first sound.
            let over = words
                .iter()
                .find(|word| word.0 < *edge + 0.05 && word.1 > *edge + 0.05);
            if let Some(word) = over {
                *edge = match () {
                    () if word.0 > *edge - 2.5 => word.0 - 0.02,
                    () if word.1 < *edge + 2.5 => word.1 + 0.02,
                    () => return Err(()),
                };
            }
        }
    }
    let rings = if is_sung { 0.0 } else { RINGS };
    let (mut outside, mut inside) = (Vec::new(), Vec::new());
    for clip in &lane.clips {
        let (start, end) = (clip.at, clip.at + clip.beats);
        let first = if start >= from - rings {
            start
        } else {
            from.min(end)
        };
        let last = if end <= to + rings {
            end
        } else {
            to.max(start)
        };
        let add = |list: &mut Vec<Clip>, a: f64, b: f64| {
            if b - a > 0.05 {
                list.push(Clip {
                    from: clip.from + a - start,
                    at: a,
                    beats: b - a,
                    fade_in: if a > start { 0.02 } else { clip.fade_in },
                    fade_out: if b < end { 0.02 } else { clip.fade_out },
                    ..*clip
                });
            }
        };
        if last <= from || first >= to {
            add(&mut outside, start, end);
            continue;
        }
        add(&mut outside, start, first);
        add(&mut inside, first, last);
        add(&mut outside, last, end);
    }
    if inside.is_empty() {
        return Ok(None);
    }
    let gain = lane.gain.clone();
    if is_sung {
        lane.gain = mask(&gain, from, to, false);
    }
    lane.clips = outside;
    Ok(Some(Lane {
        clips: inside,
        gain: if is_sung {
            mask(&gain, from, to, true)
        } else {
            gain
        },
        ..lane.clone()
    }))
}

/// Tunes everything but the drums down for one section.
fn low(base: &Lanes, plan: &mut Plan, span: &crate::lanes::Span) -> bool {
    const BY: f32 = -2.0;
    let is_low = |song: &usize| {
        // Nobody should sound like somebody else.
        let most = if base.stage.sings(*song) { -2.2 } else { -4.2 };
        plan.songs[*song].pitch + BY < most
    };
    if plan.used.iter().any(is_low) {
        return false;
    }
    let mut lower: Vec<Lane> = Vec::new();
    for lane in plan
        .lanes
        .iter_mut()
        .filter(|lane| lane.stem != Stem::Drums)
    {
        match carve(lane, span.from, span.to) {
            Err(()) => return false,
            Ok(None) => {}
            Ok(Some(part)) => lower.push(Lane {
                tune: part.tune + BY,
                ..part
            }),
        }
    }
    let done = !lower.is_empty();
    plan.lanes.extend(lower);
    plan.lanes.retain(|lane| !lane.clips.is_empty());
    done
}

/// Adds the voice of a section once more, an octave lower and behind the first one.
fn deep(plan: &mut Plan, span: &crate::lanes::Span) -> bool {
    let mut added: Vec<Lane> = Vec::new();
    for lane in plan.lanes.iter().filter(|lane| Who::Voice.is(lane)) {
        let mut copy = lane.clone();
        // From the middle on, so that there is still something to come.
        let half = if span.to - span.from > 24.0 { 0.5 } else { 0.0 };
        let from = span.from + half * (span.to - span.from);
        let Ok(Some(mut part)) = carve(&mut copy, from, span.to) else {
            continue;
        };
        for point in part.gain.iter_mut().filter(|point| point.1 > GONE) {
            point.1 -= 12.0;
        }
        added.push(Lane {
            lead: false,
            guest: true,
            tune: part.tune - 12.0,
            wide: vec![(0.0, 0.6)],
            low_cut: vec![(0.0, 80.0)],
            spots: Vec::new(),
            ..part
        });
    }
    let done = !added.is_empty();
    plan.lanes.extend(added);
    done
}

/// Repeats a line some beats later, in another voice.
fn again(base: &Lanes, plan: &mut Plan, word: (f64, f64), by: f64, tune: f32) -> bool {
    let (from, to) = word;
    let guests = plan.lanes.iter().filter(|lane| lane.guest);
    let mut answers = guests.flat_map(|lane| &lane.clips);
    if answers.any(|clip| clip.at < to + by + 0.5 && clip.at + clip.beats > from + by - 0.5) {
        return false;
    }
    let found = plan.lanes.iter().find_map(|lane| {
        let is_in = |clip: &&Clip| clip.at <= from + 0.01 && clip.at + clip.beats >= to - 0.01;
        let clip = lane.clips.iter().find(is_in)?;
        let is_sung = value_at(&lane.gain, (from + to) / 2.0) > GONE;
        (Who::Voice.is(lane) && is_sung).then_some((lane, *clip))
    });
    let Some((lane, clip)) = found else {
        return false;
    };
    let level = value_at(&lane.gain, (from + to) / 2.0) - 4.0;
    let at = from + by;
    let look = if tune == 0.0 { Look::Phone } else { Look::Hall };
    let edge = base.beats(0.03, at);
    let added = Lane {
        lead: false,
        guest: true,
        tune: lane.tune + tune,
        wide: vec![(0.0, 1.0)],
        clips: vec![Clip {
            from: clip.from + from - clip.at,
            at,
            beats: to - from,
            fade_in: edge,
            fade_out: edge,
            ..clip
        }],
        gain: vec![
            (0.0, OFF),
            (at - 0.02, OFF),
            (at, level),
            (at + to - from, level),
            (at + to - from + 0.1, OFF),
        ],
        low_cut: vec![(0.0, 160.0)],
        spots: vec![Spot {
            from: at,
            to: at + to - from,
            look,
        }],
        ..lane.clone()
    };
    plan.lanes.push(added);
    true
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
