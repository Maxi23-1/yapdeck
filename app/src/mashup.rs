//! A few songs become one. Whoever asked for it may leave: it is made here, and what was made stays
//! until something else is made or nobody wants it any more. Only what the user keeps is kept.

use crate::{
    app::{self, App},
    dj::DjSong,
    drafts::DraftInfo,
    error::{AppError, Result},
    store,
    util::{lock, new_id, Id},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::*},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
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
/// Songs that one mashup can be made of.
const MOST: usize = 4;
/// How long a mashup is if nobody says otherwise, in seconds.
const USUAL: f64 = 170.0;
/// The window hears about progress this often.
const NEWS: Duration = Duration::from_millis(150);

/// What a mashup should be like.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wish {
    seed: u64,
    chaos: Option<f32>,
    lead: Option<usize>,
    seconds: Option<f32>,
}

/// Where it was asked for, and is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    #[default]
    Dj,
    Studio,
}

#[derive(Clone, Debug, Serialize)]
pub struct MashupPart {
    kind: Kind,
    from: f64,
    to: f64,
    voices: Vec<usize>,
    music: Option<usize>,
    drums: Option<usize>,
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
    place: Place,
    songs: Vec<Id>,
    duration: f64,
    bpm: f64,
    verdict: f32,
    notes: Vec<Note>,
    parts: Vec<MashupPart>,
    wish: Wish,
}

/// How far the next one is.
#[derive(Clone, Debug, Serialize)]
pub struct Making {
    place: Place,
    songs: Vec<Id>,
    wish: Wish,
    step: Step,
    /// Of all steps together, 0 to 1.
    progress: f32,
    /// Seconds.
    left: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MashupState {
    making: Option<Making>,
    made: Option<Mashup>,
    /// Why the last one did not work out, as the kind of an [`AppError`].
    failed: Option<&'static str>,
}

/// Words for the names in the sound editor, in the language of the user.
#[derive(Debug, Deserialize)]
pub struct Names {
    title: String,
    /// Voice, drums, bass, the rest, the whole song, and effects.
    parts: [String; 6],
    kinds: HashMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Listen,
    Split,
    Study,
    Plan,
    Render,
}

/// Seconds that this computer needs for each second of a song, and for a plan as a whole. Begins
/// with a guess and gets better with every mashup.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Speeds {
    listen: f64,
    split: f64,
    study: f64,
    plan: f64,
    render: f64,
}

impl Default for Speeds {
    fn default() -> Self {
        Self {
            listen: 0.03,
            split: 0.12,
            study: 0.015,
            plan: 3.0,
            render: 0.08,
        }
    }
}

impl Speeds {
    fn of(&mut self, step: Step) -> &mut f64 {
        match step {
            Step::Listen => &mut self.listen,
            Step::Split => &mut self.split,
            Step::Study => &mut self.study,
            Step::Plan => &mut self.plan,
            Step::Render => &mut self.render,
        }
    }

    fn learn(&mut self, step: Step, measured: f64) {
        if measured.is_finite() && measured > 0.0 {
            let known = self.of(step);
            // One slow moment should not count for too much.
            *known = *known * 0.4 + measured.clamp(*known * 0.1, *known * 10.0) * 0.6;
        }
    }
}

/// One thing after another that has to be done.
#[derive(Clone, Copy, Debug)]
struct Stage {
    step: Step,
    /// Place of the song, where it is about only one.
    song: Option<usize>,
    /// Seconds of audio, 1 for a plan, or 0 if it was done before.
    work: f64,
}

/// Knows how long everything will take, better and better.
#[derive(Clone, Debug)]
struct Clock {
    stages: Vec<Stage>,
    speeds: Speeds,
    at: usize,
    /// Of this stage, 0 to 1.
    done: f64,
    since: Instant,
    /// Seconds that earlier stages took.
    before: f64,
    /// The highest progress that was told, as it never goes back.
    told: f64,
}

impl Clock {
    fn new(stages: Vec<Stage>, speeds: Speeds) -> Self {
        Self {
            stages,
            speeds,
            at: 0,
            done: 0.0,
            since: Instant::now(),
            before: 0.0,
            told: 0.0,
        }
    }

    fn step(&self) -> Step {
        self.stages
            .get(self.at)
            .map_or(Step::Render, |now| now.step)
    }

    /// Whether another stage began.
    fn go(&mut self, stage: usize, done: f64) -> bool {
        let is_new = stage != self.at;
        if is_new {
            let spent = self.since.elapsed().as_secs_f64();
            if let Some(past) = self.stages.get(self.at).filter(|past| past.work > 0.0) {
                self.speeds.learn(past.step, spent / past.work);
            }
            self.before += spent;
            (self.at, self.since) = (stage, Instant::now());
        }
        self.done = done.clamp(0.0, 1.0);
        is_new
    }

    fn cost(&self, stage: &Stage) -> f64 {
        let mut speeds = self.speeds;
        stage.work * *speeds.of(stage.step)
    }

    /// Seconds.
    fn left(&self, spent: f64) -> f64 {
        let Some(now) = self.stages.get(self.at) else {
            return 0.0;
        };
        let guess = (self.cost(now) * (1.0 - self.done)).max(0.0);
        // The further it is, the more its own pace counts.
        let seen = if self.done > 0.02 {
            spent / self.done * (1.0 - self.done)
        } else {
            guess
        };
        let trust = self.done.sqrt();
        let later = self.stages[self.at + 1..].iter();
        guess * (1.0 - trust) + seen * trust + later.map(|stage| self.cost(stage)).sum::<f64>()
    }

    /// Progress of everything, and the seconds left.
    fn tell(&mut self) -> (f64, f64) {
        let spent = self.since.elapsed().as_secs_f64();
        let left = self.left(spent);
        let past = self.before + spent;
        let progress = past / (past + left).max(0.001);
        self.told = self.told.max(progress.min(1.0));
        (self.told, left)
    }
}

struct Job {
    place: Place,
    songs: Vec<Id>,
    wish: Wish,
    clock: Clock,
    told: Instant,
    /// Calls it off. Also tells one job from another.
    off: Arc<AtomicBool>,
}

struct Made {
    about: Mashup,
    plan: Plan,
    rendered: Rendered,
}

#[derive(Default)]
struct Now {
    job: Option<Job>,
    made: Option<Arc<Made>>,
    failed: Option<&'static str>,
}

#[derive(Default)]
pub struct Lab {
    /// Held while something is made, so there is only one at a time.
    bench: Mutex<Bench>,
    now: Mutex<Now>,
    speeds: Mutex<Option<Speeds>>,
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

fn cancelled() -> AppError {
    AppError::other(Error::Cancelled)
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
    // Making it

    /// Begins to make one, instead of whatever is being made. The window hears how it goes.
    pub fn dj_mashup(&self, songs: Vec<Id>, wish: Wish, split: bool, place: Place) -> Result<()> {
        let different: HashSet<&Id> = songs.iter().collect();
        if different.len() != songs.len() || !(2..=MOST).contains(&songs.len()) {
            return Err(AppError::other(Error::TooFew));
        }
        let stages = self.mashup_stages(&songs, split, wish.seconds)?;
        self.call_off();
        let off = Arc::new(AtomicBool::new(false));
        {
            let mut now = lock(&self.lab.now);
            now.failed = None;
            now.job = Some(Job {
                place,
                songs: songs.clone(),
                wish: wish.clone(),
                clock: Clock::new(stages, self.mashup_speeds()),
                told: Instant::now(),
                off: off.clone(),
            });
        }
        self.announce_mashup();
        let handle = self.handle.clone();
        thread::spawn(move || {
            app::with(&handle, |app| {
                app.work_on_mashup(songs, wish, split, place, &off)
            });
        });
        Ok(())
    }

    /// About how many seconds it would take.
    pub fn dj_mashup_time(&self, songs: &[Id], split: bool, seconds: Option<f32>) -> Result<f64> {
        let stages = self.mashup_stages(songs, split, seconds)?;
        Ok(Clock::new(stages, self.mashup_speeds()).left(0.0))
    }

    pub fn dj_mashup_state(&self) -> MashupState {
        let mut now = lock(&self.lab.now);
        MashupState {
            making: now.job.as_mut().map(|job| {
                let (progress, left) = job.clock.tell();
                Making {
                    place: job.place,
                    songs: job.songs.clone(),
                    wish: job.wish.clone(),
                    step: job.clock.step(),
                    progress: progress as f32,
                    left,
                }
            }),
            made: now.made.as_ref().map(|made| made.about.clone()),
            failed: now.failed,
        }
    }

    /// What was made before stays.
    pub fn cancel_mashup(&self) {
        if self.call_off() {
            self.announce_mashup();
        }
    }

    /// Stops it, whether it is being made or plays, and deletes it. What the user kept of it is a
    /// copy.
    pub fn forget_mashup(&self) {
        self.call_off();
        self.stop_mashup();
        {
            let mut now = lock(&self.lab.now);
            (now.made, now.failed) = (None, None);
        }
        self.sweep_mashups();
        self.announce_mashup();
    }

    /// Songs are gone, and so is what was made of them.
    pub fn forget_mashups_of(&self, songs: &[Id]) {
        let is_of = |used: &[Id]| used.iter().any(|id| songs.contains(id));
        let concerns = {
            let now = lock(&self.lab.now);
            now.job.as_ref().is_some_and(|job| is_of(&job.songs))
                || now
                    .made
                    .as_ref()
                    .is_some_and(|made| is_of(&made.about.songs))
        };
        if concerns {
            self.forget_mashup();
        }
        // If somebody works there, they look themselves once they are done.
        if let Ok(mut bench) = self.lab.bench.try_lock() {
            bench.sources.retain(|source| !songs.contains(&source.id));
        }
    }

    /// False if nothing was being made.
    fn call_off(&self) -> bool {
        let Some(job) = lock(&self.lab.now).job.take() else {
            return false;
        };
        job.off.store(true, Release);
        let stage = job.clock.stages.get(job.clock.at);
        if let Some(stage) = stage.filter(|stage| stage.step == Step::Split) {
            if let Some(id) = stage.song.and_then(|song| job.songs.get(song)) {
                self.cancel_split(id);
            }
        }
        true
    }

    fn speeds_file(&self) -> PathBuf {
        self.paths.root.join("dj").join("speeds.json")
    }

    fn mashup_speeds(&self) -> Speeds {
        let mut speeds = lock(&self.lab.speeds);
        *speeds.get_or_insert_with(|| store::load(&self.speeds_file()))
    }

    /// Everything that has to be done, in the order of [`Self::make_mashup`].
    fn mashup_stages(&self, songs: &[Id], split: bool, seconds: Option<f32>) -> Result<Vec<Stage>> {
        let store = self.dj_store()?;
        let studied: Vec<Id> = match self.lab.bench.try_lock() {
            Ok(bench) => bench.sources.iter().map(|song| song.id.clone()).collect(),
            Err(_) => Vec::new(),
        };
        let known = songs.iter().map(|id| self.dj_song(id));
        let known = known.collect::<Result<Vec<_>>>()?;
        let each = |step: Step, is_needed: &dyn Fn(&DjSong) -> bool| {
            let stage = |(at, song): (usize, &DjSong)| Stage {
                step,
                song: Some(at),
                work: if is_needed(song) { song.duration } else { 0.0 },
            };
            known.iter().enumerate().map(stage).collect::<Vec<_>>()
        };
        let mut stages = each(Step::Listen, &|song| {
            song.heard != yapdeck_beat::VERSION || !store.has(&song.id)
        });
        stages.extend(each(Step::Split, &|song| {
            split && !store.has_parts(&song.id)
        }));
        stages.extend(each(Step::Study, &|song| !studied.contains(&song.id)));
        let whole = |step, work| Stage {
            step,
            song: None,
            work,
        };
        stages.push(whole(Step::Plan, 1.0));
        let seconds = seconds.map_or(USUAL, f64::from);
        stages.push(whole(Step::Render, seconds));
        Ok(stages)
    }

    /// Tells the window how it goes. False if it was called off.
    fn mashup_moves(&self, off: &Arc<AtomicBool>, stage: usize, done: f32) -> bool {
        let tell = {
            let mut now = lock(&self.lab.now);
            let job = now.job.as_mut();
            job.filter(|job| Arc::ptr_eq(&job.off, off))
                .is_some_and(|job| {
                    let is_new = job.clock.go(stage, f64::from(done));
                    let tell = is_new || job.told.elapsed() >= NEWS;
                    if tell {
                        job.told = Instant::now();
                    }
                    tell
                })
        };
        if tell {
            self.announce_mashup();
        }
        !off.load(Acquire)
    }

    fn work_on_mashup(
        &self,
        songs: Vec<Id>,
        wish: Wish,
        split: bool,
        place: Place,
        off: &Arc<AtomicBool>,
    ) {
        // One that was called off may need a moment to notice.
        let mut bench = lock(&self.lab.bench);
        let result = if off.load(Acquire) {
            Err(cancelled())
        } else {
            self.make_mashup(&mut bench, songs, wish, split, place, off)
        };
        bench
            .sources
            .retain(|source| self.dj_song(&source.id).is_ok());
        drop(bench);

        let is_wanted = {
            let mut now = lock(&self.lab.now);
            let job = now.job.take_if(|job| Arc::ptr_eq(&job.off, off));
            if let Some(job) = &job {
                match result {
                    Ok(made) => {
                        now.made = Some(Arc::new(made));
                        *lock(&self.lab.speeds) = Some(job.clock.speeds);
                        let _ = store::save(&self.speeds_file(), &job.clock.speeds);
                    }
                    Err(error) => {
                        eprintln!("mashup: {error:?}");
                        now.failed = Some(error.kind);
                    }
                }
            }
            job.is_some()
        };
        if is_wanted {
            // What plays now may be the one before, which is gone.
            if lock(&self.lab.now).failed.is_none() {
                self.stop_mashup();
            }
            self.announce_mashup();
        }
        self.sweep_mashups();
        self.make_room();
    }

    fn make_mashup(
        &self,
        bench: &mut Bench,
        songs: Vec<Id>,
        wish: Wish,
        split: bool,
        place: Place,
        off: &Arc<AtomicBool>,
    ) -> Result<Made> {
        let count = songs.len();
        let tell = |stage: usize, done: f32| self.mashup_moves(off, stage, done);
        let store = self.dj_store()?;
        let mut known = Vec::new();
        for (at, id) in songs.iter().enumerate() {
            if !tell(at, 0.0) {
                return Err(cancelled());
            }
            known.push(self.learn(id)?);
        }
        let mut sources = Vec::new();
        for (at, (id, (pcm, song))) in songs.iter().zip(known).enumerate() {
            if !tell(count + at, 0.0) {
                return Err(cancelled());
            }
            let mut parts = store.parts(id);
            if parts.is_none() && split {
                let progress = |done: f32| {
                    if !tell(count + at, done) {
                        self.cancel_split(id);
                    }
                };
                parts = Some(self.split_song(id, progress)?.ok_or_else(cancelled)?);
            }
            let same = |old: &Source| {
                old.id == *id
                    && Arc::ptr_eq(&old.pcm, &pcm)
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
            let go_on = |done: f32| tell(2 * count + at, done);
            source.study(&go_on).ok_or_else(cancelled)?;
        }
        let is_new = !bench.seeds.contains(&wish.seed);
        let wanted = yapdeck_mashup::Wish {
            seed: wish.seed,
            chaos: wish.chaos.unwrap_or(0.5).clamp(0.0, 1.0),
            first_voice: wish.lead.filter(|who| *who < count),
            seconds: wish.seconds,
            avoid: if is_new {
                bench.seeds.clone()
            } else {
                Vec::new()
            },
            ..Default::default()
        };
        let plan = plan(&bench.sources, &wanted, |done| tell(3 * count, done));
        let plan = plan.map_err(cannot)?;

        let id = new_id();
        let name = format!("{PREFIX}{id}");
        let progress = |done| tell(3 * count + 1, done);
        let rendered = render(&bench.sources, &plan, store, &name, progress).map_err(cannot)?;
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
            voices: section.voice.into_iter().collect(),
            music: section.music,
            drums: section.drums,
        };
        let reasons = plan.reasons.iter().map(|reason| Note::Reason(*reason));
        let warnings = plan.warnings.iter().map(|warning| Note::Warning(*warning));
        let about = Mashup {
            id,
            place,
            songs,
            duration: plan.duration,
            bpm: plan.bpm,
            verdict: plan.verdict,
            notes: reasons.chain(warnings).collect(),
            parts: plan.sections.iter().map(part).collect(),
            wish,
        };
        Ok(Made {
            about,
            plan,
            rendered,
        })
    }

    /// Deletes the recordings of all mashups but the last one. Nobody may be making one.
    fn sweep_mashups(&self) {
        let Ok(store) = self.dj_store() else { return };
        // Whoever makes one now does this afterwards.
        let Ok(_bench) = self.lab.bench.try_lock() else {
            return;
        };
        let made = lock(&self.lab.now).made.clone();
        let keep = made.as_ref().map(|made| made.rendered.name.as_str());
        store.forget_all(|name| {
            name.starts_with(PREFIX) && !keep.is_some_and(|keep| name.starts_with(keep))
        });
    }

    fn last_mashup(&self) -> Result<Arc<Made>> {
        let made = lock(&self.lab.now).made.clone();
        made.ok_or_else(AppError::not_found)
    }

    // What becomes of it

    fn stop_mashup(&self) {
        self.stop_sound(MASHUP);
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

    /// It as a project for the sound editor, with a track for each part of each song, and the
    /// recordings that it is made of by their names.
    pub fn mashup_tracks(&self, names: Names) -> Result<(Project, HashMap<String, Arc<Pcm>>)> {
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
        Ok((project, pcms))
    }

    /// Slow: opens it in the sound editor.
    pub fn edit_mashup(&self, names: Names) -> Result<Project> {
        let (project, pcms) = self.mashup_tracks(names)?;
        self.stop_mashup();
        self.adopt_project(project, pcms)
    }

    /// Lets go of everything, for when the app closes.
    pub fn close_lab(&self) {
        self.call_off();
        self.stop_mashup();
        lock(&self.lab.now).made = None;
        self.sweep_mashups();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(step: Step, work: f64) -> Stage {
        Stage {
            step,
            song: None,
            work,
        }
    }

    #[test]
    fn the_time_left_follows_the_real_pace() {
        let speeds = Speeds::default();
        let stages = vec![stage(Step::Split, 200.0), stage(Step::Render, 100.0)];
        let mut clock = Clock::new(stages, speeds);
        let expected = 200.0 * speeds.split + 100.0 * speeds.render;
        assert!((clock.left(0.0) - expected).abs() < 1e-9);
        // Half of it took twice as long as expected in whole.
        clock.go(0, 0.5);
        let slow = clock.left(200.0 * speeds.split * 2.0);
        assert!(slow > expected && slow < 200.0 * speeds.split * 2.0 + 100.0 * speeds.render);
        clock.go(1, 1.0);
        assert!(clock.left(8.0) < 1e-6);
    }

    #[test]
    fn progress_never_goes_back() {
        let stages = vec![stage(Step::Plan, 1.0), stage(Step::Render, 100.0)];
        let mut clock = Clock::new(stages, Speeds::default());
        clock.before = 30.0;
        let (first, _) = clock.tell();
        clock.speeds.render = 100.0;
        assert_eq!(clock.tell().0, first);
    }

    #[test]
    fn what_was_done_before_teaches_nothing() {
        let stages = vec![stage(Step::Listen, 0.0), stage(Step::Render, 100.0)];
        let mut clock = Clock::new(stages, Speeds::default());
        assert!(clock.go(1, 0.0));
        assert_eq!(clock.speeds, Speeds::default());
    }
}
