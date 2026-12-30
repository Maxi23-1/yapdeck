//! Makes the sound of a plan. Every lane goes to disk on its own, and the mix is their sum.

use crate::{
    effects,
    even::{even, gain_at, place},
    master::{drive, Glue, Meter},
    plan::{Clip, Kind, Lane, Plan, Section, Stem, Way},
    pulse::Pulse,
    tape::{is_plain, lay, Playing},
    tone::{Envelope, Levels, Music, Voice},
    view::View,
    Error, Frame, Source, LANE_THREADS, RATE,
};
use std::{
    collections::HashMap,
    io,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
        Arc, Mutex, PoisonError,
    },
    thread,
    time::Duration,
};
use yapdeck_studio::{Pcm, Store};

/// One lane as a recording.
pub struct Track {
    /// Its place in [`Plan::lanes`], or nothing for the effects.
    pub lane: Option<usize>,
    pub name: String,
    pub pcm: Arc<Pcm>,
    /// Decibels by which every section of it was turned up or down, to stand where it should.
    pub moves: Vec<f32>,
}

pub struct Rendered {
    pub name: String,
    pub mix: Arc<Pcm>,
    pub tracks: Vec<Track>,
    /// What the sum of all tracks has to be multiplied with to be as loud as the mix.
    pub gain: f32,
    /// Decibels by which every section of the sum was turned up or down on top of that.
    pub moves: Vec<f32>,
    /// LUFS
    pub loudness: f32,
    /// dBTP
    pub peak: f32,
    /// The most that a peak had to be turned down, in decibels.
    pub limited: f32,
}

enum Heard {
    Voice(Envelope),
    Drums(Envelope),
    Nothing,
}

/// Seconds that a second of each kind of work took on the PC of the author. Only how they compare
/// matters.
mod cost {
    pub const PLAY: f64 = 0.005;
    pub const STRETCH: f64 = 0.008;
    pub const TUNE: f64 = 0.02;
    /// Tuning a voice without making a mouse or a giant of the singer.
    pub const TUNE_VOICE: f64 = 0.042;
    /// What a mixing engineer does to a voice where there is one, and to the music.
    pub const VOICE: f64 = 0.026;
    pub const MUSIC: f64 = 0.005;
    /// Making them, and writing them down.
    pub const EFFECTS: f64 = 0.003;
    /// Running through everything once, for each lane.
    pub const SUM: f64 = 0.0015;
    pub const MASTER: f64 = 0.0035;
}

/// What was done by all who work on some lanes, for those who wait.
struct Work {
    /// In millionths.
    done: AtomicU64,
    stop: AtomicBool,
}

impl Work {
    fn add(&self, work: f64) -> bool {
        self.done.fetch_add((work * 1e6) as u64, Relaxed);
        !self.stop.load(Relaxed)
    }
}

/// Lanes that are made by several at once, as long as there are enough of them.
struct Shift {
    /// When each one of those who work has nothing left to do.
    ends: Vec<f64>,
}

impl Shift {
    /// Whoever is free takes the next one.
    fn new(costs: impl Iterator<Item = f64>) -> Self {
        let mut ends = vec![0.0f64; LANE_THREADS];
        for cost in costs {
            ends.sort_by(f64::total_cmp);
            ends[0] += cost;
        }
        ends.sort_by(f64::total_cmp);
        Self { ends }
    }

    fn long(&self) -> f64 {
        self.ends[LANE_THREADS - 1]
    }

    /// How much time has passed once so much work is done.
    fn time(&self, mut done: f64) -> f64 {
        let mut time = 0.0;
        for (n, end) in self.ends.iter().enumerate() {
            let busy = (LANE_THREADS - n) as f64;
            let work = (end - time) * busy;
            if done < work {
                return time + done / busy;
            }
            done -= work;
            time = *end;
        }
        time
    }
}

/// How long it takes to get the sound of a clip.
fn clip_cost(clip: &Clip, lane: &Lane, plan: &Plan, pulse: &Pulse) -> f64 {
    let seconds = pulse.time(clip.at + clip.beats) - pulse.time(clip.at);
    let change = &plan.songs[lane.song];
    let pitch = change.pitch + lane.tune;
    let speed = if clip.way == Way::Tied {
        f64::from(change.speed)
    } else {
        1.0
    };
    let is_turned = matches!(clip.way, Way::Stops | Way::Back | Way::Spin);
    let each = if is_turned || is_plain(speed, lane.stem, pitch) {
        cost::PLAY
    } else if lane.stem == Stem::Drums || pitch.abs() < 0.02 {
        cost::STRETCH
    } else if lane.stem == Stem::Voice {
        cost::TUNE_VOICE
    } else {
        cost::TUNE
    };
    // What is around a clip has to be worked on too.
    (seconds + 0.2) * each
}

/// Loudness of the room around the voice, in decibels.
fn space(plan: &Plan) -> impl Fn(f64) -> f32 + Sync + '_ {
    let pulse = plan.pulse();
    move |at| {
        let time = pulse.time(at);
        let section = plan.sections.iter().find(|section| time < section.to);
        match section.map(|section| section.kind) {
            Some(Kind::Break | Kind::Tease | Kind::Outro) => -9.0,
            Some(Kind::Drop | Kind::Final) => -15.0,
            _ => -13.0,
        }
    }
}

/// The names under which the lanes are stored.
fn track_name(name: &str, lane: Option<usize>) -> String {
    match lane {
        Some(lane) => format!("{name}-{lane}"),
        None => format!("{name}-fx"),
    }
}

/// Renders everything. `name` must not have been used in `store` before, as recordings that are
/// open are never replaced. `progress` gets 0 to 1 and returns false to cancel.
pub fn render(
    sources: &[Source],
    plan: &Plan,
    store: &Store,
    name: &str,
    mut progress: impl FnMut(f32) -> bool,
) -> Result<Rendered, Error> {
    if sources.len() < plan.songs.len() {
        return Err(Error::TooFew);
    }
    if !progress(0.0) {
        return Err(Error::Cancelled);
    }
    // The songs in all the ways that they are counted in.
    let mut views: Vec<(usize, View)> = Vec::new();
    for lane in &plan.lanes {
        let is = |(song, view): &(usize, View)| *song == lane.song && view.times == lane.times;
        if !views.iter().any(is) {
            let source = &sources[lane.song];
            let details = source.details().ok_or(Error::Cancelled)?;
            if details.beats.len() < 4 {
                return Err(Error::NoBeat(lane.song));
            }
            let view = View::new(&source.song, details, lane.times, details.sings);
            views.push((lane.song, view));
        }
    }
    let view_of = |lane: &Lane| {
        let is = |x: &&(usize, View)| x.0 == lane.song && x.1.times == lane.times;
        views.iter().find(is).map(|x| &x.1)
    };
    let frames = (plan.duration * f64::from(RATE)).round() as i64;
    let pulse = plan.pulse();
    let is_voice = |lane: &Lane| lane.lead || lane.guest;

    let lane_cost = |n: usize| {
        let lane = &plan.lanes[n];
        let clips = lane.clips.iter();
        let clips = clips.map(|clip| clip_cost(clip, lane, plan, &pulse));
        let made: f64 = clips.sum();
        let clips = lane.clips.iter();
        let sung = clips.map(|clip| pulse.time(clip.at + clip.beats) - pulse.time(clip.at));
        made + if is_voice(lane) {
            sung.sum::<f64>() * cost::VOICE
        } else {
            plan.duration * cost::MUSIC
        }
    };
    let work = Work {
        done: AtomicU64::new(0),
        stop: AtomicBool::new(false),
    };

    let whole = |n: usize| {
        let lane = &plan.lanes[n];
        is_voice(lane) || lane.stem == Stem::Drums || lane.stem == Stem::Full
    };
    let (first, second): (Vec<usize>, Vec<usize>) = (0..plan.lanes.len()).partition(|n| whole(*n));
    let batches = [first, second].map(|mut batch| {
        // The longest one first, so that nobody has to wait for it in the end.
        batch.sort_by(|a, b| lane_cost(*b).total_cmp(&lane_cost(*a)));
        let shift = Shift::new(batch.iter().map(|n| lane_cost(*n)));
        (batch, shift)
    });
    let effects = plan.duration * cost::EFFECTS;
    let pass = plan.duration * cost::SUM * (plan.lanes.len() + 1) as f64;
    let master = plan.duration * cost::MASTER;
    let lanes: f64 = batches.iter().map(|(_, shift)| shift.long()).sum();
    let total = lanes + 2.0 * effects + pass + 3.0 * master;
    // What is over for good, and how to tell.
    let mut passed = 0.0;
    let mut tell = |time: f64| progress((time / total).min(1.0) as f32);
    let space = space(plan);

    let lane = |n: usize, voice: &[f32], kick: &[f32]| -> io::Result<(Heard, Levels)> {
        let lane = &plan.lanes[n];
        let source = &sources[lane.song];
        let pcm = match (&source.stems, lane.stem) {
            (Some(stems), Stem::Voice) => &stems[0],
            (Some(stems), Stem::Drums) => &stems[1],
            (Some(stems), Stem::Bass) => &stems[2],
            (Some(stems), Stem::Rest) => &stems[3],
            _ => &source.pcm,
        };
        let pitch = if lane.stem == Stem::Drums {
            0.0
        } else {
            plan.songs[lane.song].pitch + lane.tune
        };
        let view = view_of(lane).ok_or(io::ErrorKind::NotFound)?;
        let playing = Playing {
            pcm,
            view,
            stem: lane.stem,
            pitch,
            pulse: &pulse,
        };
        let mut heard = Heard::Nothing;
        let mut levels = Levels::new();
        store.write(&track_name(name, Some(n)), |writer| {
            let mut singer = is_voice(lane).then(|| Voice::new(lane, &pulse, &space));
            let mut band = Music::new(lane, &pulse, voice, kick);
            let go_on = |clip: &Clip, share: f32| {
                work.add(clip_cost(clip, lane, plan, &pulse) * f64::from(share))
            };
            let complete = lay(&playing, lane, frames, go_on, |audio| {
                let each = match singer {
                    None => cost::MUSIC,
                    Some(_) if audio.iter().any(|frame| *frame != [0.0; 2]) => cost::VOICE,
                    Some(_) => 0.0,
                };
                match &mut singer {
                    Some(singer) => singer.process(audio),
                    None => band.process(audio),
                }
                levels.push(audio);
                writer.push(audio)?;
                Ok(work.add(audio.len() as f64 / f64::from(RATE) * each))
            })?;
            heard = match singer {
                Some(singer) => Heard::Voice(singer.heard),
                None if lane.stem == Stem::Drums => Heard::Drums(band.thump),
                None => Heard::Nothing,
            };
            if complete {
                Ok(())
            } else {
                Err(io::ErrorKind::Interrupted.into())
            }
        })?;
        Ok((heard, levels))
    };

    // The voices come first, because everything else has to know when they sing.
    let mut voice = Envelope::default();
    let mut drums = Envelope::default();
    let mut levels: Vec<Levels> = plan.lanes.iter().map(|_| Levels::new()).collect();
    let (mut around, mut kicks) = (Vec::new(), Vec::new());
    for (batch, shift) in &batches {
        work.done.store(0, Relaxed);
        let next = AtomicUsize::new(0);
        let results = Mutex::new(Vec::new());
        thread::scope(|scope| {
            let threads: Vec<_> = (0..LANE_THREADS.min(batch.len()))
                .map(|_| {
                    scope.spawn(|| {
                        yapdeck_dsp::flush_denormals();
                        while let Some(n) = batch.get(next.fetch_add(1, Relaxed)) {
                            let result = lane(*n, &around, &kicks);
                            if result.is_err() {
                                work.stop.store(true, Relaxed);
                            }
                            results
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .push((*n, result));
                        }
                    })
                })
                .collect();
            while threads.iter().any(|thread| !thread.is_finished()) {
                let done = work.done.load(Relaxed) as f64 / 1e6;
                if !tell(passed + shift.time(done)) {
                    work.stop.store(true, Relaxed);
                }
                thread::sleep(Duration::from_millis(30));
            }
        });
        for (n, result) in results.into_inner().unwrap_or_else(PoisonError::into_inner) {
            let (heard, level) = result?;
            levels[n] = level;
            match heard {
                Heard::Voice(heard) => voice.add(&heard),
                Heard::Drums(heard) => drums.add(&heard),
                Heard::Nothing => {}
            }
        }
        if work.stop.load(Relaxed) {
            return Err(Error::Cancelled);
        }
        passed += shift.long();
        around = voice.follow(-38.0, -21.0, 0.02, 0.22);
        kicks = kick_path(plan, &pulse, &drums);
    }

    let all: Vec<&Lane> = plan.lanes.iter().collect();
    let mut placed = place(&plan.sections, &all, &levels).into_iter();
    let mut tracks: Vec<Track> = (0..plan.lanes.len())
        .filter_map(|n| {
            let name = track_name(name, Some(n));
            let moves = placed.next().unwrap_or_default();
            Some(Track {
                lane: Some(n),
                pcm: store.get(&name)?,
                name,
                moves,
            })
        })
        .collect();
    // A song may have several, such as one that is higher at the end.
    let mut voices: HashMap<usize, Vec<Arc<Pcm>>> = HashMap::new();
    for track in &tracks {
        let Some(lane) = track.lane.map(|n| &plan.lanes[n]) else {
            continue;
        };
        if lane.lead || lane.stem == Stem::Full {
            voices.entry(lane.song).or_default().push(track.pcm.clone());
        }
    }
    let sounds = effects::make(plan, sources, &voices, |share| {
        tell(passed + effects * f64::from(share))
    });
    let sounds = sounds.ok_or(Error::Cancelled)?;
    passed += effects;
    if !sounds.is_empty() {
        let name = track_name(name, None);
        let pcm = store.write(&name, |writer| {
            let mut block = vec![[0.0; 2]; BLOCK];
            for from in (0..frames).step_by(BLOCK) {
                block.fill([0.0; 2]);
                let count = BLOCK.min((frames - from) as usize);
                for (at, sound) in &sounds {
                    let (start, end) = (
                        (*at).max(from),
                        (at + sound.len() as i64).min(from + count as i64),
                    );
                    if start < end {
                        let part = &sound[(start - at) as usize..(end - at) as usize];
                        for (sum, frame) in block[(start - from) as usize..].iter_mut().zip(part) {
                            sum[0] += frame[0];
                            sum[1] += frame[1];
                        }
                    }
                }
                writer.push(&block[..count])?;
                if !tell(passed + effects * from as f64 / frames as f64) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
            }
            Ok(())
        })?;
        tracks.push(Track {
            lane: None,
            pcm,
            name,
            moves: Vec::new(),
        });
    }

    // The sum is short enough to be held in memory while its level is worked out.
    let mut mix: Vec<Frame> = Vec::with_capacity(frames as usize);
    let mut meter = Meter::new();
    passed += effects;
    let kept = sum(&tracks, &plan.sections, frames, |audio| {
        meter.push(audio);
        mix.extend_from_slice(audio);
        tell(passed + (pass + master) * mix.len() as f64 / frames as f64)
    });
    if !kept {
        return Err(Error::Cancelled);
    }
    let level = |from, to| meter.between(from, to);
    let moves = even(&plan.sections, plan.contrast, level);
    let gains = meter.shape(|time| gain_at(&plan.sections, &moves, time));
    let gain = meter.level(plan.loud);
    drive(&mut mix, gain, &gains);
    let mut driven = Meter::new();
    passed += pass + master;
    // How far the piece with this number is from the beginning.
    let part = |n: usize| (n * BLOCK) as f64 / frames as f64;
    for (n, audio) in mix.chunks(BLOCK).enumerate() {
        driven.push(audio);
        if !tell(passed + master * part(n)) {
            return Err(Error::Cancelled);
        }
    }
    passed += master;
    let limiter = driven.limiter();
    let mut after = Meter::new();
    let done = store.write(name, |writer| {
        for (n, audio) in mix.chunks_mut(BLOCK).enumerate() {
            limiter.apply(audio, n * BLOCK);
            after.push(audio);
            writer.push(audio)?;
            if !tell(passed + master * part(n)) {
                return Err(io::ErrorKind::Interrupted.into());
            }
        }
        Ok(())
    })?;
    let (loudness, peak) = after.result();
    progress(1.0);
    Ok(Rendered {
        name: name.to_owned(),
        mix: done,
        tracks,
        gain,
        moves,
        loudness,
        peak,
        limited: limiter.most,
    })
}

const BLOCK: usize = 9600;
/// Frames with the same gain. It moves so slowly that nobody hears the steps.
const PIECE: usize = 32;

/// Runs through the sum of all tracks, already held together, block by block. False if `each` said
/// no.
fn sum(
    tracks: &[Track],
    sections: &[Section],
    frames: i64,
    mut each: impl FnMut(&[Frame]) -> bool,
) -> bool {
    let mut glue = Glue::new();
    let mut block = vec![[0.0; 2]; BLOCK];
    let mut part = vec![[0.0; 2]; BLOCK];
    for from in (0..frames).step_by(BLOCK) {
        let count = BLOCK.min((frames - from) as usize);
        block.fill([0.0; 2]);
        for track in tracks {
            track.pcm.read(from, &mut part);
            for (n, (sum, frame)) in block.chunks_mut(PIECE).zip(part.chunks(PIECE)).enumerate() {
                let time = (from as usize + n * PIECE) as f64 / f64::from(RATE);
                let gain = gain_at(sections, &track.moves, time);
                for (sum, frame) in sum.iter_mut().zip(frame) {
                    sum[0] += frame[0] * gain;
                    sum[1] += frame[1] * gain;
                }
            }
        }
        glue.process(&mut block[..count]);
        if !each(&block[..count]) {
            return false;
        }
    }
    true
}

/// When a kick needs room in the bass, which is only where they come from different songs.
fn kick_path(plan: &Plan, pulse: &Pulse, drums: &Envelope) -> Vec<f32> {
    if plan.pump.is_empty() {
        return Vec::new();
    }
    let mut path = drums.follow(-30.0, -18.0, 0.003, 0.08);
    for (n, value) in path.iter_mut().enumerate() {
        let at = pulse.beat((n * crate::tone::STEP) as f64 / f64::from(RATE));
        if !plan
            .pump
            .iter()
            .any(|(from, to)| (*from..*to).contains(&at))
        {
            *value = 0.0;
        }
    }
    path
}
