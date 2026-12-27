//! Two songs become one. What was made stays until something else is made.

use crate::{
    app::App,
    dj::DjSong,
    drafts::DraftInfo,
    error::{AppError, Result},
    util::{lock, new_id, Id},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::*},
        Arc, Mutex,
    },
};
use yapdeck_engine::{Play, Stream, RATE};
use yapdeck_mashup::{
    plan, project, render, Error, Kind, Plan, Reason, Rendered, Source, Warning, Words,
};
use yapdeck_studio::{Pcm, Project, Tempo};

/// What playback calls it.
const MASHUP: &str = "mashup";
/// What all recordings of mashups are called at the start.
pub const PREFIX: &str = "mash-";
/// Versions whose best moments are not used again.
const REMEMBERED: usize = 4;

/// What a mashup should be like.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wish {
    seed: u64,
    chaos: f32,
    first_voice: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MashupPart {
    kind: Kind,
    from: f64,
    to: f64,
    voice: Option<usize>,
    music: Option<usize>,
}

/// Something to say about it.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(untagged)]
pub enum Note {
    Reason(Reason),
    Warning(Warning),
}

#[derive(Clone, Debug, Serialize)]
pub struct Mashup {
    id: Id,
    songs: [Id; 2],
    duration: f64,
    bpm: f64,
    verdict: f32,
    notes: Vec<Note>,
    parts: Vec<MashupPart>,
    wish: Wish,
}

/// Words for the names in the sound editor, in the language of the user.
#[derive(Debug, Deserialize)]
pub struct Names {
    title: String,
    /// Voice, drums, bass, the rest, the whole song, and effects.
    parts: [String; 6],
    kinds: HashMap<String, String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Listen,
    Split,
    Plan,
    Render,
}

struct Made {
    plan: Plan,
    rendered: Rendered,
}

#[derive(Default)]
pub struct Lab {
    /// Held while something is made, so there is only one at a time.
    bench: Mutex<Bench>,
    made: Mutex<Option<Arc<Made>>>,
    off: AtomicBool,
}

#[derive(Default)]
struct Bench {
    /// The songs of the last time. What was found out about them takes a few seconds.
    sources: Vec<Source>,
    seeds: Vec<u64>,
}

/// Plays a recording.
struct Playback {
    pcm: Arc<Pcm>,
    at: i64,
}

impl Stream for Playback {
    fn next(&mut self, out: &mut Vec<f32>) -> bool {
        let mut block = [[0.0; 2]; 1024];
        self.pcm.read(self.at, &mut block);
        self.at += block.len() as i64;
        out.extend_from_slice(block.as_flattened());
        self.at < self.pcm.frames()
    }

    fn seek(&mut self, seconds: f32) -> bool {
        self.at = (f64::from(seconds) * f64::from(RATE)) as i64;
        true
    }
}

fn cannot(error: Error) -> AppError {
    match error {
        Error::Disk(error) => error.into(),
        Error::NoBeat(_) => AppError::new("noBeat", error),
        Error::NothingFits => AppError::new("nothingFits", error),
        error => AppError::other(error),
    }
}

impl App {
    /// Takes up to a few minutes. `None` if it was cancelled.
    pub fn dj_mashup(&self, songs: [Id; 2], wish: Wish, split: bool) -> Result<Option<Mashup>> {
        let lab = &self.lab;
        let Ok(mut bench) = lab.bench.try_lock() else {
            return Err(AppError::other("another one is being made"));
        };
        lab.off.store(false, Release);
        match self.make_mashup(&mut bench, songs, wish, split) {
            Ok(made) => Ok(Some(made)),
            Err(_) if lab.off.load(Acquire) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn cancel_mashup(&self) {
        self.lab.off.store(true, Release);
    }

    fn make_mashup(
        &self,
        bench: &mut Bench,
        songs: [Id; 2],
        wish: Wish,
        split: bool,
    ) -> Result<Mashup> {
        let off = &self.lab.off;
        let cancelled = || AppError::other(Error::Cancelled);
        let tell = |step: Step, progress: f32| {
            self.announce_mashup(step, progress);
            !off.load(Acquire)
        };

        let store = self.dj_store()?;
        let mut known = Vec::new();
        for (at, id) in songs.iter().enumerate() {
            if !tell(Step::Listen, at as f32 / 2.0) {
                return Err(cancelled());
            }
            known.push(self.learn(id)?);
        }
        let mut sources = Vec::new();
        for (at, (id, (pcm, song))) in songs.iter().zip(known).enumerate() {
            let mut parts = store.parts(id);
            if parts.is_none() && split {
                let progress = |done: f32| {
                    if !tell(Step::Split, (at as f32 + done) / 2.0) {
                        self.cancel_split(id);
                    }
                };
                parts = Some(self.split_song(id, progress)?.ok_or_else(cancelled)?);
            }
            let same = |old: &Source| {
                old.id == *id
                    && old.song.beats == song.beats
                    && old.stems.is_some() == parts.is_some()
            };
            sources.push(match bench.sources.iter().position(same) {
                Some(old) => bench.sources.swap_remove(old),
                None => {
                    bench.seeds.clear();
                    let title = self.dj_song(id)?.title;
                    Source::new(id.clone(), title, song, pcm, parts)
                }
            });
        }
        bench.sources = sources;

        // Getting to know the parts takes longer than the plan itself.
        for (at, source) in bench.sources.iter().enumerate() {
            let go_on = |done: f32| tell(Step::Plan, (at as f32 + done) * 0.4);
            source.study(&go_on).ok_or_else(cancelled)?;
        }
        let is_new = !bench.seeds.contains(&wish.seed);
        let wanted = yapdeck_mashup::Wish {
            seed: wish.seed,
            chaos: wish.chaos.clamp(0.0, 1.0),
            first_voice: wish.first_voice.filter(|who| *who < 2),
            avoid: if is_new {
                bench.seeds.clone()
            } else {
                Vec::new()
            },
            ..Default::default()
        };
        let plan = plan(&bench.sources, &wanted, |done| {
            tell(Step::Plan, 0.8 + done * 0.2)
        });
        let plan = plan.map_err(cannot)?;

        let id = new_id();
        let name = format!("{PREFIX}{id}");
        let progress = |done| tell(Step::Render, done);
        let rendered = render(&bench.sources, &plan, store, &name, progress);
        let rendered = match rendered {
            Ok(rendered) => rendered,
            Err(error) => {
                self.sweep_mashups(None);
                return Err(cannot(error));
            }
        };
        if is_new {
            bench.seeds.push(wish.seed);
            if bench.seeds.len() > REMEMBERED {
                bench.seeds.remove(0);
            }
        }

        let part = |section: &yapdeck_mashup::Section| MashupPart {
            kind: section.kind,
            from: section.from,
            to: section.to,
            voice: section.voice,
            music: section.music.or(section.drums),
        };
        let reasons = plan.reasons.iter().map(|reason| Note::Reason(*reason));
        let warnings = plan.warnings.iter().map(|warning| Note::Warning(*warning));
        let mashup = Mashup {
            id,
            songs,
            duration: plan.duration,
            bpm: plan.bpm,
            verdict: plan.verdict,
            notes: reasons.chain(warnings).collect(),
            parts: plan.sections.iter().map(part).collect(),
            wish,
        };
        self.stop_sound(MASHUP);
        *lock(&self.lab.made) = Some(Arc::new(Made { plan, rendered }));
        self.sweep_mashups(Some(&name));
        self.make_room();
        Ok(mashup)
    }

    /// Deletes the recordings of all mashups but one.
    fn sweep_mashups(&self, keep: Option<&str>) {
        if let Ok(store) = self.dj_store() {
            let made = lock(&self.lab.made).clone();
            let keep = keep.or(made.as_ref().map(|made| made.rendered.name.as_str()));
            store.forget_all(|name| {
                name.starts_with(PREFIX) && !keep.is_some_and(|keep| name.starts_with(keep))
            });
        }
    }

    fn last_mashup(&self) -> Result<Arc<Made>> {
        lock(&self.lab.made).clone().ok_or_else(AppError::not_found)
    }

    pub fn play_mashup(&self, at: f64, to_others: bool) -> Result<()> {
        let pcm = self.last_mashup()?.rendered.mix.clone();
        let play = Play {
            sound: MASHUP.to_owned(),
            path: PathBuf::new(),
            gain: 1.0,
            start: at as f32,
            looping: false,
            to_monitor: true,
            to_mic: to_others && self.reaches_others(),
            duration: Some(pcm.duration() as f32),
        };
        self.play_stream(play, Box::new(Playback { pcm, at: 0 }));
        Ok(())
    }

    /// Slow: writes it to a file. What kind of file is up to its name.
    pub fn export_mashup(&self, path: &Path) -> Result<()> {
        let made = self.last_mashup()?;
        Ok(yapdeck_studio::save(&made.rendered.mix, path)?)
    }

    /// Slow: a sound that can be tried, added or edited.
    pub fn draft_mashup(&self, title: String) -> Result<DraftInfo> {
        let mix = self.last_mashup()?.rendered.mix.clone();
        Ok(self.keep_draft(self.arrival_of(&mix, title)?))
    }

    /// Slow: a song for the decks.
    pub fn keep_mashup(&self, title: String) -> Result<DjSong> {
        let mix = self.last_mashup()?.rendered.mix.clone();
        self.dj_keep(self.arrival_of(&mix, title)?)
    }

    /// Slow: opens it in the sound editor, with a track for each part of each song.
    pub fn edit_mashup(&self, names: Names) -> Result<Project> {
        let made = self.last_mashup()?;
        let kind = |kind: Kind| {
            let key = serde_json::to_value(kind).ok();
            let key = key
                .as_ref()
                .and_then(|key| key.as_str())
                .unwrap_or_default();
            names.kinds.get(key).cloned().unwrap_or_default()
        };
        let parts = names.parts.each_ref().map(String::as_str);
        let words = Words { parts, kind: &kind };
        let mut project = project(&made.plan, &made.rendered, &words);
        project.name = names.title;
        project.tempo = Some(Tempo {
            bpm: made.plan.bpm,
            start: 0.0,
        });
        let pcms = made.rendered.tracks.iter();
        let pcms = pcms
            .map(|track| (track.name.clone(), track.pcm.clone()))
            .collect();
        self.stop_sound(MASHUP);
        self.adopt_project(project, pcms)
    }

    /// Lets go of everything, for when the app closes.
    pub fn close_lab(&self) {
        self.cancel_mashup();
        self.stop_sound(MASHUP);
        lock(&self.lab.made).take();
    }
}
