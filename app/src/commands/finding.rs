use super::{slowly, Yapdeck};
use crate::{
    app,
    drafts::{self, DraftInfo},
    error::Result,
    filter,
    hotkeys::Combo,
    imports::{self, ImportItem},
    model::{AddOptions, Sound},
    util::Id,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{command, AppHandle};
use yapdeck_sources::{
    importers, DetectedApp, ImportedSound, LinkImport, SearchPage, SoundHit, SourceId, SourceInfo,
    Sources, ToolsStatus,
};

fn sources_of(handle: &AppHandle) -> Sources {
    app::with(handle, |app| app.sources().clone())
}

#[command]
pub fn sources() -> Vec<SourceInfo> {
    yapdeck_sources::sources()
}

#[command]
pub async fn search(
    handle: AppHandle,
    source: SourceId,
    query: String,
    page: u32,
) -> Result<SearchPage> {
    Ok(sources_of(&handle).search(source, &query, page).await?)
}

#[command]
pub async fn trending(handle: AppHandle, source: SourceId, page: u32) -> Result<SearchPage> {
    Ok(sources_of(&handle).trending(source, page).await?)
}

#[command]
pub async fn draft_from_hit(handle: AppHandle, hit: SoundHit) -> Result<DraftInfo> {
    let arrival = drafts::download(&handle, &hit).await?;
    Ok(app::with(&handle, |app| app.keep_draft(arrival)))
}

#[command]
pub async fn draft_from_file(handle: AppHandle, path: PathBuf) -> Result<DraftInfo> {
    let arrival = drafts::read_file(&handle, path).await?;
    Ok(app::with(&handle, |app| app.keep_draft(arrival)))
}

#[command]
pub fn play_draft(app: Yapdeck, id: Id, to_others: bool) -> Result<()> {
    app.play_draft(&id, to_others)
}

#[command]
pub fn drop_draft(app: Yapdeck, id: Id) {
    app.drop_draft(&id);
}

#[command]
pub async fn add_draft(handle: AppHandle, id: Id, options: AddOptions) -> Result<Sound> {
    slowly(handle, move |app| app.add_draft(&id, options)).await
}

#[command]
pub async fn resolve_link(handle: AppHandle, url: String) -> Result<LinkImport> {
    Ok(sources_of(&handle).resolve(&url, |_| ()).await?)
}

/// A file that could be added, with its hotkey in our own notation.
#[derive(Serialize)]
pub struct LocalFile {
    path: PathBuf,
    title: String,
    category: Option<String>,
    hotkey: Option<String>,
    volume: Option<f32>,
}

impl From<ImportedSound> for LocalFile {
    fn from(sound: ImportedSound) -> Self {
        let hotkey = sound.hotkey.as_deref().and_then(Combo::from_import);
        Self {
            path: sound.path,
            title: sound.title,
            category: sound.category,
            hotkey: hotkey.map(|combo| combo.to_string()),
            volume: sound.volume,
        }
    }
}

fn is_list(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    let lists = ["spl", "json", "m3u", "m3u8"];
    extension.is_some_and(|known| lists.iter().any(|list| list.eq_ignore_ascii_case(known)))
}

/// Folders are searched and lists are read. Any other file is taken as a sound; whether it really
/// is one shows when it is added.
fn scan(path: PathBuf) -> Result<Vec<LocalFile>> {
    let found = if path.is_dir() {
        importers::scan_folder(&path)
    } else if is_list(&path) {
        importers::read_list(&path)?
    } else {
        return Ok(vec![LocalFile {
            title: crate::files::title_of(&path),
            path,
            category: None,
            hotkey: None,
            volume: None,
        }]);
    };
    Ok(found.into_iter().map(LocalFile::from).collect())
}

#[command]
pub async fn scan_paths(handle: AppHandle, paths: Vec<PathBuf>) -> Result<Vec<LocalFile>> {
    slowly(handle, move |_| {
        let found: Result<Vec<_>> = paths.into_iter().map(scan).collect();
        Ok(found?.into_iter().flatten().collect())
    })
    .await
}

#[command]
pub async fn detect_apps(handle: AppHandle) -> Result<Vec<DetectedApp>> {
    slowly(handle, |_| Ok(importers::detect())).await
}

#[command]
pub async fn read_list(handle: AppHandle, path: PathBuf) -> Result<Vec<LocalFile>> {
    slowly(handle, move |_| {
        let sounds = importers::read_list(&path)?;
        Ok(sounds.into_iter().map(LocalFile::from).collect())
    })
    .await
}

#[command]
pub fn start_import(app: Yapdeck, items: Vec<ImportItem>) -> Id {
    imports::start(&app, items)
}

#[command]
pub fn cancel_import(app: Yapdeck, job: Id) {
    imports::cancel(&app, &job);
}

#[command]
pub async fn tools_status(handle: AppHandle) -> Result<ToolsStatus> {
    Ok(sources_of(&handle).tools_status().await)
}

#[command]
pub async fn install_tools(handle: AppHandle) -> Result<ToolsStatus> {
    let progress = |done| app::with(&handle, |app| app.announce_tools(done));
    Ok(sources_of(&handle).install_tools(progress).await?)
}

/// Whether the strong noise filter is there, which is a download of its own.
#[command]
pub fn has_strong_filter(app: Yapdeck) -> bool {
    app.has_strong_filter()
}

#[command]
pub async fn install_strong_filter(handle: AppHandle) -> Result<()> {
    filter::install(&handle).await
}

#[command]
pub fn start_recording(app: Yapdeck) -> Result<()> {
    app.start_recording()
}

#[command]
pub async fn stop_recording(handle: AppHandle) -> Result<DraftInfo> {
    slowly(handle, |app| Ok(app.keep_draft(app.stop_recording()?))).await
}
