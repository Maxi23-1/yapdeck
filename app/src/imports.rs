//! Adding many sounds at once, in the background.

use crate::{
    app::{self, App},
    drafts,
    error::{AppError, Result},
    files::Arrival,
    model::{AddOptions, Sound},
    packs::Packed,
    util::{lock, new_id, Id},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::AppHandle;
use yapdeck_sources::{ImportTrack, SoundHit, SourceId};

const AT_ONCE: usize = 3;
/// How sure to be that another site has the same song before taking it from there.
const SURE_ENOUGH: f32 = 0.5;
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// The whole library goes over at once, so it is sent more rarely.
const LIBRARY_EVERY: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ImportItem {
    Hit {
        hit: SoundHit,
        options: AddOptions,
    },
    /// Known only by name: the best match is looked up.
    Match {
        track: ImportTrack,
        options: AddOptions,
    },
    File {
        path: PathBuf,
        options: AddOptions,
    },
    /// Out of a shared collection. Only the app itself asks for these.
    #[serde(skip)]
    Packed(Packed),
}

impl ImportItem {
    fn title(&self) -> String {
        match self {
            Self::Hit { hit, options } => options.title.clone().unwrap_or(hit.title.clone()),
            Self::Match { track, options } => options.title.clone().unwrap_or(track.title.clone()),
            Self::File { path, options } => {
                let title = options.title.clone();
                title.unwrap_or_else(|| crate::files::title_of(path))
            }
            Self::Packed(packed) => packed.title().to_owned(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Failure {
    title: String,
    error: AppError,
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportProgress {
    job: Id,
    done: usize,
    total: usize,
    failed: Vec<Failure>,
    current: Option<String>,
    finished: bool,
}

struct Job {
    handle: AppHandle,
    queue: Mutex<VecDeque<ImportItem>>,
    progress: Mutex<ImportProgress>,
    /// When progress and the library were last sent.
    sent: Mutex<(Option<Instant>, Instant)>,
    /// YouTube refused once. It keeps doing so for a while, and finding out takes long.
    youtube_blocked: AtomicBool,
}

/// Starts the job and returns its id at once.
pub fn start(app: &App, items: Vec<ImportItem>) -> Id {
    let id = new_id();
    // A shared collection keeps its order.
    let packed = items
        .iter()
        .any(|item| matches!(item, ImportItem::Packed(_)));
    let at_once = if packed { 1 } else { AT_ONCE };
    let job = Arc::new(Job {
        handle: app.handle.clone(),
        progress: Mutex::new(ImportProgress {
            job: id.clone(),
            done: 0,
            total: items.len(),
            failed: Vec::new(),
            current: None,
            finished: false,
        }),
        queue: Mutex::new(items.into()),
        sent: Mutex::new((None, Instant::now())),
        youtube_blocked: AtomicBool::new(false),
    });
    // Held until the job is listed, so that a very short one cannot finish first.
    let mut jobs = lock(&app.jobs);
    let work = job.clone();
    let task = tauri::async_runtime::spawn(async move {
        let workers = (0..at_once).map(|_| tauri::async_runtime::spawn(work.clone().work()));
        let workers = Workers(workers.collect());
        workers.finish().await;
        work.end();
    });
    jobs.insert(id.clone(), (task, Box::new(move || job.end())));
    id
}

/// A running job, and what to call after stopping it early.
pub type Running = (
    tauri::async_runtime::JoinHandle<()>,
    Box<dyn FnOnce() + Send>,
);

/// Stops the workers when the job itself is stopped.
struct Workers(Vec<tauri::async_runtime::JoinHandle<()>>);

impl Workers {
    async fn finish(mut self) {
        for worker in &mut self.0 {
            let _ = worker.await;
        }
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.0.iter().for_each(|worker| worker.abort());
    }
}

pub fn cancel(app: &App, id: &str) {
    let job = lock(&app.jobs).remove(id);
    if let Some((task, end)) = job {
        task.abort();
        end();
    }
}

impl Job {
    async fn work(self: Arc<Self>) {
        loop {
            let Some(item) = lock(&self.queue).pop_front() else {
                return;
            };
            let title = item.title();
            lock(&self.progress).current = Some(title.clone());
            self.report();
            let result = self.add(item).await;
            {
                let mut progress = lock(&self.progress);
                progress.done += 1;
                if let Err(error) = result {
                    progress.failed.push(Failure { title, error });
                }
            }
            self.report();
        }
    }

    fn report(&self) {
        let (progress, library) = {
            let mut sent = lock(&self.sent);
            let now = Instant::now();
            let progress = sent.0.is_none_or(|last| now - last >= PROGRESS_EVERY);
            let library = now - sent.1 >= LIBRARY_EVERY;
            if progress {
                sent.0 = Some(now);
            }
            if library {
                sent.1 = now;
            }
            (progress, library)
        };
        app::with(&self.handle, |app| {
            if progress {
                app.announce_import(&lock(&self.progress));
            }
            if library {
                app.announce_library();
            }
        });
    }

    fn end(&self) {
        let progress = {
            let mut progress = lock(&self.progress);
            progress.finished = true;
            progress.current = None;
            progress.clone()
        };
        app::with(&self.handle, |app| {
            lock(&app.jobs).remove(&progress.job);
            app.announce_library();
            app.announce_import(&progress);
        });
    }
}

impl Job {
    async fn add(&self, item: ImportItem) -> Result<Sound> {
        let handle = &self.handle;
        let (arrival, options) = match item {
            ImportItem::File { path, options } => (drafts::read_file(handle, path).await?, options),
            ImportItem::Packed(packed) => packed.unpack(handle).await?,
            ImportItem::Hit { hit, options } => {
                let track = ImportTrack {
                    title: hit.title.clone(),
                    artist: hit.author.clone(),
                    duration: hit.duration,
                    thumbnail: None,
                    hit: Some(hit),
                };
                (self.download(&track).await?, options)
            }
            ImportItem::Match { track, options } => {
                let mut arrival = self.download(&track).await?;
                // The list's own title is cleaner than the one of the video found for it.
                arrival.title = match &track.artist {
                    Some(artist) => format!("{artist} - {}", track.title),
                    None => track.title,
                };
                (arrival, options)
            }
        };
        finish(handle, arrival, options).await
    }

    async fn download(&self, track: &ImportTrack) -> Result<Arrival> {
        let on_youtube = |hit: &SoundHit| {
            use SourceId::*;
            matches!(
                hit.source,
                YouTube | YouTubeMusic | Spotify | Tidal | Deezer
            )
        };
        if !track.hit.as_ref().is_none_or(on_youtube) || !self.youtube_blocked.load(Relaxed) {
            let first = async {
                let hit = find(&self.handle, track).await?;
                drafts::download(&self.handle, &hit).await
            };
            match first.await {
                Err(error)
                    if error.kind == "blocked" && track.hit.as_ref().is_none_or(on_youtube) =>
                {
                    self.youtube_blocked.store(true, Relaxed);
                }
                result => return result,
            }
        }
        // Whatever goes wrong there, that YouTube refuses is what the user needs to know.
        let found = self.download_elsewhere(track).await;
        found.ok_or_else(|| yapdeck_sources::SourceError::Blocked.into())
    }

    async fn download_elsewhere(&self, track: &ImportTrack) -> Option<Arrival> {
        let sources = app::with(&self.handle, |app| app.sources().clone());
        let matches = sources.match_track_on(SourceId::SoundCloud, track).await;
        // Official uploads are often a preview of half a minute, others are long live versions.
        let whole = |duration: f32| {
            let wanted = track.duration.unwrap_or(duration);
            (wanted * 0.85..=wanted * 1.15).contains(&duration)
        };
        let good = matches.ok()?.into_iter().filter(|found| {
            found.confidence >= SURE_ENOUGH && found.hit.duration.is_none_or(whole)
        });
        for found in good.take(2) {
            if let Ok(arrival) = drafts::download(&self.handle, &found.hit).await {
                if whole(arrival.analysis.duration) {
                    return Some(arrival);
                }
            }
        }
        None
    }
}

async fn find(handle: &AppHandle, track: &ImportTrack) -> Result<SoundHit> {
    if let Some(hit) = &track.hit {
        return Ok(hit.clone());
    }
    let sources = app::with(handle, |app| app.sources().clone());
    let matches = sources.match_track(track).await?;
    let best = matches.into_iter().next();
    best.map(|found| found.hit).ok_or_else(AppError::not_found)
}

/// Copies files and may render an edit, so it runs where blocking is allowed.
pub async fn finish(handle: &AppHandle, arrival: Arrival, options: AddOptions) -> Result<Sound> {
    let handle = handle.clone();
    let add = move || app::with(&handle, |app| app.add_sound(arrival, options));
    tauri::async_runtime::spawn_blocking(add).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_window_sends() {
        let text = r#"[
            { "type": "file", "path": "C:/a/Air horn.mp3", "options": {} },
            { "type": "match", "options": { "title": "Mine", "volume": 0.5 },
              "track": { "title": "Song", "artist": "X", "duration": null,
                         "thumbnail": null, "hit": null } },
            { "type": "hit", "options": { "edit": null, "collections": ["a"] },
              "hit": { "source": "youtube", "id": "1", "title": "Clip", "author": null,
                       "duration": 3, "pageUrl": "https://x", "audioUrl": null,
                       "thumbnail": null, "license": null } }
        ]"#;
        let items: Vec<ImportItem> = serde_json::from_str(text).unwrap();
        let titles: Vec<String> = items.iter().map(ImportItem::title).collect();
        assert_eq!(titles, ["Air horn", "Mine", "Clip"]);
    }
}
