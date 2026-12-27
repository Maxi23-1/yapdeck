//! Makes the sound of a plan. Every lane goes to disk on its own, and the mix is their sum.

use crate::{
    effects,
    even::{even, gain_at},
    master::{Glue, Level, Meter},
    plan::{Kind, Plan, Stem},
    tape::lay,
    tone::{Envelope, Music, Voice},
    view::View,
    Error, Frame, Source, LANE_THREADS, RATE,
};
use std::{
    collections::HashMap,
    io,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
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
}

pub struct Rendered {
    pub name: String,
    pub mix: Arc<Pcm>,
    pub tracks: Vec<Track>,
    /// What the sum of all tracks has to be multiplied with to be as loud as the mix.
    pub gain: f32,
    /// Decibels by which every section was turned up or down on top of that.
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

/// Loudness of the room around the voice, in decibels.
fn space(plan: &Plan) -> impl Fn(f64) -> f32 + Sync + '_ {
    let beat = plan.beat();
    move |at| {
        let time = at * beat;
        let section = plan.sections.iter().find(|section| time < section.to);
        match section.map(|section| section.kind) {
            Some(Kind::Break | Kind::Tease | Kind::Outro) => -9.0,
            Some(Kind::Drop | Kind::Final) => -16.0,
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
    let [a, b] = plan.used.map(|n| sources.get(n));
    let (Some(a), Some(b)) = (a, b) else {
        return Err(Error::TooFew);
    };
    let pair = [a, b];
    if !progress(0.0) {
        return Err(Error::Cancelled);
    }
    let mut views = Vec::new();
    for (source, change) in pair.iter().zip(&plan.songs) {
        let details = source.details().ok_or(Error::Cancelled)?;
        if details.beats.len() < 4 {
            return Err(Error::NoBeat(views.len()));
        }
        views.push(View::new(&source.song, details, change.times));
    }
    let frames = (plan.duration * f64::from(RATE)).round() as i64;
    let beat = plan.beat();

    let whole = |n: usize| {
        let lane = &plan.lanes[n];
        lane.lead || lane.stem == Stem::Drums || lane.stem == Stem::Full
    };
    let (first, second): (Vec<usize>, Vec<usize>) = (0..plan.lanes.len()).partition(|n| whole(*n));
    let space = space(plan);
    let done = AtomicUsize::new(0);
    let total = plan.lanes.len() * frames as usize;
    let stop = AtomicBool::new(false);

    let lane = |n: usize, voice: &[f32], kick: &[f32]| -> io::Result<Heard> {
        let lane = &plan.lanes[n];
        let source = pair[lane.song];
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
            plan.songs[lane.song].pitch
        };
        let mut heard = Heard::Nothing;
        store.write(&track_name(name, Some(n)), |writer| {
            let mut singer = lane.lead.then(|| Voice::new(lane, beat, &space));
            let mut band = Music::new(lane, beat, voice, kick, lane.stem == Stem::Bass);
            let complete = lay(pcm, &views[lane.song], lane, pitch, beat, frames, |audio| {
                match &mut singer {
                    Some(singer) => singer.process(audio),
                    None => band.process(audio),
                }
                writer.push(audio)?;
                done.fetch_add(audio.len(), Relaxed);
                Ok(!stop.load(Relaxed))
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
        Ok(heard)
    };

    // The voices come first, because everything else has to know when they sing.
    let mut voice = Envelope::default();
    let mut drums = Envelope::default();
    let (mut around, mut kicks) = (Vec::new(), Vec::new());
    for batch in [first, second] {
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
                                stop.store(true, Relaxed);
                            }
                            results
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .push(result);
                        }
                    })
                })
                .collect();
            while threads.iter().any(|thread| !thread.is_finished()) {
                if !progress(0.85 * done.load(Relaxed) as f32 / total as f32) {
                    stop.store(true, Relaxed);
                }
                thread::sleep(Duration::from_millis(30));
            }
        });
        for heard in results.into_inner().unwrap_or_else(PoisonError::into_inner) {
            match heard? {
                Heard::Voice(heard) => voice.add(&heard),
                Heard::Drums(heard) => drums.add(&heard),
                Heard::Nothing => {}
            }
        }
        if stop.load(Relaxed) {
            return Err(Error::Cancelled);
        }
        around = voice.follow(-38.0, -21.0, 0.02, 0.22);
        kicks = kick_path(plan, &drums);
    }

    let mut tracks: Vec<Track> = (0..plan.lanes.len())
        .filter_map(|n| {
            let name = track_name(name, Some(n));
            Some(Track {
                lane: Some(n),
                pcm: store.get(&name)?,
                name,
            })
        })
        .collect();
    let voices: HashMap<usize, Arc<Pcm>> = tracks
        .iter()
        .filter_map(|track| {
            let lane = &plan.lanes[track.lane?];
            (lane.lead || lane.stem == Stem::Full).then(|| (lane.song, track.pcm.clone()))
        })
        .collect();
    let sounds = effects::make(plan, pair, &voices);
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
            }
            Ok(())
        })?;
        tracks.push(Track {
            lane: None,
            pcm,
            name,
        });
    }

    // Once to measure, and once more to write it at the right level.
    let mut meter = Meter::new();
    let kept = sum(&tracks, frames, |audio, _| {
        meter.push(audio);
        Ok(progress(0.86))
    })?;
    if !kept {
        return Err(Error::Cancelled);
    }
    let moves = even(&plan.sections, |from, to| meter.between(from, to));
    let gains = meter.shape(|time| gain_at(&plan.sections, &moves, time));
    let level: Level = meter
        .level(if plan.loud { -10.0 } else { -14.0 })
        .shaped(&gains);
    let mut after = Meter::new();
    let mut kept = true;
    let mix = store.write(name, |writer| {
        kept = sum(&tracks, frames, |audio, from| {
            level.apply(audio, from);
            after.push(audio);
            writer.push(audio)?;
            Ok(progress(0.93 + 0.07 * from as f32 / frames as f32))
        })?;
        if kept {
            Ok(())
        } else {
            Err(io::ErrorKind::Interrupted.into())
        }
    });
    if !kept {
        return Err(Error::Cancelled);
    }
    let (loudness, peak) = after.result();
    progress(1.0);
    Ok(Rendered {
        name: name.to_owned(),
        mix: mix?,
        tracks,
        gain: level.gain,
        moves,
        loudness,
        peak,
        limited: level.most,
    })
}

const BLOCK: usize = 9600;

/// Runs through the sum of all tracks, already held together, block by block.
fn sum(
    tracks: &[Track],
    frames: i64,
    mut each: impl FnMut(&mut [Frame], usize) -> io::Result<bool>,
) -> io::Result<bool> {
    let mut glue = Glue::new();
    let mut block = vec![[0.0; 2]; BLOCK];
    let mut part = vec![[0.0; 2]; BLOCK];
    for from in (0..frames).step_by(BLOCK) {
        let count = BLOCK.min((frames - from) as usize);
        block.fill([0.0; 2]);
        for track in tracks {
            track.pcm.read(from, &mut part);
            for (sum, frame) in block.iter_mut().zip(&part) {
                sum[0] += frame[0];
                sum[1] += frame[1];
            }
        }
        glue.process(&mut block[..count]);
        if !each(&mut block[..count], from as usize)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// When a kick needs room in the bass, which is only where they come from different songs.
fn kick_path(plan: &Plan, drums: &Envelope) -> Vec<f32> {
    if plan.pump.is_empty() {
        return Vec::new();
    }
    let mut path = drums.follow(-30.0, -18.0, 0.003, 0.08);
    let beats = crate::tone::STEP as f64 / f64::from(RATE) / plan.beat();
    for (n, value) in path.iter_mut().enumerate() {
        let at = n as f64 * beats;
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
