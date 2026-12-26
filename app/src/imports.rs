//! Adding many sounds at once, in the background.

use crate::{
    app::{self, App},
    drafts,
    error::{AppError, Result},
    files::Arrival,
    model::{AddOptions, Sound},
    util::{lock, new_id, Id},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::AppHandle;
use yapdeck_sources::{ImportTrack, SoundHit};

const AT_ONCE: usize = 3;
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
}

/// Starts the job and returns its id at once.
pub fn start(app: &App, items: Vec<ImportItem>) -> Id {
    let id = new_id();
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
    });
    // Held until the job is listed, so that a very short one cannot finish first.
    let mut jobs = lock(&app.jobs);
    let work = job.clone();
    let task = tauri::async_runtime::spawn(async move {
        let workers = (0..AT_ONCE).map(|_| tauri::async_runtime::spawn(work.clone().work()));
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
            let result = add(&self.handle, item).await;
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

async fn add(handle: &AppHandle, item: ImportItem) -> Result<Sound> {
    let (arrival, options) = match item {
        ImportItem::Hit { hit, options } => (drafts::download(handle, &hit).await?, options),
        ImportItem::File { path, options } => (drafts::read_file(handle, path).await?, options),
        ImportItem::Match { track, options } => {
            let mut arrival = drafts::download(handle, &find(handle, &track).await?).await?;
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
