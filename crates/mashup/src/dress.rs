//! Everything that happens between the sections: how a drop is announced and lands, fills, words
//! that are chopped or echo away, and singers who answer.

use crate::{
    arrange::Cell,
    chance::share,
    lanes::{
        bend, between, has_drums, sweep, value_at, words, Ending, Lanes, Span, BRAKE, CLOSED, OFF,
    },
    plan::{Clip, Effect, Kind, Lane, Look, Spot, Stem, Way},
    study::{lufs, Line, BASS, REST},
    wish::{DropKind, Preset, Voices},
};

/// A piece of a clip: how many beats after the place it starts, when it plays, and for how long.
type Slice = (f64, f64, f64);

/// Replaces what a lane plays for a few beats by slices of the same music.
fn splice(lane: &mut Lane, at: f64, beats: f64, slices: &[Slice], way: Way) {
    let is_there = |clip: &Clip| clip.at <= at + 0.01 && clip.at + clip.beats >= at + beats - 0.01;
    let Some(place) = lane.clips.iter().position(is_there) else {
        return;
    };
    let whole = lane.clips[place];
    let source = |beat: f64| whole.from + beat - whole.at;
    const EDGE: f64 = 0.02;
    let mut pieces = vec![Clip {
        beats: at - whole.at,
        fade_out: EDGE,
        ..whole
    }];
    pieces.extend(slices.iter().map(|(from, to, long)| Clip {
        from: source(at) + from,
        at: at + to,
        beats: *long,
        fade_in: 0.01,
        fade_out: EDGE.min(long / 4.0),
        way,
    }));
    pieces.push(Clip {
        from: source(at + beats),
        at: at + beats,
        beats: whole.at + whole.beats - at - beats,
        fade_in: 0.01,
        ..whole
    });
    pieces.retain(|clip| clip.beats > 0.05);
    lane.clips.splice(place..=place, pieces);
}

/// Steps that fill some beats and push towards the end, long enough for a whole word: three, three
/// and two eighths. Anything quicker is a machine gun, and no word survives it.
fn quicker(beats: f64) -> Vec<(f64, f64)> {
    let mut steps = Vec::new();
    let mut at = 0.0;
    while at < beats - 0.01 {
        let left = beats - at;
        let step: f64 = match left {
            left if left > 5.01 => 2.0,
            left if left > 2.01 => 1.5,
            left if left > 1.51 => 1.0,
            left => left,
        };
        steps.push((at, step.min(left)));
        at += step;
    }
    steps
}

/// Lets the music play its last beats before `end` in another way, such as slower until it stands
/// still, and returns the lanes that do.
fn stop(lanes: &mut [Lane], end: f64, long: f64, way: Way) -> Vec<&mut Lane> {
    lanes
        .iter_mut()
        .filter(|lane| !lane.lead && lane.stem != Stem::Bass)
        .filter(move |lane| {
            let is_there =
                |clip: &Clip| clip.at <= end - long && clip.at + clip.beats >= end - 0.02;
            lane.clips.iter().any(is_there)
        })
        .map(move |lane| {
            splice(lane, end - long, long, &[(0.0, 0.0, long - 0.05)], way);
            lane
        })
        .collect()
}

/// The level of something that a fast rhythm is cut into, between two beats.
fn gate(from: f64, to: f64) -> Vec<(f64, f32)> {
    // Sixteenths of a bar. Off the beat, so that it drives.
    const OPEN: [u8; 16] = [1, 0, 1, 1, 0, 1, 1, 0, 1, 0, 1, 1, 0, 1, 1, 1];
    const EDGE: f64 = 0.015;
    let mut shape = vec![(from, 0.0)];
    for step in 0..((to - from) * 4.0).round() as usize {
        let at = from + step as f64 / 4.0;
        if OPEN[step % 16] == 1 {
            if step > 0 {
                shape.extend([(at, OFF), (at + EDGE, 0.0)]);
            }
            shape.extend([(at + 0.15, 0.0), (at + 0.15 + EDGE, OFF)]);
        }
    }
    shape.push((to, 0.0));
    shape
}

/// Whether a lane belongs to the music, and not to somebody who sings.
fn is_music(lane: &Lane) -> bool {
    !lane.lead && !lane.guest
}

/// Lanes and sounds that are added to those of [`Lanes`].
pub struct Dressed {
    pub lanes: Vec<Lane>,
    pub effects: Vec<Effect>,
    /// Songs that were heard answering or chopped.
    pub heard: Vec<usize>,
}

pub fn dress(base: &Lanes, mut lanes: Vec<Lane>) -> Dressed {
    let leads: Vec<(f64, f64)> = {
        let mut leads: Vec<_> = lanes
            .iter()
            .filter(|lane| lane.lead && lane.stem == Stem::Voice)
            .flat_map(words)
            .collect();
        leads.sort_by(|a, b| a.0.total_cmp(&b.0));
        leads
    };
    let mut dresser = Dresser {
        base,
        leads,
        effects: Vec::new(),
        heard: Vec::new(),
        drops: Vec::new(),
        fills: Vec::new(),
        chopped: false,
    };
    for n in 0..base.spans.len() {
        let span = base.spans[n];
        let next = base.spans.get(n + 1).copied();
        if let Some(next) = next.filter(|next| next.hits) {
            let kind = dresser.kind(n);
            dresser.drops.push(kind);
            dresser.announce(n, &next, kind, &mut lanes);
        } else if let Some(next) = next {
            let act = |cell: usize| base.cells[cell].slot.act;
            if act(span.last - 1) == act(next.first) {
                dresser.fill(n, &mut lanes);
            } else {
                // Nobody can dance through a change of tempo, so the old one comes to an end.
                stop(&mut lanes, span.to, 2.0, Way::Stops);
            }
        }
        dresser.land(n);
        let first = if base.taste.is_woven() {
            span.first
        } else {
            span.last - 1
        };
        for cell in first..span.last {
            dresser.throw(cell, &mut lanes);
        }
        for cell in span.first + 1..span.last {
            dresser.hand_over(n, cell, &mut lanes);
        }
    }
    dresser.end(&mut lanes);
    dresser.answers(&mut lanes);
    if base.taste.voices == Some(Voices::Together) {
        dresser.harmonies(&mut lanes);
    }
    let Dresser {
        mut effects, heard, ..
    } = dresser;
    effects.sort_by(|a, b| a.at().total_cmp(&b.at()));
    Dressed {
        lanes,
        effects,
        heard,
    }
}

struct Dresser<'a> {
    base: &'a Lanes<'a>,
    /// When a lead voice sings, in beats.
    leads: Vec<(f64, f64)>,
    effects: Vec<Effect>,
    heard: Vec<usize>,
    /// How the drops were announced so far, and which fills there were.
    drops: Vec<DropKind>,
    fills: Vec<usize>,
    /// Whether a word was chopped already. The second time is one too many.
    chopped: bool,
}

impl Dresser<'_> {
    fn chance(&self, what: u64, n: usize) -> f32 {
        share(&[self.base.taste.seed, what, n as u64])
    }

    /// How the drop after a section is announced.
    fn kind(&self, n: usize) -> DropKind {
        let taste = self.base.taste;
        let is_build = self.base.spans[n].kind == Kind::Build;
        let wanted = match taste.drop_kind {
            // The second one comes too soon for anything longer.
            Some(DropKind::Double) => {
                let again = n > 0 && self.base.spans[n - 1].hits;
                return if again {
                    DropKind::Stutter
                } else {
                    DropKind::Snare
                };
            }
            wanted => wanted,
        };
        if let Some(kind) = wanted {
            return kind;
        }
        if self.base.spans[n].own {
            return DropKind::Own;
        }
        use DropKind::*;
        // The first ones are what such a mashup is known for.
        let mut kinds: Vec<DropKind> = match taste.preset {
            Preset::Festival => vec![
                Snare, Riser, Vocal, Filter, Hold, Stutter, Echo, Gate, Siren,
            ],
            Preset::Party => vec![Vocal, Stutter, Spin, Snare, Hold, Tape, Echo, Filter, Gate],
            Preset::Vocal => vec![Hold, Filter, Riser, Echo, Snare],
            Preset::Medley => vec![Filter, Echo, Riser, Hold, Stutter, Snare, Tape, Spin, Heart],
            _ => vec![
                Snare, Vocal, Hold, Riser, Filter, Stutter, Echo, Tape, Spin, Gate, Heart,
            ],
        };
        if taste.chaos < 0.4 {
            kinds.retain(|kind| !matches!(kind, Tape | Spin | Siren));
        }
        if !is_build {
            kinds.retain(|kind| !matches!(kind, Vocal | Snare | Filter | Heart | Siren));
        }
        // What suits the moment, with a little chance between those that are equally good.
        let base = self.base;
        let span = &base.spans[n];
        let cell = &base.cells[span.last - 1];
        let next = base.cells.get(span.last).unwrap_or(cell);
        let music = base.view(cell.slot.music);
        let dense = music.energy.get(cell.music + cell.slot.bars - 1);
        let dense = dense.copied().unwrap_or(0.5);
        let is_sung = !self.is_free(span.to - 4.0, span.to - span.breath);
        let sung = if is_sung { 1.0 } else { 0.0 };
        let hook = next.slot.voice.map_or(0.0, |voice| {
            let hook = base.view(voice).hook.get(next.voice);
            hook.copied().unwrap_or(0.0)
        });
        let is_new = next.slot.music != cell.slot.music;
        // Words right before the hit, which can stand there alone.
        let last_words = !self.is_free(span.to - 3.5, span.to - 0.5);
        let suits = |place: usize, kind: DropKind| {
            let usual = match place {
                0 => 0.15,
                1 => 0.08,
                _ => 0.0,
            };
            // Always the same would soon be boring.
            let again = self.drops.iter().filter(|x| **x == kind).count() as f32;
            let suits = match kind {
                // There has to be a word that is worth it, and room for it.
                Vocal if self.chopped => -1.0,
                Vocal => 0.6 * hook - 0.8 * sung,
                // The more there is to chop, the better.
                Stutter => 0.6 * dense - 0.3 * sung,
                Snare => 0.45 - 0.2 * dense,
                Tape => 0.1 + if is_new { 0.3 } else { 0.0 } - 0.3 * sung,
                Hold if last_words => 0.5,
                Hold => -1.0,
                Filter => 0.15 + 0.3 * dense,
                Echo => 0.2 + 0.2 * (1.0 - dense) - 0.1 * sung,
                Spin => 0.05 + if is_new { 0.25 } else { 0.0 } + 0.15 * dense - 0.3 * sung,
                // There has to be something to cut, and nobody whose words it would break.
                Gate => 0.45 * dense - 0.3 * sung,
                Heart => 0.1 + 0.3 * (1.0 - dense) - 0.2 * sung,
                Siren => 0.3 * dense - 0.2 * sung,
                Riser | Double | Own => 0.1 + 0.3 * sung,
            };
            let chance = share(&[taste.seed, 41, n as u64, kind as u64]);
            usual + suits + 0.5 * chance - 0.5 * again
        };
        let kinds = kinds.into_iter().enumerate();
        kinds
            .map(|(place, kind)| (suits(place, kind), kind))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(Riser, |x| x.1)
    }

    /// Whether nobody sings the lead between two beats.
    fn is_free(&self, from: f64, to: f64) -> bool {
        self.leads.iter().all(|word| word.1 <= from || word.0 >= to)
    }

    /// What leads into a section that lands.
    fn announce(&mut self, n: usize, next: &Span, kind: DropKind, lanes: &mut Vec<Lane>) {
        let base = self.base;
        let span = &base.spans[n];
        let (end, breath) = (span.to, span.breath);
        let is_build = span.kind == Kind::Build;
        let long = if is_build {
            (span.to - span.from).min(32.0)
        } else {
            8.0
        };
        let effects = base.taste.effects;
        // What the song or the music does by itself is not covered with noise.
        let rises = match kind {
            DropKind::Own | DropKind::Echo | DropKind::Spin => 0.0,
            DropKind::Hold | DropKind::Heart => 4.0,
            DropKind::Vocal | DropKind::Tape => long / 2.0,
            _ => long,
        };
        if rises > 0.0 {
            self.effects.push(Effect::Riser {
                at: end - breath,
                beats: rises - breath,
                level: -11.0 + 6.0 * effects,
            });
        }
        // The snare comes from whoever plays next, or from any other song.
        let players = [next.first, span.first]
            .into_iter()
            .map(|cell| base.cells[cell].slot.drums)
            .chain(0..base.stage.players.len());
        let snare = players
            .map(|player| &base.stage.players[player])
            .find_map(|player| Some((player.song, player.view.details.snare?)));
        // In the breath before the hit, the floor falls away.
        let falls = matches!(
            kind,
            DropKind::Snare
                | DropKind::Riser
                | DropKind::Stutter
                | DropKind::Filter
                | DropKind::Gate
                | DropKind::Siren
        );
        if effects > 0.55 && is_build && falls && breath > 0.0 {
            self.effects.push(Effect::Sub {
                at: end - breath,
                beats: breath,
                level: -4.0 + 3.0 * (effects - 0.5),
            });
        }
        let mut roll = |beats: f64, level: f32| {
            if let Some((song, from)) = snare {
                self.effects.push(Effect::Roll {
                    song,
                    from,
                    at: end - breath,
                    beats,
                    level,
                });
            }
        };
        match kind {
            DropKind::Snare => {
                let beats = if long > 17.0 { 16.0 } else { long };
                roll(beats - breath, -5.0);
            }
            DropKind::Riser if is_build && effects > 0.5 => roll((long / 2.0) - breath, -8.0),
            DropKind::Stutter => {
                let mut at = 0.0;
                let slices: Vec<Slice> = [&[0.5; 3][..], &[0.25; 4], &[0.125; 4]]
                    .concat()
                    .into_iter()
                    .map(|long| {
                        at += long;
                        (0.0, at - long, long * 0.92)
                    })
                    .collect();
                let from = end - breath - 3.0;
                for lane in lanes.iter_mut().filter(|lane| !lane.lead) {
                    splice(lane, from, 3.0, &slices, Way::Tied);
                }
                if effects > 0.7 {
                    roll(long / 2.0 - breath, -9.0);
                }
            }
            DropKind::Hold => {
                let from = end - 4.0;
                let shape = [
                    (from - 0.06, 0.0),
                    (from, OFF),
                    (end - 0.05, OFF),
                    (end, 0.0),
                ];
                for lane in lanes.iter_mut().filter(|lane| is_music(lane)) {
                    bend(&mut lane.gain, &shape);
                }
            }
            DropKind::Filter => {
                let beats = long.min(16.0) as usize;
                for lane in lanes.iter_mut().filter(|lane| is_music(lane)) {
                    let begins = end - beats as f64;
                    let top = value_at(&lane.high_cut, begins);
                    let mut path: Vec<(f64, f32)> = (0..beats)
                        .map(|n| {
                            let t = n as f32 / (beats - 1) as f32;
                            (begins + n as f64, between(top, 850.0, t))
                        })
                        .collect();
                    path.extend([(end - 0.05, 850.0), (end, top)]);
                    sweep(&mut lane.high_cut, &path);
                }
            }
            DropKind::Gate => {
                let beats = long.min(8.0);
                for lane in lanes.iter_mut().filter(|lane| is_music(lane)) {
                    // The drums hold it together until the last bar.
                    let beats = if lane.stem == Stem::Drums { 4.0 } else { beats };
                    bend(&mut lane.gain, &gate(end - beats, end));
                }
            }
            DropKind::Heart => {
                let beats = long.min(8.0);
                let from = end - beats;
                let shape = [
                    (from, 0.0),
                    (from + 2.0, -5.0),
                    (end - 0.05, -10.0),
                    (end, 0.0),
                ];
                for lane in lanes.iter_mut().filter(|lane| is_music(lane)) {
                    bend(&mut lane.gain, &shape);
                    let top = value_at(&lane.high_cut, from);
                    let path = [
                        (from, top),
                        (from + 2.0, 1100.0),
                        (end - 0.05, 420.0),
                        (end, top),
                    ];
                    sweep(&mut lane.high_cut, &path);
                }
                self.effects.push(Effect::Heart {
                    at: end - breath,
                    beats: beats - breath,
                    level: -3.0 + 3.0 * effects,
                });
            }
            DropKind::Siren => {
                let beats = long.min(16.0);
                roll(beats / 2.0 - breath, -8.0);
                self.effects.push(Effect::Siren {
                    at: end - breath,
                    beats: beats - breath,
                    level: -5.0 + 4.0 * effects,
                });
            }
            DropKind::Echo => {
                let from = end - breath - 3.0;
                self.lose(lanes, from, 3.0);
            }
            DropKind::Tape | DropKind::Spin => {
                let (beats, way) = if kind == DropKind::Tape {
                    (2.0, Way::Stops)
                } else {
                    (1.5, Way::Spin)
                };
                for lane in stop(lanes, end, beats, way) {
                    // What stops has to be heard, instead of a breath.
                    lane.gain.retain(|point| {
                        point.1 > OFF || point.0 < end - breath - 0.2 || point.0 >= end
                    });
                }
            }
            DropKind::Vocal => {
                let chopped = self.chop(next, end - breath, 4.0 - breath, lanes);
                if !chopped || effects > 0.7 {
                    let level = if chopped { -10.0 } else { -6.0 };
                    if let Some((song, from)) = snare {
                        self.effects.push(Effect::Roll {
                            song,
                            from,
                            at: end - breath,
                            beats: long.min(16.0) - breath,
                            level,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    /// What the music plays at a beat comes back quieter and quieter, instead of going on.
    fn lose(&self, lanes: &mut [Lane], from: f64, beats: f64) {
        const STEP: f64 = 0.75;
        let count = (beats / STEP).ceil() as usize;
        let slices: Vec<Slice> = (0..count)
            .map(|n| (0.0, n as f64 * STEP, 0.5f64.min(beats - n as f64 * STEP)))
            .collect();
        let mut shape = vec![(from - 0.02, 0.0)];
        for n in 0..count {
            let (at, by) = (from + n as f64 * STEP, -6.0 * n as f32);
            shape.extend([(at, by), (at + STEP - 0.03, by)]);
        }
        shape.extend([
            (from + beats - 0.02, -6.0 * count as f32),
            (from + beats, 0.0),
        ]);
        shape.dedup_by(|a, b| a.0 <= b.0);
        for lane in lanes.iter_mut().filter(|lane| is_music(lane)) {
            splice(lane, from, beats, &slices, Way::Tied);
            bend(&mut lane.gain, &shape);
        }
    }

    /// Repeats the first word of what is sung next, faster and faster. False if there is no room.
    fn chop(&mut self, next: &Span, to: f64, beats: f64, lanes: &mut Vec<Lane>) -> bool {
        let base = self.base;
        if base.taste.voices == Some(Voices::None) || self.chopped {
            return false;
        }
        // The last line has to be over before.
        let busy = self
            .leads
            .iter()
            .filter(|word| word.0 < to && word.1 > to - beats)
            .map(|word| word.1)
            .fold(to - beats, f64::max);
        let beats = (to - busy).floor();
        if beats < 2.0 {
            return false;
        }
        let act = base.cells[next.first].slot.act;
        // Songs that cannot keep up have no other part, so they come first.
        let piece = base.cast.pieces.first().copied();
        let word = piece
            .and_then(|song| {
                let player = base.cast.player(act, song);
                let view = base.view(player);
                let bar = (0..view.len())
                    .filter(|bar| view.entries[*bar].is_some_and(|edge| edge.over > -2.0))
                    .max_by(|a, b| view.hook[*a].total_cmp(&view.hook[*b]))?;
                Some((player, view.entries[bar]?.line))
            })
            .or_else(|| {
                let cells = base.cells[next.first..].iter();
                cells.take(4).find_map(|cell| {
                    let player = cell.slot.voice?;
                    let view = base.view(player);
                    let edge = view.entries[cell.voice].filter(|_| view.sings)?;
                    Some((player, edge.line))
                })
            });
        let Some((player, line)) = word else {
            return false;
        };
        let view = base.view(player);
        let Some(line) = view.lines.get(line) else {
            return false;
        };
        let song = base.stage.players[player].song;
        let mut lane = Lane {
            guest: true,
            ..base.lane(player)
        };
        let from = view.beat_at(line.from + 0.01);
        let is_loose = !base.cast.acts[act].seats[song].can_sing();
        let start = to - beats;
        for (at, long) in quicker(beats) {
            lane.clips.push(Clip {
                from,
                at: start + at,
                beats: long * 0.94,
                fade_in: 0.012,
                fade_out: (long * 0.2).min(0.08),
                way: if is_loose { Way::Loose } else { Way::Tied },
            });
        }
        let wanted = base.stand(base.span_at(next.from + 0.5));
        let level = (wanted - line.loud).clamp(-20.0, 20.0);
        lane.gain = vec![(start - 0.1, level - 8.0), (to, level - 1.0)];
        lane.low_cut = vec![(start, 130.0), (to, 650.0)];
        lanes.push(lane);
        self.chopped = true;
        self.leads.push((start, to));
        self.leads.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.heard.push(song);
        true
    }

    /// Singers or bands who change places in the middle of a section are announced as well: noise
    /// that rises for a bar, a few hits, and a splash where the others come in.
    fn hand_over(&mut self, span: usize, cell: usize, lanes: &mut [Lane]) {
        let base = self.base;
        let (last, next) = (&base.cells[cell - 1], &base.cells[cell]);
        let effects = base.taste.effects;
        let sings = |cell: &Cell| cell.slot.voice.filter(|voice| base.view(*voice).sings);
        let singer = next.slot.voice.is_some() && sings(last) != sings(next);
        let chords = |cell: &Cell| base.source(cell, REST).map(|source| source.0);
        let band = chords(next).is_some() && chords(last) != chords(next);
        if effects < 0.15 || !(singer || band) || base.spans[span].kind == Kind::Outro {
            return;
        }
        let at = base.starts[cell];
        if singer {
            self.effects.push(Effect::Riser {
                at,
                beats: 4.0,
                level: -17.0 + 5.0 * effects,
            });
        }
        if !has_drums(next.slot.kind) {
            return;
        }
        self.effects.push(Effect::Impact {
            at,
            deep: false,
            level: -10.0 + 3.0 * effects,
        });
        if self.chance(53, cell) < 0.3 + 0.5 * effects {
            let mut drums = lanes.iter_mut().filter(|lane| lane.stem == Stem::Drums);
            let ways: [&[Slice]; 3] = [
                &[(0.0, 0.0, 0.48), (0.0, 0.5, 0.23), (0.0, 0.75, 0.23)],
                &[(0.0, 0.0, 0.73), (0.0, 0.75, 0.23)],
                &[(0.0, 0.0, 0.3)],
            ];
            let which = (self.chance(54, cell) * 3.0) as usize;
            drums.by_ref().for_each(|lane| {
                splice(lane, at - 1.0, 1.0, ways[which.min(2)], Way::Tied);
            });
        }
    }

    /// The last beats before a section that begins without a build-up.
    fn fill(&mut self, n: usize, lanes: &mut [Lane]) {
        let base = self.base;
        let (span, next) = (&base.spans[n], &base.spans[n + 1]);
        let cell = &base.cells[span.last - 1];
        if !has_drums(span.kind) || span.kind == Kind::Build {
            return;
        }
        let effects = base.taste.effects;
        // An end does not need to be announced.
        if self.chance(51, n) > 0.35 + effects || next.kind == Kind::Outro {
            return;
        }
        let end = span.to;
        let mut drums: Vec<&mut Lane> = lanes
            .iter_mut()
            .filter(|lane| lane.stem == Stem::Drums)
            .collect();
        let snare = base.view(cell.slot.drums).details.snare;
        // Every one gets its turn before one comes back.
        let count = if effects > 0.4 { 8 } else { 5 };
        let which = (0..count)
            .min_by_key(|which| {
                let again = self.fills.iter().filter(|x| *x == which).count();
                let chance = share(&[base.taste.seed, 52, n as u64, *which as u64]);
                (again, (chance * 1000.0) as usize)
            })
            .unwrap_or(0);
        self.fills.push(which);
        let is_quiet = self.is_free(end - 2.0, end);
        match (which, snare) {
            (0, _) => {
                let slices = [(0.0, 0.0, 0.48), (0.0, 0.5, 0.23), (0.0, 0.75, 0.23)];
                for lane in &mut drums {
                    splice(lane, end - 1.0, 1.0, &slices, Way::Tied);
                }
            }
            (1, _) => {
                let slices = [
                    (0.0, 0.0, 0.73),
                    (0.0, 0.75, 0.73),
                    (0.0, 1.5, 0.23),
                    (0.0, 1.75, 0.23),
                ];
                for lane in &mut drums {
                    splice(lane, end - 2.0, 2.0, &slices, Way::Tied);
                }
            }
            // Nothing at all for a moment is a fill too.
            (2, _) if has_drums(next.kind) => {
                for lane in &mut drums {
                    splice(lane, end - 1.0, 1.0, &[(0.0, 0.0, 0.3)], Way::Tied);
                }
            }
            // A bar that runs into the next one backwards.
            (3, _) => {
                for lane in &mut drums {
                    splice(lane, end - 1.0, 1.0, &[(0.0, 0.0, 0.98)], Way::Back);
                }
            }
            // The whole music is caught in a loop that gets shorter.
            (5, _) if is_quiet => {
                let slices = [
                    (0.0, 0.0, 0.48),
                    (0.0, 0.5, 0.48),
                    (0.0, 1.0, 0.23),
                    (0.0, 1.25, 0.23),
                    (0.0, 1.5, 0.23),
                    (0.0, 1.75, 0.23),
                ];
                for lane in lanes.iter_mut().filter(|lane| is_music(lane)) {
                    splice(lane, end - 2.0, 2.0, &slices, Way::Tied);
                }
            }
            (6, _) if is_quiet => self.lose(lanes, end - 2.25, 2.25),
            (7, _) if is_quiet && has_drums(next.kind) => {
                stop(lanes, end, 1.0, Way::Spin);
            }
            (_, Some(from)) => self.effects.push(Effect::Roll {
                song: base.stage.players[cell.slot.drums].song,
                from,
                at: end,
                beats: 2.0,
                level: -5.0,
            }),
            _ => {}
        }
    }

    /// What marks the beginning of a section.
    fn land(&mut self, n: usize) {
        let base = self.base;
        let span = &base.spans[n];
        let last = n.checked_sub(1).map(|n| base.spans[n]);
        let effects = base.taste.effects;
        if span.hits {
            let cell = &base.cells[span.first];
            let has_bass = base
                .source(cell, BASS)
                .is_some_and(|(player, bar)| base.view(player).has_bass.get(bar) == Some(&true));
            // Two deep notes at once would only be mud.
            let room = if has_bass { -7.0 } else { 0.0 };
            self.effects.push(Effect::Impact {
                at: span.from,
                deep: true,
                level: room + 4.0 * (effects - 0.5),
            });
        } else if last.is_some() && has_drums(span.kind) && effects > 0.3 {
            self.effects.push(Effect::Impact {
                at: span.from,
                deep: false,
                level: -7.0 + 3.0 * effects,
            });
            if span.kind != Kind::Outro {
                self.effects.push(Effect::Riser {
                    at: span.from,
                    beats: 8.0,
                    level: -16.0 + 6.0 * effects,
                });
            }
        }
        let chords = base.source(&base.cells[span.first], REST);
        let is_soft = !span.hits && has_drums(span.kind) && last.is_some();
        if let Some((player, bar)) = chords.filter(|_| is_soft) {
            // The new chords are drawn in before they begin.
            if self.chance(45, n) < 0.8 * effects {
                let player = &base.stage.players[player];
                self.effects.push(Effect::Swell {
                    song: player.song,
                    from: player.view.time(player.view.bar_beat(bar)),
                    at: span.from,
                    beats: 4.0,
                    level: -9.0 + 3.0 * effects,
                });
            }
        }
        // After a drop the air goes out of it, so that everybody hears that something else begins.
        let was_loud = last.is_some_and(|last| last.hits && !span.hits);
        let is_calm = matches!(span.kind, Kind::Break | Kind::Tease);
        if (was_loud || is_calm && n > 0) && span.kind != Kind::Outro && effects > 0.15 {
            self.effects.push(Effect::Fall {
                at: span.from,
                beats: 8.0,
            });
        }
    }

    /// The last word of a cell rings on before a change of singer or before silence.
    fn throw(&mut self, cell: usize, lanes: &mut [Lane]) {
        let base = self.base;
        let last = &base.cells[cell];
        let next = base.cells.get(cell + 1);
        let changes = next.is_none_or(|next| next.slot.voice != last.slot.voice);
        let Some(player) = last.slot.voice else {
            return;
        };
        let view = base.view(player);
        let bar = last.voice + last.slot.bars;
        let wants = self.chance(61, cell) < base.taste.effects;
        let said = base.last_words(player, cell + 1, bar);
        if let (true, Some((_, at))) = (view.sings, said) {
            // Another singer who comes in right away should not have to fight it.
            let follows = !self.is_free(at + 0.25, at + 5.0);
            if !changes && (follows || !wants) {
                return;
            }
            let song = base.stage.players[player].song;
            if follows {
                // The room keeps the sound of it, but no word that somebody could hear twice.
                let spot = Spot {
                    from: at - 2.0,
                    to: at + 0.2,
                    look: Look::Hall,
                };
                let is_it =
                    |lane: &&mut Lane| lane.lead && lane.stem == Stem::Voice && lane.song == song;
                for lane in lanes.iter_mut().filter(is_it) {
                    lane.spots.push(spot);
                }
                return;
            }
            self.effects.push(Effect::Echo {
                song,
                at: at - 1.0,
                beats: 1.1,
                level: -7.0,
            });
        }
    }

    fn end(&mut self, lanes: &mut [Lane]) {
        let at = self.base.end();
        match self.base.ending {
            Ending::Hit => self.effects.push(Effect::Impact {
                at,
                deep: true,
                level: 0.0,
            }),
            Ending::Tape => {
                stop(lanes, at, BRAKE, Way::Stops);
                let sinks = [(at - BRAKE, 0.0), (at - 0.5, OFF), (at + 1.0, OFF)];
                for lane in lanes.iter_mut().filter(|lane| lane.stem == Stem::Bass) {
                    bend(&mut lane.gain, &sinks);
                }
            }
            Ending::Own | Ending::Alone | Ending::Fade => {}
        }
    }

    /// Others answer in the pauses of whoever leads.
    fn answers(&mut self, lanes: &mut Vec<Lane>) {
        let base = self.base;
        let often = match base.taste.voices {
            Some(Voices::Together) => 1.0,
            None if base.taste.is_woven() => 0.65,
            None if matches!(base.taste.preset, Preset::Auto | Preset::Party) => 0.45,
            // Neighbours call into each other's songs.
            _ if base.taste.preset == Preset::Medley => 0.7,
            _ => 0.0,
        };
        let mut added: Vec<(usize, Lane)> = Vec::new();
        let mut used: Vec<(usize, usize)> = Vec::new();
        let mut last_end = 0.0;
        for (n, cell) in base.cells.iter().enumerate() {
            let is_place = matches!(
                cell.slot.kind,
                Kind::Verse | Kind::Chorus | Kind::Drop | Kind::Duel | Kind::Final
            ) || base.taste.is_woven()
                && (cell.slot.kind == Kind::Intro && cell.slot.done >= 4
                    || cell.slot.kind == Kind::Break)
                || cell.slot.kind == Kind::Switch;
            let (from, to) = (base.starts[n], base.starts[n + 1]);
            // Before anybody sings, a line from far away tells what is coming. At the end, one more
            // time, what everybody will remember.
            let is_edge = cell.slot.voice.is_none()
                && (cell.slot.kind == Kind::Intro && cell.slot.left == cell.slot.bars
                    || cell.slot.kind == Kind::Outro && cell.slot.done == 0 && often > 0.0);
            if !is_place && !is_edge {
                continue;
            }
            let mut edges = vec![from];
            for word in self
                .leads
                .iter()
                .filter(|word| word.1 > from && word.0 < to)
            {
                edges.extend([word.0 - 0.5, word.1 + 0.5]);
            }
            edges.push(to - 0.25);
            let gaps = edges.as_chunks::<2>().0.to_vec();
            for [from, to] in gaps {
                // Who answers all the time is only somebody who interrupts.
                let songs = 0..base.stage.sources.len();
                let is_needed = songs.clone().any(|song| self.only_answers(song, cell));
                let from = from.max(last_end + if is_needed { 3.0 } else { 7.0 });
                if to - from < 1.2 {
                    continue;
                }
                let place = (from * 4.0) as usize;
                // Whoever has just stopped singing does not come back as somebody who answers.
                let before = |song: &usize| {
                    let near = n.saturating_sub(2)..n;
                    base.cells[near].iter().any(|cell| {
                        let voice = cell.slot.voice;
                        voice.is_some_and(|voice| base.stage.players[voice].song == *song)
                    })
                };
                let best = songs
                    .filter(|song| base.stage.sings(*song))
                    .filter(|song| {
                        let leads = cell.slot.voice.map(|lead| base.stage.players[lead].song);
                        let often = if is_edge || self.only_answers(*song, cell) {
                            1.0
                        } else {
                            often
                        };
                        Some(*song) != leads
                            && self.chance(71, place) < often
                            && (is_edge || is_needed || !before(song))
                    })
                    .filter_map(|song| self.answer(song, n, (from, to), &used, is_edge))
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                let Some((_, player, line, clip, level)) = best else {
                    continue;
                };
                used.push((player, line));
                last_end = clip.at + clip.beats;
                let at = match added.iter().position(|(of, _)| *of == player) {
                    Some(at) => at,
                    None => {
                        let lane = Lane {
                            guest: true,
                            gain: vec![(0.0, CLOSED)],
                            low_cut: vec![(0.0, 160.0)],
                            ..base.lane(player)
                        };
                        added.push((player, lane));
                        added.len() - 1
                    }
                };
                let lane = &mut added[at].1;
                if is_edge {
                    lane.spots.push(Spot {
                        from: clip.at,
                        to: clip.at + clip.beats,
                        look: Look::Hall,
                    });
                }
                lane.gain.push((clip.at - 0.01, level));
                lane.gain.push((clip.at + clip.beats + 0.01, level));
                lane.clips.push(clip);
                self.heard.push(base.stage.players[player].song);
            }
        }
        lanes.extend(added.into_iter().map(|(_, lane)| lane));
    }

    /// Whether a song that is too fast or too slow for a part of its own should be heard anyway.
    fn only_answers(&self, song: usize, cell: &Cell) -> bool {
        let taste = self.base.taste;
        let alone = matches!(taste.voices, Some(Voices::One | Voices::None));
        !alone
            && taste.preset != Preset::Medley
            && !self.base.cast.acts[cell.slot.act].seats[song].can_sing()
    }

    /// The line of a song that suits a gap best: how well, its player and its number, where it
    /// goes, and its level.
    fn answer(
        &self,
        song: usize,
        n: usize,
        gap: (f64, f64),
        used: &[(usize, usize)],
        far: bool,
    ) -> Option<(f32, usize, usize, Clip, f32)> {
        let base = self.base;
        let cell = &base.cells[n];
        let act = &base.cast.acts[cell.slot.act];
        let seat = act.seats[song];
        let player = seat.player;
        let view = base.view(player);
        let is_loose = !seat.can_sing();
        let long = gap.1 - gap.0;
        let by =
            base.cast.shifts[song] - base.cast.shifts[base.stage.players[cell.slot.music].song];
        let harmony = base.stage.harmony(player, cell.slot.music, by);
        let wanted = base.stand(base.span_at(base.starts[n]));
        // Whoever is heard before everybody else has to be understood without what came before.
        let phrases: Vec<(usize, Line, f32)> = if far {
            view.calls()
        } else {
            let phrases = view.phrases().into_iter();
            phrases.map(|(at, line)| (at, line, 0.0)).collect()
        };
        phrases
            .into_iter()
            .filter_map(|(at, line, whole)| {
                let from = view.beat_at(line.from);
                let beats = if is_loose {
                    base.beats(line.to - line.from, gap.0)
                } else {
                    view.beat_at(line.to) - from
                };
                // A single shout is over before anybody knows who it was.
                let least = 2.0;
                if !(least..=long.min(if far { 9.0 } else { 7.0 })).contains(&beats) {
                    return None;
                }
                // On the same part of the beat as in its own song.
                let place = if is_loose {
                    (gap.0 * 2.0).ceil() / 2.0
                } else {
                    (gap.0 - from).ceil() + from
                };
                if place + beats > gap.1 {
                    return None;
                }
                // It leads into what follows, instead of standing there alone.
                let place = if far && cell.slot.kind == Kind::Intro {
                    place + (gap.1 - place - beats).floor().max(0.0)
                } else {
                    place
                };
                let bar = ((from - view.bar_beat(0)) / 4.0).max(0.0) as usize;
                let under = cell.music + ((place - base.starts[n]) / 4.0).max(0.0) as usize;
                let clash = harmony.map_or(0.6, |harmony| harmony.clash(bar, under));
                let hook = view.hook.get(bar).copied().unwrap_or(0.0);
                let again = used.iter().filter(|x| **x == (player, at)).count() as f32;
                let loud = ((line.loud - lufs(view.details.voice_top)) / 12.0).min(0.0);
                let score = 0.5 * (beats / long) as f32 + 0.5 * hook + loud + 0.8 * whole
                    - 0.6 * clash
                    - again
                    + 0.3 * share(&[base.taste.seed, 72, n as u64, at as u64]);
                let (before, after) = (self.pad(0.05, place), self.pad(0.12, place));
                let clip = Clip {
                    from: from - before,
                    at: place - before,
                    beats: beats + before + after,
                    fade_in: before,
                    fade_out: after,
                    way: if is_loose { Way::Loose } else { Way::Tied },
                };
                // Behind whoever leads.
                let level = (wanted - 4.5 - line.loud).clamp(-20.0, 18.0);
                Some((score, player, at, clip, level))
            })
            .filter(|best| best.0 > -0.2)
            .max_by(|a, b| a.0.total_cmp(&b.0))
    }

    fn pad(&self, seconds: f64, at: f64) -> f64 {
        self.base.beats(seconds, at)
    }

    /// A second voice that goes along with the first in the big moments, where its notes fit.
    fn harmonies(&mut self, lanes: &mut Vec<Lane>) {
        let base = self.base;
        let mut added: Vec<Lane> = Vec::new();
        for lane in lanes
            .iter()
            .filter(|lane| lane.lead && lane.stem == Stem::Voice)
        {
            // How well each distance fits, in all sections that are loud enough for it.
            let cells: Vec<_> = base
                .cells
                .iter()
                .zip(&base.starts)
                .filter(|(cell, _)| {
                    matches!(cell.slot.kind, Kind::Drop | Kind::Final | Kind::Chorus)
                })
                .filter(|(cell, _)| {
                    let player = cell.slot.voice.map(|voice| &base.stage.players[voice]);
                    player.is_some_and(|player| {
                        player.song == lane.song && player.view.times == lane.times
                    })
                })
                .collect();
            let score = |tune: i32| {
                let scores = cells.iter().filter_map(|(cell, _)| {
                    let voice = cell.slot.voice?;
                    let song = |player: usize| base.stage.players[player].song;
                    let by =
                        base.cast.shifts[song(voice)] - base.cast.shifts[song(cell.slot.music)];
                    let harmony = base.stage.harmony(voice, cell.slot.music, by + tune)?;
                    Some(harmony.score(cell.voice, cell.music, cell.slot.bars))
                });
                let scores: Vec<f32> = scores.collect();
                scores.iter().sum::<f32>() / scores.len().max(1) as f32
            };
            let best = [-5, 4, 3, 5]
                .into_iter()
                .map(|tune| (score(tune), tune))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, tune)) = best.filter(|best| best.0 > 0.5) else {
                continue;
            };
            let mut other = Lane {
                lead: false,
                guest: true,
                tune: tune as f32,
                wide: vec![(0.0, 1.0)],
                low_cut: vec![(0.0, 200.0)],
                ..lane.clone()
            };
            let inside = |beat: f64| {
                let near = |x: &&(&Cell, &f64)| {
                    let end = *x.1 + x.0.slot.bars as f64 * 4.0;
                    (*x.1 - 0.5..end).contains(&beat)
                };
                cells.iter().any(|x| near(&x))
            };
            for point in &mut other.gain {
                point.1 = if inside(point.0) { point.1 - 9.0 } else { OFF };
            }
            added.push(other);
        }
        lanes.extend(added);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_get_shorter_and_fill_the_time() {
        for beats in [2.0, 3.0, 7.0, 6.0] {
            let steps = quicker(beats);
            let sum: f64 = steps.iter().map(|step| step.1).sum();
            assert!((sum - beats).abs() < 1e-9);
            assert!(steps.windows(2).all(|pair| pair[0].1 >= pair[1].1));
        }
    }
}
