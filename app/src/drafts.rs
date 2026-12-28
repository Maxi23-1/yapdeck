//! Sounds that are not in the library yet: found, picked or recorded, and waiting to be tried.

use crate::{
    app::{self, App},
    audio,
    error::{AppError, Result},
    files::{title_of, Arrival},
    gain,
    model::{AddOptions, Origin, Sound},
    playback::Preview,
    util::{lock, new_id, Id},
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tauri::AppHandle;
use yapdeck_engine::Analysis;
use yapdeck_sources::SoundHit;

/// What the window gets to know about a [`Draft`].
#[derive(Clone, Debug, Serialize)]
pub struct DraftInfo {
    pub id: Id,
    pub title: String,
    pub duration: f32,
    pub bars: Vec<u8>,
    pub source: Option<Origin>,
}

pub struct Draft {
    pub path: PathBuf,
    /// The user's own file, which must not be moved or deleted.
    is_theirs: bool,
    title: String,
    source: Option<Origin>,
    analysis: Analysis,
}

impl Draft {
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn duration(&self) -> f32 {
        self.analysis.duration
    }
}

/// Downloads a search result into the cache and checks that it can be played.
pub async fn download(handle: &AppHandle, hit: &SoundHit) -> Result<Arrival> {
    let (sources, folder) = app::with(handle, |app| (app.sources().clone(), app.paths.cache()));
    let fetched = sources.fetch(hit, &folder, |_| ()).await?;
    let source = Some((&fetched.hit).into());
    examine(handle, fetched.path, fetched.hit.title, source).await
}

/// Checks a file the user picked. It stays where it is until it is added.
pub async fn read_file(handle: &AppHandle, path: PathBuf) -> Result<Arrival> {
    let title = title_of(&path);
    let mut arrival = examine(handle, path, title, None).await?;
    arrival.keep_file = true;
    Ok(arrival)
}

/// One file at a time: a long one takes hundreds of megabytes while it is being measured.
pub async fn examine(
    handle: &AppHandle,
    path: PathBuf,
    title: String,
    source: Option<Origin>,
) -> Result<Arrival> {
    let _turn = app::with(handle, |app| app.decoding.clone())
        .acquire_owned()
        .await
        .map_err(AppError::other)?;
    let file = path.clone();
    let analysis = tauri::async_runtime::spawn_blocking(move || audio::examine(&file)).await?;
    if analysis.is_err() && source.is_some() {
        let _ = fs::remove_file(&path);
    }
    Ok(Arrival {
        path,
        keep_file: false,
        title,
        source,
        analysis: analysis?,
    })
}

impl App {
    pub fn keep_draft(&self, arrival: Arrival) -> DraftInfo {
        let id = new_id();
        let info = DraftInfo {
            id: id.clone(),
            title: arrival.title.clone(),
            duration: arrival.analysis.duration,
            bars: arrival.analysis.bars.clone(),
            source: arrival.source.clone(),
        };
        let draft = Draft {
            path: arrival.path,
            is_theirs: arrival.keep_file,
            title: arrival.title,
            source: arrival.source,
            analysis: arrival.analysis,
        };
        lock(&self.drafts).insert(id, draft);
        info
    }

    pub fn play_draft(&self, id: &str, to_others: bool) -> Result<()> {
        let target = self.settings().loudness_target();
        let preview = {
            let drafts = lock(&self.drafts);
            let draft = drafts.get(id).ok_or_else(AppError::not_found)?;
            let Analysis {
                loudness,
                peak,
                duration,
                ..
            } = draft.analysis;
            Preview {
                id: id.to_owned(),
                path: draft.path.clone(),
                duration,
                gain: gain::for_sound(1.0, loudness, peak, target),
                start: 0.0,
                to_others,
            }
        };
        self.preview(preview);
        Ok(())
    }

    pub fn drop_draft(&self, id: &str) {
        self.stop_sound(id);
        if let Some(draft) = lock(&self.drafts).remove(id) {
            if !draft.is_theirs {
                self.discard_file(&draft.path);
            }
        }
    }

    /// For somebody else to keep.
    pub fn take_draft(&self, id: &str) -> Result<Arrival> {
        self.stop_sound(id);
        let draft = lock(&self.drafts).remove(id);
        let draft = draft.ok_or_else(AppError::not_found)?;
        Ok(Arrival {
            path: draft.path,
            keep_file: draft.is_theirs,
            title: draft.title,
            source: draft.source,
            analysis: draft.analysis,
        })
    }

    pub fn add_draft(&self, id: &str, options: AddOptions) -> Result<Sound> {
        self.add_sound(self.take_draft(id)?, options)
    }

    /// Best effort: the cache is emptied on exit anyway.
    fn discard_file(&self, path: &Path) {
        if path.starts_with(self.paths.cache()) {
            let _ = fs::remove_file(path);
        }
    }

    /// Removes everything in the cache that nothing refers to.
    pub fn clear_cache(&self) -> Result<()> {
        let used: Vec<PathBuf> = lock(&self.drafts)
            .values()
            .map(|d| d.path.clone())
            .collect();
        let busy = !lock(&self.jobs).is_empty() || lock(&self.recording).is_some();
        if busy {
            return Err(AppError::other("an import or a recording is running"));
        }
        for entry in fs::read_dir(self.paths.cache())?.flatten() {
            let path = entry.path();
            if used.contains(&path) || path == self.decoded_folder() && self.has_project() {
                continue;
            }
            // Files that are playing are left for later.
            let _ = if path.is_dir() {
                fs::remove_dir_all(path)
            } else {
                fs::remove_file(path)
            };
        }
        Ok(())
    }
}
