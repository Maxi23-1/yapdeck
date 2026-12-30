//! Listens to a plan before there is any sound: from what is known about every half beat of the
//! songs, it works out what would be heard, and how good that is.

use crate::{
    arrange::Cell,
    cast::{strain, Stage},
    fit::{clash, shift_cost, turned},
    plan::{Kind, Plan, Stem, Way},
    study::{db, BASS, DRUMS, REST, VOICE},
    tape::Reader,
    MOST_SONGS,
};

/// What was heard.
pub struct Heard {
    /// How good it is, only of use to compare plans.
    pub score: f32,
    /// How much sung notes rub against the chords. Released songs are between 0.4 and 0.6.
    pub clash: f32,
    /// How much changes of speed are heard, 1 where everybody notices.
    pub strain: f32,
    /// How much of the time two songs or more are heard at once, 0 to 1.
    pub mixed: f32,
    /// Stretches in beats in which only one song is heard for longer than [`ALONE`] bars.
    pub lonely: Vec<(f64, f64)>,
    /// The clash in each beat, and how much is sung there.
    beats: Vec<(f32, f32)>,
}

/// Bars after which one song on its own begins to sound as if there was no other.
pub const ALONE: usize = 8;
/// Bars at the beginning and at the end in which a song may be itself.
const EDGES: (usize, usize) = (4, 8);
/// Share of everything that is heard which a song needs to be noticed.
const NOTICED: f32 = 0.05;

/// The longest runs of bars for which something is true, with the first and the one after the last.
fn runs(count: usize, is: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for bar in (0..count).filter(|bar| is(*bar)) {
        match runs.last_mut() {
            Some(run) if run.1 == bar => run.1 = bar + 1,
            _ => runs.push((bar, bar + 1)),
        }
    }
    runs
}

/// More than this is heard as wrong.
const SOUR: f32 = 0.85;

impl Heard {
    /// Places where voice and music do not go together: player and bar of each.
    pub fn clashes(&self, cells: &[Cell]) -> Vec<[usize; 4]> {
        let mut bad = Vec::new();
        let mut at = 0;
        for cell in cells {
            let next = at + cell.slot.bars * 4;
            let beats = &self.beats[at.min(self.beats.len())..next.min(self.beats.len())];
            let sung: f32 = beats.iter().map(|beat| beat.1).sum();
            let sour: f32 = beats.iter().map(|beat| beat.0 * beat.1).sum();
            if let Some(voice) = cell.slot.voice.filter(|_| sour > SOUR * sung) {
                bad.push([voice, cell.voice, cell.slot.music, cell.music]);
            }
            at = next;
        }
        bad
    }
}

/// Middle of the bands that levels are known in, in hertz.
const BANDS: [f32; 4] = [90.0, 450.0, 2000.0, 8000.0];

struct Track<'a> {
    gain: Reader<'a>,
    low: Reader<'a>,
    high: Reader<'a>,
}

pub fn listen(stage: &Stage, plan: &Plan, together: bool) -> Heard {
    let pulse = plan.pulse();
    let end = plan.sections.last();
    let end = end.map_or(0.0, |last| pulse.beat(last.to));
    let read = |curve| Reader::new(curve);
    let mut tracks: Vec<Track> = plan
        .lanes
        .iter()
        .map(|lane| Track {
            gain: read(&lane.gain),
            low: read(&lane.low_cut),
            high: read(&lane.high_cut),
        })
        .collect();
    let mut next_clip = vec![0usize; plan.lanes.len()];
    let halves = (end * 2.0).round() as usize;
    let (mut loud, mut beats) = (
        Vec::with_capacity(halves),
        vec![(0.0f32, 0.0f32); halves / 2 + 1],
    );
    let (mut hidden, mut sung) = (0.0f32, 0.0f32);
    let (mut heard, mut stretched) = (1e-6f32, 0.0f32);
    // How much there is of each song in every bar.
    let mut parts = vec![[0.0f32; MOST_SONGS]; (halves / 8).max(1)];
    let last_bar = parts.len() - 1;
    // The same with those that only answer, and which parts of whom there are.
    let mut with_guests = parts.clone();
    let mut roles = vec![[[0.0f32; 4]; MOST_SONGS]; parts.len()];
    // How often two songs play their bass at once.
    let mut mud = 0.0f32;
    for half in 0..halves {
        let beat = half as f64 / 2.0 + 0.25;
        let bar = (half / 8).min(last_bar);
        let (mut all, mut voice, mut under) = (0.0f32, 0.0f32, 0.0f32);
        let mut deep = [0.0f32; MOST_SONGS];
        let (mut notes, mut chords) = ([0.0f32; 12], [0.0f32; 12]);
        for (n, lane) in plan.lanes.iter().enumerate() {
            let clips = &lane.clips;
            while next_clip[n] < clips.len()
                && clips[next_clip[n]].at + clips[next_clip[n]].beats <= beat
            {
                next_clip[n] += 1;
            }
            let Some(clip) = clips.get(next_clip[n]).filter(|clip| clip.at <= beat) else {
                continue;
            };
            let gain = tracks[n].gain.value(beat);
            if gain < -50.0 {
                continue;
            }
            let Some(player) = stage
                .players
                .iter()
                .find(|player| player.song == lane.song && player.view.times == lane.times)
            else {
                continue;
            };
            let Some(tick) = player.view.tick(clip.from + beat - clip.at) else {
                continue;
            };
            let part = match lane.stem {
                Stem::Voice => VOICE,
                Stem::Drums => DRUMS,
                Stem::Bass => BASS,
                Stem::Rest | Stem::Full => REST,
            };
            let (low, high) = (tracks[n].low.value(beat), tracks[n].high.value(beat));
            let passes = |band: usize| (low..high).contains(&BANDS[band]);
            let gain = 10f32.powf(gain / 10.0);
            let whole: f32 = tick.band[part].iter().sum::<f32>().max(1e-9);
            let kept: f32 = (0..4)
                .filter(|band| passes(*band))
                .map(|band| tick.band[part][band])
                .sum();
            let power = tick.loud[part] * gain * kept / whole;
            all += power;
            with_guests[bar][lane.song] += power;
            if !lane.guest {
                parts[bar][lane.song] += power;
                roles[bar][lane.song][part] += power;
            }
            if passes(0) && part != VOICE && part != DRUMS {
                deep[lane.song] += tick.band[part][0] * gain;
            }
            let presence = if passes(2) {
                tick.band[part][2] * gain
            } else {
                0.0
            };
            let shift = plan.songs[lane.song].pitch.round() as i32 + lane.tune as i32;
            if lane.lead {
                voice += presence;
                let own = [0, 0, 1, 2][part];
                let own = turned(&tick.notes[own], shift);
                notes
                    .iter_mut()
                    .zip(own)
                    .for_each(|(sum, x)| *sum += x * gain.sqrt());
            } else if part != DRUMS && !lane.guest {
                under += presence;
                let own = turned(&tick.notes[part - 1], shift);
                let size = own.iter().sum::<f32>().max(1e-9);
                let share = if part == BASS { 0.35 } else { 1.0 };
                chords
                    .iter_mut()
                    .zip(own)
                    .for_each(|(sum, x)| *sum += x / size * share);
            } else {
                under += 0.5 * presence;
            }
            // Drums that are only played a little slower are fine.
            if clip.way == Way::Tied && part != DRUMS {
                heard += power;
                let sings = lane.stem == Stem::Voice;
                let off = (60.0 / pulse.length(beat) / player.bpm).ln() as f32;
                stretched += power * (strain(off, sings) + 1.5 * shift_cost(shift, sings));
            }
        }
        loud.push(all);
        let most = deep.iter().copied().fold(0.0, f32::max);
        if most > 0.05 * all && deep.iter().filter(|x| **x > 0.25 * most).count() > 1 {
            mud += 1.0 / halves as f32;
        }
        let size: f32 = notes.iter().sum();
        if voice > 1e-7 && size > 0.0 && chords.iter().any(|x| *x > 0.0) {
            let rub = clash(&notes, &chords);
            let beat = &mut beats[half / 2];
            beat.0 = (beat.0 * beat.1 + rub * size) / (beat.1 + size);
            beat.1 += size;
            sung += 1.0;
            hidden += f32::from(u8::from(voice < under * 0.4));
        }
    }

    let sum: f32 = beats.iter().map(|beat| beat.1).sum();
    let rub = beats.iter().map(|beat| beat.0 * beat.1).sum::<f32>() / sum.max(1e-6);
    let sour = beats
        .iter()
        .filter(|beat| beat.0 > SOUR)
        .map(|beat| beat.1)
        .sum::<f32>()
        / sum.max(1e-6);
    let strain = stretched / heard;

    let mean = |from: f64, to: f64| {
        let range = (from.max(0.0) * 2.0) as usize..((to.max(0.0) * 2.0) as usize).min(loud.len());
        let part = loud.get(range).unwrap_or(&[]);
        db(part.iter().sum::<f32>() / part.len().max(1) as f32)
    };
    let usual = mean(0.0, end);
    // Moments in which hardly anything happens, apart from the breath before a drop.
    let holes = (8 * EDGES.0..halves.saturating_sub(8 * EDGES.1))
        .filter(|half| {
            let around = &loud[half - 2..half + 3];
            db(around.iter().sum::<f32>() / 5.0) < usual - 15.0
        })
        .count() as f32
        / halves.max(1) as f32;
    let mut weak = 0.0;
    let mut same = 0.0;
    for pair in plan.sections.windows(2) {
        let at = pulse.beat(pair[1].from);
        if pair[1].kind == Kind::Drop {
            let jump = mean(at, at + 8.0) - mean(at - 10.0, at - 2.0);
            weak += (2.5 - jump).clamp(0.0, 5.0);
        }
        let cast = |n: usize| (&pair[n].voices, pair[n].drums, pair[n].music, pair[n].kind);
        same += f32::from(u8::from(cast(0) == cast(1)));
    }
    let hits = plan
        .sections
        .iter()
        .filter(|s| s.kind == Kind::Drop)
        .count()
        .max(1) as f32;
    let mut bars = [0.0f32; MOST_SONGS];
    let mut mixed = 0.0;
    let inner = parts.len().saturating_sub(EDGES.0 + EDGES.1).max(1) as f32;
    for (n, bar) in parts.iter().enumerate() {
        let all: f32 = bar.iter().sum();
        let there = bar.map(|part| part > NOTICED * all);
        for (bars, there) in bars.iter_mut().zip(there) {
            *bars += f32::from(u8::from(there)) / parts.len() as f32;
        }
        let is_edge = n < EDGES.0 || n + EDGES.1 >= parts.len();
        if !is_edge && there.iter().filter(|x| **x).count() > 1 {
            mixed += 1.0 / inner;
        }
    }
    // A song that is hardly there might as well not have been chosen.
    let fair = 0.6 / plan.songs.len() as f32;
    let least = bars[..plan.songs.len()]
        .iter()
        .fold(1.0f32, |least, bars| least.min(bars / fair));
    let missing = (plan.songs.len() - plan.used.len()) as f32;
    let count = parts.len();
    let songs = |bar: usize| {
        let all: f32 = parts[bar].iter().sum();
        parts[bar].iter().filter(|x| **x > NOTICED * all).count()
    };
    let is_edge = |bar: usize| bar < EDGES.0 || bar + EDGES.1 >= count;
    let lonely: Vec<(usize, usize)> = runs(count, |bar| !is_edge(bar) && songs(bar) < 2)
        .into_iter()
        .filter(|run| run.1 - run.0 > ALONE)
        .collect();
    // Nobody should be away for so long that they are forgotten.
    let away = |song: usize| {
        let is_away = |bar: usize| {
            let all: f32 = with_guests[bar].iter().sum();
            with_guests[bar][song] <= NOTICED * all
        };
        let longest = runs(count, is_away).into_iter().map(|run| run.1 - run.0);
        longest.max().unwrap_or(0) as f32 / count as f32
    };
    let away = plan.used.iter().map(|song| away(*song)).fold(0.0, f32::max);
    // Which parts of which song there are, one bit for each.
    let texture: Vec<u32> = roles
        .iter()
        .map(|songs| {
            let all: f32 = songs.iter().flatten().sum();
            let bits = songs.iter().flatten().enumerate();
            bits.filter(|(_, x)| **x > 0.02 * all)
                .map(|(n, _)| 1u32 << n)
                .sum::<u32>()
        })
        .collect();
    // Bars in which nothing has changed for long, and in which almost everything is of one song.
    let over = |runs: Vec<(usize, usize)>, most: usize| {
        let bars = runs.iter().map(|run| (run.1 - run.0).saturating_sub(most));
        bars.sum::<usize>() as f32 / count as f32
    };
    let same_bar = |bar: usize| bar > 0 && texture[bar] == texture[bar - 1];
    let dull = over(runs(count, same_bar), 15);
    let lopsided = (0..plan.songs.len())
        .map(|song| {
            let is_his = |bar: usize| {
                let own = ((texture[bar] >> (4 * song)) & 15).count_ones();
                !is_edge(bar) && own >= 3 && own * 4 >= texture[bar].count_ones() * 3
            };
            over(runs(count, is_his), ALONE)
        })
        .sum::<f32>();
    let changes = (1..count).filter(|bar| !same_bar(*bar)).count() as f32 / count as f32;
    let score = -0.8 * (rub - 0.52).max(0.0)
        - 0.6 * sour
        - 0.15 * hidden / sung.max(1.0)
        - 1.2 * holes
        - 0.18 * strain
        - 0.015 * weak / hits
        - 0.02 * same
        + if together { 0.7 } else { 0.4 } * mixed
        + 0.2 * least
        - 0.15 * missing
        - if together { lopsided } else { 0.0 }
        - 0.3 * dull
        - 0.3 * mud
        - 0.3 * (away - 0.4).max(0.0)
        + 0.15 * changes.min(0.35);
    Heard {
        score,
        clash: rub,
        strain,
        mixed,
        lonely: lonely
            .into_iter()
            .map(|(from, to)| (from as f64 * 4.0, to as f64 * 4.0))
            .collect(),
        beats,
    }
}
