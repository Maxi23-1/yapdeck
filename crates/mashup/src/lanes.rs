//! Turns the cells of an arrangement into lanes: what plays from where to where, how loud, and
//! what is taken out of it.

use crate::{
    arrange::{is_own_drop, source, Cell, CLEAN},
    cast::{strain, Cast, Stage, WIDE_ROOM},
    chance::share,
    plan::{mood, Clip, Curve, Kind, Lane, Stem, Way, LEVEL},
    pulse::Pulse,
    study::{db, BASS, DRUMS, REST, VOICE},
    view::View,
    wish::{Preset, Taste},
};

/// Level between two lines, in decibels.
pub const CLOSED: f32 = -60.0;
/// Level of what is not there at all.
pub const OFF: f32 = -90.0;
/// Seconds before a bar line in which one piece of music gives way to another.
const JOIN: f64 = 0.012;
/// Beats in which the chords of one song rise out of those of another, or sink into them.
const BLEND: f64 = 2.0;
/// Lines closer than this, in seconds, are one long breath that was only cut in two.
const TOUCH: f64 = 0.12;

/// A curve at some beat. It stays level before its first point and after its last one.
pub fn value_at(curve: &[(f64, f32)], at: f64) -> f32 {
    let next = curve.partition_point(|point| point.0 <= at);
    match (next.checked_sub(1).map(|n| curve[n]), curve.get(next)) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * ((at - a.0) / (b.0 - a.0)) as f32,
        (Some(a), None) => a.1,
        (None, first) => first.map_or(0.0, |first| first.1),
    }
}

/// A curve that is moved up or down by so many decibels from each of these beats on.
fn with_steps(curve: &Curve, steps: &[(f64, f32)]) -> Curve {
    /// Beats that a step takes.
    const WIDTH: f64 = 0.02;
    let moved = |at: f64| {
        let step = steps.partition_point(|step| step.0 <= at);
        steps.get(step.saturating_sub(1)).map_or(0.0, |step| step.1)
    };
    let mut points: Vec<(f64, f32)> = curve.clone();
    for (at, _) in steps.iter().skip(1) {
        points.extend([at - WIDTH, *at].map(|at| (at, value_at(curve, at))));
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points
        .into_iter()
        .map(|(at, level)| {
            // What is closed stays closed.
            let by = if level > CLOSED + 10.0 {
                moved(at)
            } else {
                0.0
            };
            (at, level + by)
        })
        .collect()
}

/// Moves a curve up and down by another one, which has nothing to say after its last point. What is
/// closed stays closed.
pub fn bend(curve: &mut Curve, shape: &[(f64, f32)]) {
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
pub fn sweep(curve: &mut Curve, path: &[(f64, f32)]) -> bool {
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
pub fn between(from: f32, to: f32, t: f32) -> f32 {
    from * (to / from).powf(t)
}

/// What suits the last bars best, with a little chance, so that not every mashup ends alike.
fn ending(stage: &Stage, taste: &Taste, cells: &[Cell]) -> Ending {
    let last = &cells[cells.len() - 1];
    let slot = &last.slot;
    let view = &stage.players[slot.music].view;
    let is_end = slot.kind == Kind::Outro && last.music + slot.bars == view.ends;
    // Only words that are over can be the last ones.
    let is_said = slot.voice.is_some_and(|voice| {
        let view = &stage.players[voice].view;
        let exit = view.exits[last.voice + slot.bars];
        view.sings && exit.is_some_and(|exit| exit.clean >= CLEAN && exit.over > -8.0)
    });
    let energy = view.energy[last.music..last.music + slot.bars]
        .iter()
        .sum::<f32>()
        / slot.bars as f32;
    let suits = |ending: Ending| match ending {
        // A song that fades away or rings out has an end that nobody could make up.
        Ending::Own if is_end => 0.75 + 0.25 * (1.0 - energy),
        Ending::Hit => 0.25 + 0.3 * energy + 0.2 * taste.energy,
        Ending::Alone if is_said && slot.kind == Kind::Outro && slot.done > 0 => 0.65,
        Ending::Tape if taste.effects > 0.3 => 0.1 + 0.4 * energy + 0.15 * taste.chaos,
        Ending::Fade if slot.kind == Kind::Outro => 0.35 - 0.3 * taste.energy,
        _ => -1.0,
    };
    let all = [
        Ending::Own,
        Ending::Hit,
        Ending::Alone,
        Ending::Tape,
        Ending::Fade,
    ];
    let score = |ending: Ending| suits(ending) + 0.45 * share(&[taste.seed, 91, ending as u64]);
    all.into_iter()
        .max_by(|a, b| score(*a).total_cmp(&score(*b)))
        .unwrap_or(Ending::Hit)
}

/// Whether there are drums in such a section.
pub fn has_drums(kind: Kind) -> bool {
    !matches!(kind, Kind::Break | Kind::Tease)
}

/// A section, by its first cell and the one after its last.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub first: usize,
    pub last: usize,
    pub kind: Kind,
    /// Beats.
    pub from: f64,
    pub to: f64,
    /// Whether it lands with all its weight.
    pub hits: bool,
    /// Beats of silence that it holds before the next one lands.
    pub breath: f64,
    /// Whether the song that plays builds up to its own drop here, and needs no help with it.
    pub own: bool,
}

/// How a mashup says goodbye.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The way the song itself ends, until its last note is gone.
    Own,
    /// One last hit, and a word that echoes.
    Hit,
    /// The music leaves, and the last words are sung alone.
    Alone,
    /// Everything slows down until it stands still.
    Tape,
    /// It gets quieter and duller, part by part.
    Fade,
}

/// Bars at the end in which only the voice is left.
pub const ALONE: f64 = 4.0;
/// Beats in which everything comes to a stop.
pub const BRAKE: f64 = 4.0;
/// Seconds that the last note of a song may ring at most.
const LONGEST: f64 = 9.0;

/// Turns cells into lanes.
pub struct Lanes<'a> {
    pub stage: &'a Stage<'a>,
    pub cast: &'a Cast,
    pub taste: &'a Taste,
    pub cells: &'a [Cell],
    /// Beat at which each cell begins, and the end.
    pub starts: Vec<f64>,
    pub spans: Vec<Span>,
    /// Beats in a minute in each of those.
    pub bpms: Vec<f64>,
    /// All tempos, with the beat at which each one begins.
    pub tempo: Vec<(f64, f64)>,
    pub pulse: Pulse,
    pub ending: Ending,
}

impl<'a> Lanes<'a> {
    pub fn new(stage: &'a Stage<'a>, cast: &'a Cast, taste: &'a Taste, cells: &'a [Cell]) -> Self {
        let mut starts = vec![0.0];
        for cell in cells {
            starts.push(starts[starts.len() - 1] + cell.slot.bars as f64 * 4.0);
        }
        let mut spans: Vec<Span> = Vec::new();
        for (n, cell) in cells.iter().enumerate() {
            let slot = &cell.slot;
            match spans.last_mut() {
                Some(span) if cells[span.first].slot.section == slot.section => {
                    span.last = n + 1;
                    span.to = starts[n + 1];
                }
                last => {
                    let built = last.is_some_and(|last| last.kind == Kind::Build);
                    spans.push(Span {
                        first: n,
                        last: n + 1,
                        kind: slot.kind,
                        from: starts[n],
                        to: starts[n + 1],
                        hits: slot.kind == Kind::Drop
                            || built && matches!(slot.kind, Kind::Final | Kind::Chorus),
                        breath: 0.0,
                        own: false,
                    });
                }
            }
        }
        for n in 1..spans.len() {
            let first = spans[n].first;
            if is_own_drop(stage, &cells[first - 1], &cells[first]) {
                spans[n - 1].own = true;
            } else if spans[n].hits {
                let is_long = taste.effects > 0.85 && spans[n - 1].to - spans[n - 1].from > 30.0;
                spans[n - 1].breath = if is_long { 2.0 } else { 1.0 };
            }
        }
        let bpms = pace(stage, cast, taste, cells, &spans);
        let tempo = tempo(&spans, &bpms);
        Self {
            stage,
            cast,
            taste,
            cells,
            starts,
            spans,
            pulse: Pulse::new(&tempo),
            bpms,
            tempo,
            ending: ending(stage, taste, cells),
        }
    }

    /// How far a song is from its own speed in a section, as a logarithm. Nothing if its beats are
    /// only set in one by one.
    pub fn off(&self, span: usize, song: usize) -> f32 {
        let act = &self.cast.acts[self.cells[self.spans[span].first].slot.act];
        let seat = &act.seats[song];
        if seat.is_cut() {
            0.0
        } else {
            seat.off + (self.bpms[span] / act.bpm).ln() as f32
        }
    }

    pub fn end(&self) -> f64 {
        self.starts[self.starts.len() - 1]
    }

    /// Seconds that there is something to hear after the last beat.
    pub fn rings(&self) -> f64 {
        match self.ending {
            Ending::Own => {
                let last = &self.cells[self.cells.len() - 1];
                self.view(last.slot.music).tail().clamp(1.0, LONGEST) + 0.3
            }
            Ending::Hit => 3.2,
            Ending::Alone => 3.8,
            Ending::Tape => 1.2,
            Ending::Fade => 1.0,
        }
    }

    pub fn view(&self, player: usize) -> &View<'_> {
        &self.stage.players[player].view
    }

    /// Seconds, as beats at some place.
    pub fn beats(&self, seconds: f64, at: f64) -> f64 {
        seconds / self.pulse.length(at)
    }

    pub fn span_at(&self, beat: f64) -> usize {
        self.spans.partition_point(|span| span.from <= beat).max(1) - 1
    }

    /// Which player and bar a part of the music comes from in a cell, if it plays.
    pub fn source(&self, cell: &Cell, part: usize) -> Option<(usize, usize)> {
        source(self.stage, cell, part)
    }

    /// The same, but only if it can really be heard.
    pub fn heard(&self, cell: &Cell, part: usize) -> Option<usize> {
        let (player, bar) = self.source(cell, part)?;
        let there = self.view(player).there(part, bar, cell.slot.bars);
        (there > 0.2).then_some(player)
    }

    /// How strong some parts of the music are in a cell.
    fn power_of(&self, cell: &Cell, parts: &[usize]) -> f32 {
        let of = |part: &usize| {
            let (player, bar) = self.source(cell, *part)?;
            let view = self.view(player);
            let loud = view.loudness(bar..bar + cell.slot.bars, &[*part]);
            Some(10f32.powf((loud + LEVEL - view.loud) / 10.0))
        };
        parts.iter().filter_map(of).sum()
    }

    /// The same for all the music of a section.
    fn power(&self, span: usize) -> f32 {
        let span = &self.spans[span];
        let (mut power, mut bars) = (0.0, 0.0);
        for cell in &self.cells[span.first..span.last] {
            let count = cell.slot.bars as f32;
            power += self.power_of(cell, &[DRUMS, BASS, REST]) * count;
            bars += count;
        }
        power / f32::max(bars, 1.0)
    }

    /// Decibels for the bass and the chords of a cell, so that nothing sinks or jumps when the music
    /// changes hands within a section.
    fn trim(&self, cell: usize) -> f32 {
        const MOST: f32 = 5.0;
        let span = self.span_at(self.starts[cell] + 0.5);
        let cell = &self.cells[cell];
        let ground = self.power_of(cell, &[BASS, REST]);
        if ground < 1e-7 {
            return 0.0;
        }
        let wanted = (self.power(span) - self.power_of(cell, &[DRUMS])).max(ground * 0.1);
        (db(wanted / ground) * 0.85).clamp(-MOST, MOST)
    }

    /// Decibels that bring the music of a section to its level, and that level.
    fn level(&self, span: usize) -> (f32, f32) {
        let target = LEVEL + mood(self.spans[span].kind);
        let is = 10.0 * self.power(span).max(1e-7).log10();
        // A quiet passage stays a little quieter: that is what it is for.
        let by = ((target - is) * 0.85).clamp(-9.0, 8.0);
        (by, is + by)
    }

    /// Runs of cells in which something goes on without a jump: first cell, the one after the last,
    /// and the bar it starts with.
    fn runs(&self, at: impl Fn(&Cell) -> Option<usize>) -> Vec<(usize, usize, usize)> {
        let mut runs: Vec<(usize, usize, usize)> = Vec::new();
        for (n, cell) in self.cells.iter().enumerate() {
            let Some(bar) = at(cell) else { continue };
            let played = |run: &(usize, usize, usize)| {
                let cells = self.cells[run.0..run.1].iter();
                cells.map(|cell| cell.slot.bars).sum::<usize>()
            };
            match runs.last_mut() {
                Some(run) if run.1 == n && run.2 + played(run) == bar => run.1 = n + 1,
                _ => runs.push((n, n + 1, bar)),
            }
        }
        runs
    }

    /// Beats before and after the start of a cell in which chords come and go slowly. Nothing if it
    /// begins with a hit.
    fn blend(&self, cell: usize) -> f64 {
        if !self.taste.is_woven() || cell == 0 || cell >= self.cells.len() {
            return 0.0;
        }
        let span = self.span_at(self.starts[cell] + 0.5);
        let is_sharp = self.spans[span].first == cell
            && (self.spans[span].hits || span > 0 && self.spans[span - 1].breath > 0.0);
        if is_sharp {
            0.0
        } else {
            BLEND
        }
    }

    /// The drums, the bass or the chords of a player, wherever they are used.
    pub fn music(&self, player: usize, part: usize) -> Option<Lane> {
        let view = self.view(player);
        let from = |cell: &Cell| self.source(cell, part).filter(|x| x.0 == player);
        let mut clips = Vec::new();
        for (first, last, bar) in self.runs(|cell| from(cell).map(|x| x.1)) {
            let (at, end) = (self.starts[first], self.starts[last]);
            let join = self.beats(JOIN, at);
            // Chords may ring on for a moment if nothing takes their place.
            let next = self
                .cells
                .get(last)
                .and_then(|cell| self.source(cell, part));
            let rings = if next.is_none() && part != BASS {
                self.beats(0.25, end)
            } else {
                0.0
            };
            // Its own chords, but from another place, would only be a mess on top of each other.
            let whose = |cell: Option<&Cell>| {
                let source = cell.and_then(|cell| self.source(cell, part));
                source.map(|source| source.0)
            };
            let before = whose(first.checked_sub(1).map(|n| &self.cells[n]));
            let (enters, leaves) = if part == REST {
                let enters = if before == Some(player) {
                    0.0
                } else {
                    self.blend(first)
                };
                let leaves = if whose(self.cells.get(last)) == Some(player) {
                    0.0
                } else {
                    self.blend(last)
                };
                (enters, leaves)
            } else {
                (0.0, 0.0)
            };
            let lead = if first == 0 { 0.0 } else { enters.max(join) };
            let mut rings = rings.max(leaves);
            let mut sinks = 0.0;
            if last == self.cells.len() && self.ending == Ending::Own {
                // What was recorded after the last bar is what makes it an end.
                let bars = ((end - at) / 4.0).round() as usize;
                if bar + bars == view.ends {
                    let tail = view.tail().clamp(0.4, LONGEST);
                    rings = self.beats(tail, end);
                    sinks = self.beats(tail.min(2.0), end);
                }
            }
            clips.push(Clip {
                from: view.bar_beat(bar) - lead,
                at: at - lead,
                beats: end - at + lead + rings,
                // It is there when the bar begins, and only then the other one goes.
                fade_in: lead,
                fade_out: if sinks > 0.0 { sinks } else { rings.max(join) },
                way: Way::Tied,
            });
        }
        if clips.is_empty() {
            return None;
        }
        let song = self.stage.players[player].song;
        let act = self.cells[0].slot.act;
        if part == DRUMS && self.cast.acts[act].seats[song].is_cut() {
            clips = clips
                .iter()
                .flat_map(|clip| self.beat_by_beat(player, clip))
                .collect();
        }

        let own = LEVEL - view.loud;
        let mut gain: Curve = Vec::new();
        let mut low_cut: Curve = vec![(0.0, 20.0)];
        // Calm music has no sharp edges.
        let top = match (part, self.taste.energy) {
            (DRUMS, energy) if energy < 0.35 => 6500.0,
            (REST, energy) if energy < 0.35 => 11_000.0,
            _ => 20_000.0,
        };
        let softer = if part == DRUMS && self.taste.energy < 0.35 {
            -3.0
        } else {
            0.0
        };
        let mut high_cut: Curve = vec![(0.0, top)];
        for (n, span) in self.spans.iter().enumerate() {
            let (start, end) = (span.from, span.to);
            let quick = self.beats(0.008, start);
            let mut level = own + self.level(n).0 + softer;
            let share = [0.0, 0.5, 0.0, 1.0][part];
            for cell in &self.cells[span.first..span.last] {
                if let Some(voice) = cell.slot.voice.filter(|_| share > 0.0) {
                    level -= self.balance(n, voice).1 * share;
                    break;
                }
            }
            let set = |curve: &mut Curve, at: f64, value: f32| {
                let last = curve.last().map_or(value, |x| x.1);
                curve.push(((at - quick * 1.5).max(0.0), last));
                curve.push(((at - quick * 0.5).max(0.0), value));
            };
            set(&mut gain, start, level);
            let long = end - start;
            match span.kind {
                Kind::Intro if self.opens_itself() => {}
                Kind::Intro => {
                    // It opens up, and the bass waits for the second half.
                    let open = (long / 2.0).max(8.0);
                    high_cut = vec![(0.0, 350.0), (open, 9000.0f32.min(top)), (open + 2.0, top)];
                    if part == BASS && start == 0.0 {
                        gain = vec![(0.0, OFF), (open - 0.05, OFF), (open, level)];
                    }
                }
                Kind::Tease => {
                    high_cut = vec![(0.0, 900.0), (long - 4.0, 2500.0), (long, top)];
                }
                Kind::Build if span.own => {}
                Kind::Build => {
                    let rise = end - long.min(32.0);
                    let edge = if part == DRUMS { 260.0 } else { 480.0 };
                    if part == BASS {
                        // The longer it takes, the later the bass goes.
                        set(&mut gain, end - long.min(16.0), OFF);
                    } else {
                        low_cut.push((rise, 20.0));
                        low_cut.push((end - 1.0, edge));
                        low_cut.push((end - quick, edge));
                        low_cut.push((end, 20.0));
                    }
                }
                Kind::Outro if self.ending == Ending::Alone => {
                    let gone = end - ALONE * 4.0;
                    let sinks = if part == REST { 6.0 } else { 0.05 };
                    gain.push((gone, level));
                    gain.push((gone + sinks, OFF));
                    if part == REST {
                        high_cut.push((gone - 2.0, top));
                        high_cut.push((gone + sinks, 600.0));
                    }
                }
                Kind::Outro if self.ending != Ending::Fade => {}
                Kind::Outro => {
                    let half = start + long / 2.0;
                    if part == REST {
                        high_cut.push((half, top));
                        high_cut.push((end, 500.0));
                        gain.push((end - 4.0, level));
                        gain.push((end, -60.0));
                    } else {
                        let late = if long > 16.0 { long / 4.0 } else { 0.0 };
                        set(&mut gain, half + late, OFF);
                    }
                }
                _ => {}
            }
            // Everything holds its breath before it hits.
            if span.breath > 0.0 {
                set(&mut gain, end - span.breath, OFF);
            }
        }
        if part != DRUMS && self.taste.is_woven() {
            // Whoever takes over has its own level from the first moment, and keeps it while it fades.
            let mut steps = Vec::new();
            for (n, cell) in self.cells.iter().enumerate() {
                if from(cell).is_some() {
                    let goes_on = n > 0 && from(&self.cells[n - 1]).is_some();
                    let early = if goes_on { 0.0 } else { self.blend(n) + 0.1 };
                    steps.push((self.starts[n] - early, self.trim(n)));
                }
            }
            gain = with_steps(&gain, &steps);
        }
        bend(&mut gain, &self.arrival());
        Some(Lane {
            stem: [Stem::Voice, Stem::Drums, Stem::Bass, Stem::Rest][part],
            clips,
            gain,
            low_cut,
            high_cut,
            duck: match part {
                REST => 1.0,
                DRUMS => 0.6,
                _ => 0.0,
            },
            ..self.lane(player)
        })
    }

    /// Whether it begins just as one of the songs does.
    fn opens_itself(&self) -> bool {
        let first = &self.cells[0];
        first.slot.kind == Kind::Intro && first.music == self.view(first.slot.music).begins
    }

    /// How the music comes up at the very beginning. A song that starts softly needs no help, and
    /// one that starts with everything it has gets time to arrive.
    fn arrival(&self) -> [(f64, f32); 3] {
        let first = &self.cells[0];
        let view = self.view(first.slot.music);
        let strong = view.energy.get(first.music).copied().unwrap_or(0.5);
        let (from, beats) = match first.slot.kind {
            Kind::Intro if self.opens_itself() => {
                (-6.0 - 12.0 * strong, 2.0 + 8.0 * f64::from(strong))
            }
            Kind::Intro => (-12.0, 4.0),
            _ => (-16.0, 8.0),
        };
        [(0.0, from), (beats * 0.6, from * 0.25), (beats, 0.0)]
    }

    /// The same clip, with every beat on its own at the speed it always had. Drums are heard as
    /// they were played, at any tempo.
    fn beat_by_beat(&self, player: usize, clip: &Clip) -> Vec<Clip> {
        let first = (clip.from + 0.5).floor();
        let begins = clip.at + first - clip.from;
        let own = 60.0 / self.stage.players[player].bpm;
        (0..clip.beats as usize)
            .map(|n| {
                let at = begins + n as f64;
                let lead = if at > 0.0 { JOIN } else { 0.0 };
                let length = self.pulse.length(at);
                // The next hit of the song must not be heard before its time.
                let beats = (own / length).min(1.0) - 0.03;
                Clip {
                    from: first + n as f64 - lead / own,
                    at: at - lead / length,
                    beats,
                    fade_in: 0.5 * lead / length,
                    fade_out: 0.08,
                    way: Way::Loose,
                }
            })
            .collect()
    }

    /// An empty lane of a player.
    pub fn lane(&self, player: usize) -> Lane {
        Lane {
            song: self.stage.players[player].song,
            times: self.view(player).times,
            stem: Stem::Voice,
            lead: false,
            guest: false,
            tune: 0.0,
            wide: vec![(0.0, 0.0)],
            clips: Vec::new(),
            gain: Vec::new(),
            low_cut: vec![(0.0, 105.0)],
            high_cut: vec![(0.0, 20_000.0)],
            duck: 0.0,
            spots: Vec::new(),
        }
    }

    /// How loud whoever carries the melody of a section should be, in LUFS.
    pub fn stand(&self, span: usize) -> f32 {
        let kind = self.spans[span].kind;
        // Where hardly anything else plays, the voice has to carry the moment by itself.
        self.level(span).1.max(LEVEL + mood(kind) - 2.0) + above(kind)
    }

    /// How loud the voice has to be over the music of a section, in LUFS, and how many decibels the
    /// chords have to give in so that words are heard.
    pub fn balance(&self, span: usize, player: usize) -> (f32, f32) {
        let gain = self.level(span).0;
        let mut wanted = self.stand(span);
        let cells = &self.cells[self.spans[span].first..self.spans[span].last];
        // Words live between 1 and 4 kHz. There the voice has to win against the chords.
        let (mut voice, mut chords, mut loud) = (1e-9, 1e-9, 1e-9);
        let lead = self.view(player).lead();
        for cell in cells.iter().filter(|cell| cell.slot.voice == Some(player)) {
            for n in 0..cell.slot.bars {
                let bar = &self.view(player).bars[cell.voice + n];
                voice += bar.band[lead][2];
                loud += bar.loud[lead];
                for part in [REST, DRUMS] {
                    if let Some((player, from)) = self.source(cell, part) {
                        let view = self.view(player);
                        let share = if part == REST { 1.0 } else { 0.8 };
                        let own = 10f32.powf((LEVEL - view.loud + gain) / 10.0);
                        let bar = view.bars.get(from + n);
                        chords += bar.map_or(0.0, |bar| bar.band[part][2]) * own * share;
                    }
                }
            }
        }
        // What the voice will have there once it is as loud as wanted, against ducked chords.
        let presence = db(voice / loud) + wanted + 0.691;
        let short = db(chords) - 3.0 + 3.0 - presence;
        wanted += short.clamp(-2.0, 4.0);
        (wanted, (short - 4.0).clamp(0.0, 3.0))
    }

    /// The last line that a singer sings before a cell, and the beat where it is over. Whoever is in
    /// the middle of a sentence finishes it first. If somebody else has the word by then, that
    /// sentence is not begun.
    pub fn last_words(&self, player: usize, cell: usize, bar: usize) -> Option<(usize, f64)> {
        let view = self.view(player);
        let lines = &view.details.lines;
        let exit = view.exits[bar]?;
        let end = self.starts[cell];
        let to_beat = |time: f64| view.beat_at(time) - view.bar_beat(bar) + end;
        let usual = (exit.line, end + exit.over);
        if !view.sings || exit.clean >= CLEAN {
            return Some(usual);
        }
        // Whoever comes next may begin a little before their own bar.
        let next = (cell..self.cells.len()).find_map(|at| {
            let next = &self.cells[at];
            let entry = self.view(next.slot.voice?).entries[next.voice];
            Some(self.starts[at] - entry.map_or(0.0, |entry| entry.over.max(0.0)))
        });
        let until = next.unwrap_or(self.end()) - 1.0;
        let last = view
            .sentence_end(bar)
            .map(|line| (line, to_beat(lines[line].to)));
        // Or stops one sentence earlier, which leaves a moment for whoever comes next.
        let before = || {
            let line = view.sentence_before(bar)?;
            Some((line, to_beat(lines[line].to)))
        };
        let last = last.filter(|last| last.1 < until).or_else(before);
        Some(last.unwrap_or(usual))
    }

    /// The melody of a player: its voice, line by line, or an instrument.
    pub fn voice(&self, player: usize) -> Option<Lane> {
        let view = self.view(player);
        let runs = self.runs(|cell| (cell.slot.voice == Some(player)).then_some(cell.voice));
        if runs.is_empty() {
            return None;
        }
        let mut clips = Vec::new();
        let mut gain: Curve = Vec::new();
        for (first, last, bar) in runs {
            let (at, end) = (self.starts[first], self.starts[last]);
            let bars = ((end - at) / 4.0).round() as usize;
            let shift = at - view.bar_beat(bar);
            if !view.sings {
                // An instrument takes the place of the singer.
                let join = self.beats(JOIN, at);
                let rings = self.beats(0.3, end);
                clips.push(Clip {
                    from: view.bar_beat(bar) - join,
                    at: at - join,
                    beats: end - at + join + rings,
                    fade_in: join,
                    fade_out: rings,
                    way: Way::Tied,
                });
                let is = view.loudness(bar..bar + bars, &[REST]);
                for (n, span) in self.spans.iter().enumerate() {
                    if span.to <= at || span.from >= end {
                        continue;
                    }
                    let level = (self.balance(n, player).0 - is).clamp(-20.0, 20.0);
                    gain.push(((span.from.max(at) - 0.05).max(0.0), level));
                    let hold = if span.breath > 0.0 {
                        span.to - span.breath
                    } else {
                        span.to.min(end) - 0.1
                    };
                    gain.push((hold, level));
                    if span.breath > 0.0 {
                        gain.push((hold + 0.02, OFF));
                        gain.push((span.to - 0.06, OFF));
                    }
                }
                continue;
            }
            let (Some(entry), Some(exit)) = (view.entries[bar], view.exits[bar + bars]) else {
                continue;
            };
            let lines = &view.details.lines;
            if exit.line < entry.line {
                continue;
            }
            let said = self.last_words(player, last, bar + bars);
            let said = said.filter(|said| said.0 >= entry.line);
            let said = said.map_or(exit.line, |said| said.0);
            let sung = &lines[entry.line..=said];
            let power: f32 = sung
                .iter()
                .map(|line| 10f32.powf(line.loud / 10.0) * (line.to - line.from) as f32)
                .sum();
            let time: f64 = sung.iter().map(|line| line.to - line.from).sum();
            let usual = 10.0 * (power / time as f32).max(1e-9).log10();
            let to_beat = |time: f64| view.beat_at(time) + shift;
            for (n, line) in sung.iter().enumerate() {
                let index = entry.line + n;
                // A little air before and after each line, but never into its neighbours.
                let before = index.checked_sub(1).map_or(0.0, |i| lines[i].to);
                let after = lines.get(index + 1).map_or(f64::MAX, |line| line.from);
                // The end of a sentence is as loud as the rest of it.
                let span = self.span_at((to_beat(line.from) + 0.5).min(end - 0.5));
                let wanted = self.balance(span, player).0;
                // Quiet lines come up most of the way, not all of it.
                let level = wanted - usual - 0.75 * (line.loud - usual).clamp(-10.0, 10.0);
                let level = level.clamp(-24.0, 24.0);
                if n > 0 && line.from - before < TOUCH {
                    gain.push((to_beat(line.from + 0.01), level));
                } else {
                    let from = (line.from - 0.14).max((before + line.from) / 2.0);
                    gain.push((to_beat(from), CLOSED));
                    gain.push((to_beat(line.from - (line.from - from) * 0.3), level));
                }
                gain.push((to_beat(line.to), level));
                if n + 1 == sung.len() || after - line.to >= TOUCH {
                    let to = (line.to + 0.3).min((line.to + after) / 2.0);
                    gain.push((to_beat(to), CLOSED));
                }
            }
            let from = view.beat_at(sung[0].from - 0.2).max(0.0);
            let to = view.beat_at(sung[sung.len() - 1].to + 0.4);
            clips.push(Clip {
                from,
                at: from + shift,
                beats: to - from,
                fade_in: self.beats(0.05, at),
                fade_out: self.beats(0.1, end),
                way: Way::Tied,
            });
        }
        // Nothing may begin before the mashup does.
        for clip in &mut clips {
            let early = (-clip.at).max(0.0);
            clip.at += early;
            clip.from += early;
            clip.beats -= early;
        }
        clips.retain(|clip| clip.beats > 0.0);
        for point in &mut gain {
            point.0 = point.0.max(0.0);
        }
        if gain.first().is_some_and(|first| first.0 > 0.0) {
            gain.insert(0, (0.0, OFF));
        }
        gain.push((self.end() + 4.0, gain.last().map_or(OFF, |x| x.1)));
        // In the big moments the voice stands on both sides of the stage.
        let wide = self.spans.iter().flat_map(|span| {
            let wide = match span.kind {
                Kind::Drop | Kind::Final => 0.8,
                Kind::Chorus => 0.6,
                Kind::Build => 0.3,
                _ => 0.0,
            };
            [(span.from, wide), (span.to - 0.1, wide)]
        });
        Some(Lane {
            stem: if view.lead() == VOICE {
                Stem::Voice
            } else {
                Stem::Rest
            },
            lead: true,
            wide: if view.sings {
                wide.collect()
            } else {
                vec![(0.0, 0.0)]
            },
            clips,
            gain,
            low_cut: vec![(0.0, if view.sings { 105.0 } else { 180.0 })],
            ..self.lane(player)
        })
    }
}

/// The tempo of every section. Where the songs come from different tempos, each section goes a little
/// towards those that are heard most in it. It slows down into a break, and the last big moment is a
/// little faster. Songs that can stay as they are do.
fn pace(stage: &Stage, cast: &Cast, taste: &Taste, cells: &[Cell], spans: &[Span]) -> Vec<f64> {
    /// Less than this is not worth a change.
    const LEAST: f32 = 0.018;
    let act = |span: &Span| &cast.acts[cells[span.first].slot.act];
    let same = spans
        .windows(2)
        .all(|pair| act(&pair[0]).bpm == act(&pair[1]).bpm);
    let far = |span: &Span| act(span).seats.iter().any(|seat| seat.off.abs() > 0.02);
    if !same || taste.preset == Preset::Medley || !spans.iter().any(far) {
        return spans.iter().map(|span| act(span).bpm).collect();
    }
    let last = spans
        .iter()
        .rposition(|span| matches!(span.kind, Kind::Drop | Kind::Final));
    let mut now = 0.0f32;
    let mut paces = Vec::with_capacity(spans.len());
    for (n, span) in spans.iter().enumerate() {
        let seats = &act(span).seats;
        // How much each part is worth, how far it is from its own tempo, and whether it is sung.
        let mut parts: Vec<(f32, f32, bool)> = Vec::new();
        for cell in &cells[span.first..span.last] {
            let slot = &cell.slot;
            let of = |player: usize| seats[stage.players[player].song];
            let roles = [
                (1.0, Some(slot.music)),
                (0.4, Some(slot.drums)),
                (1.3, slot.voice),
            ];
            for (n, (worth, player)) in roles.into_iter().enumerate() {
                let Some(player) = player else { continue };
                let seat = of(player);
                if !seat.is_cut() {
                    let sings = n == 2 && stage.players[player].view.sings;
                    parts.push((worth * slot.bars as f32, seat.off, sings));
                }
            }
        }
        let all: f32 = parts.iter().map(|part| part.0).sum::<f32>().max(1.0);
        let is_lively = taste.energy > 0.45 && taste.chaos > 0.3;
        let lift = match span.kind {
            _ if !is_lively => 0.0,
            _ if Some(n) == last => 0.03,
            Kind::Break if n > 0 && span.to - span.from > 24.0 => -0.03,
            _ => 0.0,
        };
        let cost = |by: f32| {
            let hurts = parts
                .iter()
                .map(|(worth, off, sings)| worth * strain(off + by, *sings));
            hurts.sum::<f32>() / all + 400.0 * (by - lift).powi(2) + 60.0 * (by - now).powi(2)
        };
        let fits = |by: &f32| {
            let mut offs = parts.iter().map(|part| (part.1 + by).abs());
            // Whoever is at the edge already can only come back from it.
            offs.all(|off| off < WIDE_ROOM - 0.003) || *by == 0.0
        };
        let best = (-9..=9)
            .map(|step| step as f32 * 0.005)
            .filter(fits)
            .min_by(|a, b| cost(*a).total_cmp(&cost(*b)))
            .unwrap_or(0.0);
        if (best - now).abs() >= LEAST || !fits(&now) {
            now = best;
        }
        paces.push(act(span).bpm * f64::from(now).exp());
    }
    paces
}

/// All tempos of a mashup. A change that is not a new song's own tempo comes beat by beat.
fn tempo(spans: &[Span], bpms: &[f64]) -> Vec<(f64, f64)> {
    let mut tempo: Vec<(f64, f64)> = Vec::new();
    for (n, (span, bpm)) in spans.iter().zip(bpms).enumerate() {
        let last = n.checked_sub(1).map(|n| (spans[n], bpms[n]));
        if let Some((last, before)) = last.filter(|last| last.1 != *bpm) {
            let step = (bpm / before).ln();
            let long = (last.to - last.from).min(8.0);
            if step.abs() < 0.06 {
                for beat in 1..long as usize {
                    let share = beat as f64 / long;
                    tempo.push((
                        span.from - long + beat as f64,
                        before * (step * share).exp(),
                    ));
                }
            }
        }
        if tempo.last().is_none_or(|last| last.1 != *bpm) {
            tempo.push((span.from, *bpm));
        }
    }
    tempo
}

/// How much louder than its music a voice should be, in decibels. Released songs are between -4
/// and 3.
pub fn above(kind: Kind) -> f32 {
    match kind {
        Kind::Drop | Kind::Final => -1.5,
        Kind::Chorus => -0.8,
        Kind::Break | Kind::Tease => 2.5,
        _ => 0.0,
    }
}

/// When somebody sings in a lane, in beats.
pub fn words(lane: &Lane) -> Vec<(f64, f64)> {
    let mut words: Vec<(f64, f64)> = Vec::new();
    let mut open = None;
    for (at, level) in &lane.gain {
        match (open, *level > CLOSED + 5.0) {
            (None, true) => open = Some(*at),
            (Some(from), false) => {
                words.push((from, *at));
                open = None;
            }
            _ => {}
        }
    }
    words.extend(
        open.zip(lane.gain.last())
            .map(|(from, last)| (from, last.0)),
    );
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_is_moved_in_steps_and_what_is_closed_stays_so() {
        let curve = vec![(0.0, -3.0), (16.0, -3.0), (16.1, OFF)];
        let moved = with_steps(&curve, &[(0.0, 1.0), (8.0, -2.0)]);
        assert!(moved.windows(2).all(|pair| pair[0].0 <= pair[1].0));
        let at = |beat: f64| {
            let next = moved.partition_point(|point| point.0 <= beat);
            moved[next - 1].1
        };
        assert_eq!((at(4.0), at(8.5), at(17.0)), (-2.0, -5.0, OFF));
        assert_eq!(with_steps(&curve, &[]), curve);
    }
}
