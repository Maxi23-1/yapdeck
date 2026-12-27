use super::{slowly, Yapdeck};
use crate::{
    dj::{self as decks, Crate, DjSong, DjState, Sheet},
    drafts::DraftInfo,
    error::Result,
    stems,
    util::Id,
};
use std::path::PathBuf;
use tauri::{command, ipc::Response, AppHandle};
use yapdeck_dj::{Action, Side};
use yapdeck_sources::SoundHit;

/// The songs, and the queue. Songs that are new are listened to from now on.
#[command]
pub async fn dj_crate(handle: AppHandle) -> Result<Crate> {
    slowly(handle, |app| {
        app.dj_catch_up();
        Ok(app.with_crate(|songs| songs.clone()))
    })
    .await
}

#[command]
pub fn dj_state(app: Yapdeck) -> DjState {
    app.dj_state()
}

#[command]
pub fn dj(app: Yapdeck, action: Action) {
    app.dj_act(action);
}

#[command]
pub async fn dj_add_files(handle: AppHandle, paths: Vec<PathBuf>) -> Result<Vec<DjSong>> {
    slowly(handle, |app| Ok(app.dj_add_files(paths))).await
}

#[command]
pub async fn dj_add_sounds(handle: AppHandle, ids: Vec<Id>) -> Result<Vec<DjSong>> {
    slowly(handle, move |app| Ok(app.dj_add_sounds(&ids))).await
}

/// Downloads something that was found online.
#[command]
pub async fn dj_add_hit(handle: AppHandle, hit: SoundHit) -> Result<DjSong> {
    decks::download(&handle, &hit).await
}

#[command]
pub async fn dj_add_draft(handle: AppHandle, id: Id) -> Result<DjSong> {
    slowly(handle, move |app| app.dj_keep(app.take_draft(&id)?)).await
}

#[command]
pub fn dj_remove(app: Yapdeck, ids: Vec<Id>) {
    app.dj_remove(&ids);
}

#[command]
pub fn dj_rename(app: Yapdeck, id: Id, title: String, artist: Option<String>) -> Result<DjSong> {
    app.dj_rename(&id, title, artist)
}

#[command]
pub fn dj_set_queue(app: Yapdeck, queue: Vec<Id>, endless: bool) {
    app.dj_set_queue(queue, endless);
}

#[command]
pub async fn dj_arrange(handle: AppHandle, ids: Vec<Id>) -> Result<Vec<Id>> {
    slowly(handle, |app| Ok(app.dj_arrange(ids))).await
}

#[command]
pub async fn dj_sheet(handle: AppHandle, id: Id) -> Result<Sheet> {
    slowly(handle, move |app| app.dj_sheet(&id)).await
}

#[command]
pub async fn dj_wave(handle: AppHandle, id: Id) -> Result<Response> {
    slowly(handle, move |app| app.dj_wave(&id).map(Response::new)).await
}

#[command]
pub async fn dj_load(handle: AppHandle, deck: Side, id: Id) -> Result<()> {
    slowly(handle, move |app| app.dj_load(deck, &id)).await
}

#[command]
pub async fn dj_pad(handle: AppHandle, id: Id, on_beat: bool) -> Result<()> {
    slowly(handle, move |app| app.dj_pad(&id, on_beat)).await
}

#[command]
pub fn dj_to_others(app: Yapdeck, on: bool) {
    app.dj_to_others(on);
}

#[command]
pub fn dj_record(app: Yapdeck) -> Result<()> {
    app.dj_record()
}

#[command]
pub async fn dj_stop_recording(handle: AppHandle) -> Result<f64> {
    slowly(handle, |app| app.dj_stop_recording()).await
}

#[command]
pub async fn dj_export(handle: AppHandle, path: PathBuf) -> Result<()> {
    slowly(handle, move |app| app.dj_export(&path)).await
}

#[command]
pub async fn dj_draft(handle: AppHandle, title: String) -> Result<DraftInfo> {
    slowly(handle, move |app| app.dj_draft(title)).await
}

/// Whether what takes songs apart is there, which is a download of its own.
#[command]
pub fn dj_stems_ready(app: Yapdeck) -> bool {
    app.has_stems()
}

#[command]
pub async fn dj_install_stems(handle: AppHandle) -> Result<()> {
    stems::install(&handle).await
}

/// False if it was cancelled.
#[command]
pub async fn dj_split(handle: AppHandle, id: Id) -> Result<bool> {
    slowly(handle, move |app| Ok(app.split_song(&id, |_| {})?.is_some())).await
}

#[command]
pub fn dj_cancel_split(app: Yapdeck, id: Id) {
    app.cancel_split(&id);
}
