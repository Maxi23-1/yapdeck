//! The project that is open in the sound editor, and the ones on disk.
//!
//! Everything about it is dropped when the window closes, so an app in the tray holds nothing of it.

use crate::{
    app::{self, App},
    audio,
    error::{AppError, Result},
    files::{extension, file_name, title_of, Arrival},
    model::{AddOptions, NoiseFilter, Sound},
    store::{self, Document},
    studio_dj::Heard,
    util::{is_safe_id, lock, new_id, Id},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    hash::{DefaultHasher, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, PoisonError},
    time::{Duration, Instant},
};
use tauri::AppHandle;
use yapdeck_engine::{work_quietly, Decoder, NoiseMode, Play};
use yapdeck_studio::{
    link_or_copy,
    tools::{self, Made, Part, Stretch},
    Clip, Format, Live, Media, Mixer, Pcm, Project, Region, Store, Track,
};

/// What playback calls the project.
pub const STUDIO: &str = "studio";
const PROJECT: &str = "project.json";
/// Copies longer than this are MP3s, in seconds.
const LONG: f64 = 40.0;
/// Bytes of decoded audio that are kept, about 45 minutes. A song is decoded again in a second.
const MOST_DECODED: u64 = 1 << 30;
/// Recordings up to this many bytes are recognised by what is in them.
const RECOGNISED: u64 = 48 << 20;
/// How often the window hears about a recording that is being decoded.
const NEWS_EVERY: Duration = Duration::from_millis(90);

#[derive(Default)]
pub struct Studio {
    open: Mutex<Option<Arc<Open>>>,
    /// The file that a copy in the editor left on the clipboard.
    copied: Mutex<Option<PathBuf>>,
}

pub struct Open {
    pub live: Arc<Live>,
    pub folder: PathBuf,
    /// What the recordings sound like.
    pub heard: Heard,
    /// Held while recordings are made for mixes and drops.
    pub making: Mutex<()>,
    work: Mutex<Work>,
    /// Some work was finished.
    done: Condvar,
}

/// What happens in the background, by the names that recordings have in the [`Store`].
#[derive(Default)]
struct Work {
    /// Recordings that the project does not list yet, because the window has just asked for them.
    added: Vec<Media>,
    busy: HashSet<String>,
    failed: HashSet<String>,
    workers: usize,
}

enum Job {
    Decode(Media),
    /// At the speed and pitch of a clip, under this name.
    Stretch(Clip, String),
}

impl Job {
    fn name(&self) -> &str {
        match self {
            Self::Decode(media) => &media.id,
            Self::Stretch(_, name) => name,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    id: Id,
    name: String,
    sound: Option<Id>,
    duration: f64,
    /// Milliseconds since 1970.
    changed: u64,
}

/// News about a recording, or about one at another speed.
#[derive(Clone, Debug, Serialize)]
pub struct MediaNews {
    pub name: String,
    pub state: MediaState,
    /// Seconds that have been decoded.
    pub duration: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaState {
    /// The start of it can be heard and drawn.
    Growing,
    Ready,
    Failed,
}

/// Where a new recording comes from.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AddMedia {
    File { path: PathBuf },
    Sound { id: Id },
    Draft { id: Id },
}

/// Works on a stretch of a recording and leaves the result in a new one.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Tool {
    /// Only voices stay.
    Voice { filter: NoiseFilter, strength: f32 },
    /// Steady noise goes. `sample` is where only the noise is heard.
    Noise {
        strength: f32,
        sample: Option<(f64, f64)>,
    },
    /// The singer goes.
    Karaoke { strength: f32 },
    /// Everything but the singer goes.
    Singer { strength: f32 },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Making {
    Beep,
    Noise,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Loudness {
    /// LUFS
    loudness: f32,
    /// Highest sample, 0 to 1.
    peak: f32,
}

/// The pulse of a recording, at its own speed.
#[derive(Clone, Debug, Serialize)]
pub struct Beats {
    bpm: f32,
    /// Moment of every beat, in seconds.
    beats: Vec<f32>,
    /// The first beat that begins a bar.
    downbeat: usize,
    key: Option<yapdeck_beat::Key>,
    /// 0 to 1
    confidence: f32,
}

/// What is on the clipboard.
#[derive(Clone, Debug, Serialize)]
pub struct Copied {
    /// It was copied in the editor, which still knows its clips.
    own: bool,
    files: Vec<PathBuf>,
}

/// Keeps recordings that a clip still shows. The rest only served to undo things.
fn drop_unused(project: &mut Project, folder: &Path) {
    let tracks = &project.tracks;
    let is_used = |id: &str| {
        let mut clips = tracks.iter().flat_map(|track| &track.clips);
        clips.any(|clip| clip.media == id)
    };
    // A part of a song is only understood together with it.
    let songs: HashSet<String> = project
        .media
        .iter()
        .filter(|media| is_used(&media.id))
        .filter_map(|media| Some(media.part.as_ref()?.song.clone()))
        .collect();
    let is_used = |id: &str| is_used(id) || songs.contains(id);
    project
        .media
        .retain(|media| is_safe_id(&media.id) && is_safe_id(&media.ext) && is_used(&media.id));
    let wanted = |name: &str| {
        name.starts_with(PROJECT) || project.media.iter().any(|media| name == media_file(media))
    };
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        if !file.file_name().to_str().is_some_and(wanted) {
            let _ = fs::remove_file(file.path());
        }
    }
}

pub fn media_file(media: &Media) -> String {
    format!("{}.{}", media.id, media.ext)
}

/// A name for a recording that only the same recording has, so that it is decoded once, however often
/// it is added and to however many projects.
fn recognise(file: &Path) -> std::io::Result<Id> {
    if fs::metadata(file)?.len() > RECOGNISED {
        return Ok(new_id());
    }
    let bytes = fs::read(file)?;
    let mut hasher = DefaultHasher::new();
    hasher.write(&bytes);
    Ok(format!("{:016x}{:x}", hasher.finish(), bytes.len()))
}

impl Open {
    fn new(project: Project, folder: PathBuf, store: Store) -> Self {
        Self {
            live: Arc::new(Live::new(project, store)),
            folder,
            heard: Heard::default(),
            making: Mutex::default(),
            work: Mutex::default(),
            done: Condvar::new(),
        }
    }

    /// What is still missing and nobody works on. Recordings come first, because everything else is
    /// made from them.
    fn waiting(&self, work: &Work) -> Vec<Job> {
        let store = &self.live.store;
        // Looked up again every time, because the user goes on working meanwhile.
        let project = self.live.project();
        let is_free = |name: &str| {
            !work.busy.contains(name) && !work.failed.contains(name) && store.get(name).is_none()
        };
        let mut names = HashSet::new();
        let mut jobs = Vec::new();
        for media in project.media.iter().chain(&work.added) {
            if names.insert(media.id.clone()) && is_free(&media.id) {
                jobs.push(Job::Decode(media.clone()));
            }
        }
        for clip in project.tracks.iter().flat_map(|track| &track.clips) {
            let name = Store::variant(&clip.media, clip.speed, clip.pitch);
            let is_new = name != clip.media && names.insert(name.clone());
            if is_new && is_free(&name) && store.get(&clip.media).is_some() {
                jobs.push(Job::Stretch(clip.clone(), name));
            }
        }
        jobs
    }

    /// Sees to it that what is missing gets made, on as many threads as there is work for. Safe to
    /// call as often as things change.
    pub fn prepare(self: &Arc<Self>, handle: &AppHandle) {
        let cores = std::thread::available_parallelism().map_or(2, usize::from);
        let most = (cores / 2).clamp(1, 4);
        let mut work = lock(&self.work);
        let wanted = self.waiting(&work).len().min(most - work.workers);
        for _ in 0..wanted {
            let (open, handle) = (self.clone(), handle.clone());
            let thread = std::thread::Builder::new().name("decoder".into());
            let started = thread.spawn(move || {
                work_quietly();
                open.work_off(&handle);
            });
            work.workers += usize::from(started.is_ok());
        }
    }

    fn work_off(self: &Arc<Self>, handle: &AppHandle) {
        loop {
            let job = {
                let mut work = lock(&self.work);
                let Some(job) = self.waiting(&work).into_iter().next() else {
                    work.workers -= 1;
                    break;
                };
                work.busy.insert(job.name().to_owned());
                job
            };
            let made = self.make(handle, &job);
            {
                let mut work = lock(&self.work);
                work.busy.remove(job.name());
                if made.is_err() {
                    work.failed.insert(job.name().to_owned());
                }
            }
            self.done.notify_all();
            match made {
                Ok(duration) => {
                    self.live.arrived();
                    tell(handle, job.name(), MediaState::Ready, duration);
                }
                Err(_) => tell(handle, job.name(), MediaState::Failed, 0.0),
            }
            // There may be work now that had to wait for this.
            self.prepare(handle);
        }
        self.live.store.tidy(MOST_DECODED);
    }

    /// Returns how many seconds there are now.
    fn make(&self, handle: &AppHandle, job: &Job) -> std::io::Result<f64> {
        let store = &self.live.store;
        let media = match job {
            Job::Decode(media) => media,
            Job::Stretch(clip, name) => {
                store.make_variant(&clip.media, clip.speed, clip.pitch)?;
                return Ok(store.get(name).map_or(0.0, |pcm| pcm.duration()));
            }
        };
        let file = self.folder.join(media_file(media));
        let mut told: Option<Instant> = None;
        let pcm = store.decode(&media.id, &file, f64::from(audio::LONGEST), |pcm| {
            if told.is_none() {
                self.live.arrived();
            }
            if told.is_none_or(|at| at.elapsed() > NEWS_EVERY) {
                told = Some(Instant::now());
                tell(handle, &media.id, MediaState::Growing, pcm.duration());
            }
        })?;
        Ok(pcm.duration())
    }

    /// Makes a recording oneself, once nobody else is at it, and keeps them from it meanwhile.
    pub fn claim<T>(
        &self,
        name: &str,
        work: impl FnOnce() -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        let is_busy = |work: &mut Work| work.busy.contains(name);
        let free = self.done.wait_while(lock(&self.work), is_busy);
        let mut free = free.unwrap_or_else(PoisonError::into_inner);
        free.busy.insert(name.to_owned());
        drop(free);
        let made = work();
        lock(&self.work).busy.remove(name);
        self.done.notify_all();
        made
    }

    /// Recordings whose files are there, and which the project will list soon.
    pub fn expect(&self, media: &[Media]) {
        lock(&self.work).added.extend_from_slice(media);
    }

    /// Waits until a recording, or everything there is work for, has been made or cannot be.
    pub fn settle(&self, only: Option<&str>) {
        let is_missing = |work: &mut Work| {
            let concerns = |name: &str| only.is_none_or(|only| only == name);
            work.workers > 0
                && (work.busy.iter().any(|name| concerns(name))
                    || self.waiting(work).iter().any(|job| concerns(job.name())))
        };
        let settled = self.done.wait_while(lock(&self.work), is_missing);
        drop(settled.unwrap_or_else(PoisonError::into_inner));
    }
}

fn tell(handle: &AppHandle, name: &str, state: MediaState, duration: f64) {
    let name = name.to_owned();
    let news = MediaNews {
        name,
        state,
        duration,
    };
    app::with(handle, |app| app.announce_media(news));
}

impl App {
    /// Decoded audio. Made again whenever it is needed.
    pub fn decoded_folder(&self) -> PathBuf {
        self.paths.decoded()
    }

    pub fn has_project(&self) -> bool {
        lock(&self.studio.open).is_some()
    }

    pub fn open_studio(&self) -> Result<Arc<Open>> {
        lock(&self.studio.open)
            .clone()
            .ok_or_else(AppError::not_found)
    }

    fn project_folder(&self, id: &str) -> Result<PathBuf> {
        if is_safe_id(id) {
            Ok(self.paths.projects().join(id))
        } else {
            Err(AppError::not_found())
        }
    }

    /// Which project to go back to.
    fn last_project_file(&self) -> PathBuf {
        self.paths.projects().join("last")
    }

    /// The open project, or the one that was open last.
    pub fn current_project(&self) -> Result<Option<Project>> {
        if let Ok(open) = self.open_studio() {
            return Ok(Some((*open.live.project()).clone()));
        }
        let Ok(id) = fs::read_to_string(self.last_project_file()) else {
            return Ok(None);
        };
        match self.open_project(id.trim()) {
            Ok(project) => Ok(Some(project)),
            Err(error) if error == AppError::not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn open_project(&self, id: &str) -> Result<Project> {
        let folder = self.project_folder(id)?;
        if !folder.join(PROJECT).exists() {
            return Err(AppError::not_found());
        }
        let mut project: Project = store::load(&folder.join(PROJECT));
        project.id = id.to_owned();
        project.tidy();
        drop_unused(&mut project, &folder);
        self.enter(project, folder)
    }

    /// An empty project, or one with a sound of the library in it. A sound that was made in the
    /// editor opens the way it was left.
    pub fn new_project(&self, sound: Option<&str>) -> Result<Project> {
        let sound = match sound {
            Some(id) => {
                let found = lock(&self.library).sound(id).cloned();
                Some(found.ok_or_else(AppError::not_found)?)
            }
            None => None,
        };
        if let Some(project) = sound.as_ref().and_then(|sound| sound.project.as_ref()) {
            match self.open_project(project) {
                Err(error) if error == AppError::not_found() => {}
                opened => return opened,
            }
        }
        let id = new_id();
        let folder = self.project_folder(&id)?;
        fs::create_dir_all(&folder)?;
        let mut project = Project {
            id,
            ..Project::default()
        };
        if let Some(sound) = sound {
            let file = self.sound_file(&sound);
            let media = Media {
                id: recognise(&file)?,
                name: sound.title.clone(),
                ext: extension(&file),
                duration: f64::from(sound.duration),
                part: None,
            };
            link_or_copy(&file, &folder.join(media_file(&media)))?;
            project.tracks.push(Track {
                id: new_id(),
                clips: vec![Clip {
                    id: new_id(),
                    name: sound.title.clone(),
                    media: media.id.clone(),
                    length: media.duration,
                    ..Clip::default()
                }],
                ..Track::default()
            });
            project.media.push(media);
            project.name = sound.title;
            project.sound = Some(sound.id);
        }
        self.enter(project, folder)
    }

    /// Slow: takes in a project that was made elsewhere, together with its recordings.
    pub fn adopt_project(
        &self,
        mut project: Project,
        pcms: HashMap<String, Arc<Pcm>>,
    ) -> Result<Project> {
        project.id = new_id();
        let folder = self.project_folder(&project.id)?;
        fs::create_dir_all(&folder)?;
        for media in &mut project.media {
            let pcm = pcms.get(&media.id).ok_or_else(AppError::not_found)?;
            media.ext = "wav".into();
            yapdeck_studio::save(pcm, &folder.join(media_file(media)))?;
        }
        store::save(&folder.join(PROJECT), &project)?;
        self.enter(project, folder)
    }

    fn enter(&self, project: Project, folder: PathBuf) -> Result<Project> {
        self.close_project();
        let store = Store::new(self.decoded_folder())?;
        for clip in project.tracks.iter().flat_map(|track| &track.clips) {
            store.touch(&clip.media);
            store.touch(&Store::variant(&clip.media, clip.speed, clip.pitch));
        }
        let open = Arc::new(Open::new(project.clone(), folder, store));
        *lock(&self.studio.open) = Some(open.clone());
        fs::write(self.last_project_file(), &project.id)?;
        open.prepare(&self.handle);
        Ok(project)
    }

    /// Takes over what the window changed.
    pub fn set_project(&self, mut project: Project) -> Result<()> {
        let open = self.open_studio()?;
        if project.id != open.live.project().id {
            // Sent just before another one was opened.
            return Ok(());
        }
        project.tidy();
        project.media.retain(|media| is_safe_id(&media.id));
        open.live.set(project);
        self.saver.mark(Document::Studio);
        open.prepare(&self.handle);
        Ok(())
    }

    pub fn save_project(&self) -> std::io::Result<()> {
        match self.open_studio() {
            Ok(open) => store::save(&open.folder.join(PROJECT), &*open.live.project()),
            Err(_) => Ok(()),
        }
    }

    /// An empty one leaves nothing behind.
    pub fn close_project(&self) {
        self.stop_sound(STUDIO);
        if let Err(error) = self.save_project() {
            self.problem("storage", error.to_string());
        }
        let Some(open) = lock(&self.studio.open).take() else {
            return;
        };
        let project = open.live.project();
        let is_empty = project.tracks.iter().all(|track| track.clips.is_empty());
        if is_empty && project.sound.is_none() {
            let _ = fs::remove_dir_all(&open.folder);
        }
    }

    pub fn list_projects(&self) -> Vec<ProjectInfo> {
        let folders = fs::read_dir(self.paths.projects());
        let mut projects: Vec<ProjectInfo> = folders
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|folder| {
                let file = folder.path().join(PROJECT);
                let changed = fs::metadata(&file).ok()?.modified().ok()?;
                let changed = changed.duration_since(std::time::UNIX_EPOCH).ok()?;
                let project: Project = store::load(&file);
                Some(ProjectInfo {
                    id: folder.file_name().into_string().ok()?,
                    duration: project.length(),
                    name: project.name,
                    sound: project.sound,
                    changed: changed.as_millis() as u64,
                })
            })
            .collect();
        projects.sort_by_key(|project| std::cmp::Reverse(project.changed));
        projects
    }

    pub fn delete_project(&self, id: &str) -> Result<()> {
        let folder = self.project_folder(id)?;
        if self.open_studio().is_ok_and(|open| open.folder == folder) {
            self.stop_sound(STUDIO);
            lock(&self.studio.open).take();
        }
        let project: Project = store::load(&folder.join(PROJECT));
        fs::remove_dir_all(folder)?;
        let decoded = Store::new(self.decoded_folder())?;
        // The project that is open may use the same recordings.
        let used = self
            .open_studio()
            .map_or(Vec::new(), |open| open.live.project().media.clone());
        let is_used = |id: &str| used.iter().any(|media| media.id == id);
        for media in project.media {
            if is_safe_id(&media.id) && !is_used(&media.id) {
                decoded.forget(&media.id);
            }
        }
        for sound in &mut lock(&self.library).sounds {
            if sound.project.as_deref() == Some(id) {
                sound.project = None;
            }
        }
        self.library_changed();
        Ok(())
    }

    /// Brings a recording into the project. It is decoded in the background, which the window follows
    /// in the news.
    pub fn add_media(&self, from: AddMedia) -> Result<Media> {
        let open = self.open_studio()?;
        let (file, name, known) = match from {
            AddMedia::File { path } => {
                let known = Decoder::open(&path).map_err(AppError::unsupported)?;
                let name = title_of(&path);
                (path, name, known.duration())
            }
            AddMedia::Sound { id } => {
                let library = lock(&self.library);
                let sound = library.sound(&id).ok_or_else(AppError::not_found)?;
                let file = self.sound_file(sound);
                (file, sound.title.clone(), Some(sound.duration))
            }
            AddMedia::Draft { id } => {
                let drafts = lock(&self.drafts);
                let draft = drafts.get(&id).ok_or_else(AppError::not_found)?;
                let title = draft.title().to_owned();
                (draft.path.clone(), title, Some(draft.duration()))
            }
        };
        let mut media = Media {
            id: recognise(&file)?,
            name,
            ext: extension(&file),
            duration: f64::from(known.unwrap_or(0.0).min(audio::LONGEST)),
            part: None,
        };
        let project = open.live.project();
        if let Some(twin) = project.media.iter().find(|other| other.id == media.id) {
            media.ext.clone_from(&twin.ext);
        }
        let copy = open.folder.join(media_file(&media));
        if !copy.exists() {
            // Nothing changes the files in our folder, but anybody may change those outside.
            if file.starts_with(&self.paths.root) {
                link_or_copy(&file, &copy)?;
            } else {
                fs::copy(&file, &copy)?;
            }
        }
        {
            let mut work = lock(&open.work);
            work.failed.remove(&media.id);
            work.added.push(media.clone());
        }
        open.prepare(&self.handle);
        // Without a length in the file, only decoding all of it tells.
        if known.is_none() || open.live.store.get(&media.id).is_some() {
            media.duration = self.recording(&media.id)?.1.duration();
        }
        Ok(media)
    }

    /// Slow if it is still being decoded.
    pub fn recording(&self, media: &str) -> Result<(Arc<Open>, Arc<Pcm>)> {
        let open = self.open_studio()?;
        open.settle(Some(media));
        let pcm = open.live.store.get(media);
        let pcm = pcm.ok_or_else(|| AppError::unsupported("it could not be decoded"))?;
        Ok((open, pcm))
    }

    pub fn media_overview(&self, media: &str) -> Result<Vec<u8>> {
        if !is_safe_id(media) {
            return Err(AppError::not_found());
        }
        Ok(self.open_studio()?.live.store.overview(media)?)
    }

    pub fn media_detail(&self, media: &str, from: f64, to: f64, count: usize) -> Result<Vec<u8>> {
        const MOST: usize = 8192;
        let pcm = self.open_studio()?.live.store.begun(media);
        let pcm = pcm.ok_or_else(AppError::not_found)?;
        if !pcm.is_complete() && pcm.duration() < to {
            return Err(AppError::not_found());
        }
        let detail = pcm.detail(from, to, count.clamp(1, MOST));
        Ok(detail.into_iter().flat_map(i16::to_le_bytes).collect())
    }

    pub fn play_project(&self, from: f64, region: Option<Region>, to_others: bool) -> Result<()> {
        let open = self.open_studio()?;
        let length = open.live.project().length();
        let play = Play {
            sound: STUDIO.to_owned(),
            path: PathBuf::new(),
            gain: 1.0,
            start: from as f32,
            looping: false,
            to_monitor: true,
            to_mic: to_others && self.reaches_others(),
            duration: Some(length as f32),
        };
        let mixer = Mixer::new(open.live.clone(), from, region);
        self.play_stream(play, Box::new(mixer));
        Ok(())
    }

    /// Keeps what a tool or a generator makes, both decoded and as a file of the project.
    fn keep_media(
        &self,
        open: &Open,
        name: String,
        work: impl FnOnce(&mut yapdeck_studio::Writer) -> std::io::Result<()>,
    ) -> Result<Media> {
        let mut media = Media {
            id: new_id(),
            name,
            ext: "wav".into(),
            duration: 0.0,
            part: None,
        };
        let pcm = open.live.store.write(&media.id, work)?;
        media.duration = pcm.duration();
        yapdeck_studio::save(&pcm, &open.folder.join(media_file(&media)))?;
        Ok(media)
    }

    pub fn run_tool(&self, media: &str, from: f64, to: f64, tool: Tool) -> Result<Media> {
        let (open, pcm) = self.recording(media)?;
        let stretch = Stretch { from, to };
        let project = open.live.project();
        let known = project.media.iter().find(|known| known.id == media);
        let name = known.map(|known| known.name.clone()).unwrap_or_default();
        let is_split = matches!(tool, Tool::Karaoke { .. } | Tool::Singer { .. });
        if is_split && tools::is_mono(&pcm, stretch) {
            return Err(AppError::new("mono", "both sides are the same"));
        }
        self.keep_media(&open, name, |out| match tool {
            Tool::Voice { filter, strength } => {
                let mode = match filter {
                    NoiseFilter::Off | NoiseFilter::Light => NoiseMode::Light,
                    NoiseFilter::Balanced => NoiseMode::Balanced,
                    NoiseFilter::Strong => NoiseMode::Strong,
                };
                tools::keep_voice(&pcm, stretch, mode, strength, out)
            }
            Tool::Noise { strength, sample } => {
                let sample = sample.map(|(from, to)| Stretch { from, to });
                tools::reduce_noise(&pcm, stretch, sample, strength, out)
            }
            Tool::Karaoke { strength } => {
                tools::split_voice(&pcm, stretch, Part::Music, strength, out)
            }
            Tool::Singer { strength } => {
                tools::split_voice(&pcm, stretch, Part::Voice, strength, out)
            }
        })
    }

    pub fn make_media(&self, what: Making, seconds: f64, hertz: f32) -> Result<Media> {
        let open = self.open_studio()?;
        let what = match what {
            Making::Beep => Made::Beep,
            Making::Noise => Made::Noise,
        };
        self.keep_media(&open, String::new(), |out| {
            tools::make(what, seconds, hertz, out)
        })
    }

    pub fn find_silences(
        &self,
        media: &str,
        stretch: (f64, f64),
        below: f32,
        shortest: f64,
    ) -> Result<Vec<(f64, f64)>> {
        let (_, pcm) = self.recording(media)?;
        let (from, to) = stretch;
        Ok(tools::silences(
            &pcm,
            Stretch { from, to },
            below,
            shortest.max(0.05),
        ))
    }

    pub fn measure_media(&self, media: &str, from: f64, to: f64) -> Result<Loudness> {
        let (_, pcm) = self.recording(media)?;
        let (loudness, peak) = tools::loudness(&pcm, Stretch { from, to });
        Ok(Loudness { loudness, peak })
    }

    /// Slow: listens to a whole recording.
    pub fn find_beats(&self, media: &str) -> Result<Beats> {
        let song = self.studio_song(media)?;
        Ok(Beats {
            bpm: song.bpm,
            beats: song.beats.clone(),
            downbeat: song.downbeat,
            key: song.key,
            confidence: song.sure,
        })
    }

    pub fn export_project(&self, region: Option<Region>, path: &Path) -> Result<()> {
        let open = self.open_studio()?;
        open.settle(None);
        yapdeck_studio::export(open.live.clone(), region, path, Format::of(path))?;
        Ok(())
    }

    /// Writes some clips to a file for other programs. They come as a small project of their own.
    pub fn share_clips(&self, mut clips: Project) -> Result<PathBuf> {
        let open = self.open_studio()?;
        open.settle(None);
        clips.tidy();
        let length = clips.length();
        if length <= 0.0 {
            return Err(AppError::not_found());
        }
        let folder = self.share_folder().join(new_id());
        fs::create_dir_all(&folder)?;
        let ext = if length > LONG { "mp3" } else { "wav" };
        let path = folder.join(format!("{}.{ext}", file_name(&clips.name)));
        let live = Arc::new(Live::new(clips, open.live.store.clone()));
        yapdeck_studio::export(live, None, &path, Format::of(&path))?;
        Ok(path)
    }

    /// The same, and puts the file on the clipboard.
    pub fn copy_clips(&self, clips: Project) -> Result<()> {
        let path = self.share_clips(clips)?;
        crate::share::copy(std::slice::from_ref(&path))?;
        *lock(&self.studio.copied) = Some(path);
        Ok(())
    }

    pub fn clipboard(&self) -> Copied {
        let files = crate::share::copied();
        let own = match (&*lock(&self.studio.copied), files.as_slice()) {
            (Some(ours), [file]) => ours.file_name() == file.file_name() && ours == file,
            _ => false,
        };
        Copied { own, files }
    }

    /// Slow: turns the project into a sound of the library, or into the new version of one.
    pub fn save_sound(&self, sound: Option<&str>, options: AddOptions) -> Result<Sound> {
        let open = self.open_studio()?;
        open.settle(None);
        let project = open.live.project();
        let fresh = self.paths.cache().join(format!("made-{}.wav", new_id()));
        yapdeck_studio::export(open.live.clone(), None, &fresh, Format::Wav)?;
        let analysis = audio::examine(&fresh)?;
        let id = match sound {
            Some(id) => {
                self.replace_sound(id, &fresh, analysis)?;
                id.to_owned()
            }
            None => {
                let arrival = Arrival {
                    path: fresh,
                    keep_file: false,
                    title: project.name.clone(),
                    source: None,
                    analysis,
                };
                self.add_sound(arrival, options)?.id
            }
        };
        let changed = {
            let mut library = lock(&self.library);
            let sound = library.sound_mut(&id).ok_or_else(AppError::not_found)?;
            sound.project = Some(project.id.clone());
            sound.clone()
        };
        self.library_touched();
        self.announce_sound(&changed);
        Ok(changed)
    }

    /// Puts a new recording behind a sound. The first one it had is kept.
    fn replace_sound(
        &self,
        id: &str,
        fresh: &Path,
        analysis: yapdeck_engine::Analysis,
    ) -> Result<()> {
        let sound = lock(&self.library).sound(id).cloned();
        let sound = sound.ok_or_else(AppError::not_found)?;
        self.stop_sound(id);
        let old = self.original_file(&sound);
        let changed = Sound {
            ext: "wav".into(),
            edit: None,
            before: sound.before.clone().or(Some(sound.ext.clone())),
            ..sound.clone()
        };
        if sound.before.is_none() {
            if let Some(earlier) = self.earlier_file(&changed) {
                rename_soon(&old, &earlier)?;
            }
        }
        rename_soon(fresh, &self.original_file(&changed))?;
        if sound.edit.is_some() {
            let _ = fs::remove_file(self.edited_file(id));
        }
        if let Some(sound) = lock(&self.library).sound_mut(id) {
            (sound.ext, sound.edit, sound.before) = (changed.ext, None, changed.before);
            sound.measured(analysis);
        }
        Ok(())
    }

    /// Takes back everything the editor did to a sound.
    pub fn restore_original(&self, id: &str) -> Result<Sound> {
        let sound = lock(&self.library).sound(id).cloned();
        let sound = sound.ok_or_else(AppError::not_found)?;
        let earlier = self.earlier_file(&sound).ok_or_else(AppError::not_found)?;
        let analysis = audio::examine(&earlier)?;
        self.stop_sound(id);
        let restored = Sound {
            ext: sound.before.clone().unwrap_or_default(),
            before: None,
            edit: None,
            project: None,
            ..sound.clone()
        };
        rename_soon(&earlier, &self.original_file(&restored))?;
        if self.original_file(&sound) != self.original_file(&restored) {
            let _ = fs::remove_file(self.original_file(&sound));
        }
        if sound.edit.is_some() {
            let _ = fs::remove_file(self.edited_file(id));
        }
        let changed = {
            let mut library = lock(&self.library);
            let sound = library.sound_mut(id).ok_or_else(AppError::not_found)?;
            (sound.ext, sound.before) = (restored.ext, None);
            (sound.edit, sound.project) = (None, None);
            sound.measured(analysis);
            sound.clone()
        };
        self.library_touched();
        self.announce_sound(&changed);
        Ok(changed)
    }
}

/// A sound that was just stopped keeps its file open for a moment, and Windows does not move those.
fn rename_soon(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = fs::rename(from, to);
    for _ in 0..20 {
        if last.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        last = fs::rename(from, to);
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_recordings_are_deleted() {
        let folder = std::env::temp_dir().join(format!("yapdeck-test-{}", new_id()));
        fs::create_dir_all(&folder).unwrap();
        for name in ["a.mp3", "b.mp3", "project.json", "project.json.bak"] {
            fs::write(folder.join(name), "x").unwrap();
        }
        let media = |id: &str| Media {
            id: id.into(),
            ext: "mp3".into(),
            ..Media::default()
        };
        let mut project = Project {
            media: vec![media("a"), media("b"), media("../c")],
            tracks: vec![Track {
                clips: vec![Clip {
                    media: "a".into(),
                    ..Clip::default()
                }],
                ..Track::default()
            }],
            ..Project::default()
        };
        drop_unused(&mut project, &folder);
        assert_eq!(project.media, [media("a")]);
        let mut left: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["a.mp3", "project.json", "project.json.bak"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn recordings_are_recognised_by_their_contents() {
        let file = std::env::temp_dir().join(format!("yapdeck-test-{}", new_id()));
        let id = |contents: &str| {
            fs::write(&file, contents).unwrap();
            recognise(&file).unwrap()
        };
        let (one, same, other) = (id("one"), id("one"), id("two"));
        assert!(one == same && one != other && is_safe_id(&one));
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn tools_are_read_from_the_window() {
        let read = |text| serde_json::from_str::<Tool>(text).unwrap();
        assert!(matches!(
            read(r#"{ "type": "voice", "filter": "strong", "strength": 1 }"#),
            Tool::Voice {
                filter: NoiseFilter::Strong,
                ..
            }
        ));
        assert!(matches!(
            read(r#"{ "type": "noise", "strength": 0.5, "sample": [1, 2] }"#),
            Tool::Noise {
                sample: Some((1.0, 2.0)),
                ..
            }
        ));
    }
}
