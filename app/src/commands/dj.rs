use super::{library::Waveform, slowly, Yapdeck};
use crate::{
    dj::{self as decks, Crate, DjSong, DjState, Sheet},
    drafts::DraftInfo,
    error::Result,
    mashup::{MashupState, Names, Place, Wish},
    model::Sound,
    stems,
    util::Id,
};
use std::path::PathBuf;
use tauri::{command, ipc::Response, AppHandle};
use yapdeck_dj::{Action, Side};
use yapdeck_dsp::ClipEdit;
use yapdeck_dsp::EffectConfig;
use yapdeck_sources::SoundHit;
use yapdeck_studio::Project;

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
pub async fn dj_remove(handle: AppHandle, ids: Vec<Id>) -> Result<()> {
    slowly(handle, move |app| {
        app.dj_remove(&ids);
        Ok(())
    })
    .await
}

#[command]
pub async fn dj_edit_song(handle: AppHandle, id: Id, edit: Option<ClipEdit>) -> Result<DjSong> {
    slowly(handle, move |app| app.dj_edit_song(&id, edit)).await
}

#[command]
pub async fn dj_try_edit(handle: AppHandle, id: Id, edit: ClipEdit) -> Result<()> {
    slowly(handle, move |app| app.dj_try_edit(&id, &edit)).await
}

#[command]
pub async fn dj_listen(handle: AppHandle, id: Id) -> Result<()> {
    slowly(handle, move |app| app.dj_listen(&id)).await
}

#[command]
pub async fn dj_song_wave(handle: AppHandle, id: Id, count: usize) -> Result<Waveform> {
    slowly(handle, move |app| {
        let (duration, bars) = app.dj_song_wave(&id, count)?;
        Ok(Waveform { duration, bars })
    })
    .await
}

#[command]
pub async fn dj_song_pace(handle: AppHandle, id: Id, twice: bool) -> Result<DjSong> {
    slowly(handle, move |app| app.dj_song_pace(&id, twice)).await
}

#[command]
pub async fn dj_draft_song(handle: AppHandle, id: Id) -> Result<DraftInfo> {
    slowly(handle, move |app| app.dj_draft_song(&id)).await
}

#[command]
pub async fn dj_to_studio(handle: AppHandle, id: Id) -> Result<Sound> {
    slowly(handle, move |app| app.dj_to_studio(&id)).await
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

/// One of the ready-made looks for a whole deck, or none.
#[command]
pub async fn dj_look(handle: AppHandle, deck: Side, look: Option<String>) -> Result<()> {
    slowly(handle, move |app| app.dj_look(deck, look.as_deref())).await
}

/// Effects of one's own for a whole deck. An empty list takes them off.
#[command]
pub async fn dj_effects(handle: AppHandle, deck: Side, effects: Vec<EffectConfig>) -> Result<()> {
    slowly(handle, move |app| {
        app.dj_effects(deck, &effects);
        Ok(())
    })
    .await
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
    slowly(handle, move |app| {
        Ok(app.split_song(&id, |_| {})?.is_some())
    })
    .await
}

#[command]
pub fn dj_cancel_split(app: Yapdeck, id: Id) {
    app.cancel_split(&id);
}

/// Two to four songs become one. Returns at once; the window hears how it goes.
#[command]
pub async fn dj_mashup(
    handle: AppHandle,
    songs: Vec<Id>,
    wish: Wish,
    split: bool,
    place: Option<Place>,
) -> Result<()> {
    slowly(handle, move |app| {
        app.dj_mashup(songs, wish, split, place.unwrap_or_default())
    })
    .await
}

#[command]
pub fn dj_mashup_state(app: Yapdeck) -> MashupState {
    app.dj_mashup_state()
}

/// About how many seconds it would take.
#[command]
pub async fn dj_mashup_time(
    handle: AppHandle,
    songs: Vec<Id>,
    split: bool,
    wish: Wish,
) -> Result<f64> {
    slowly(handle, move |app| app.dj_mashup_time(&songs, split, &wish)).await
}

#[command]
pub fn dj_cancel_mashup(app: Yapdeck) {
    app.cancel_mashup();
}

#[command]
pub async fn dj_forget_mashup(handle: AppHandle) -> Result<()> {
    slowly(handle, |app| {
        app.forget_mashup();
        Ok(())
    })
    .await
}

#[command]
pub fn dj_play_mashup(app: Yapdeck, at: f64) -> Result<()> {
    app.play_mashup(at)
}

#[command]
pub fn dj_pause_mashup(app: Yapdeck, paused: bool) {
    app.pause_mashup(paused);
}

#[command]
pub fn dj_stop_mashup(app: Yapdeck) {
    app.stop_mashup();
}

#[command]
pub async fn dj_edit_mashup(handle: AppHandle, names: Names) -> Result<Project> {
    slowly(handle, move |app| app.edit_mashup(names)).await
}

#[command]
pub async fn dj_export_mashup(handle: AppHandle, path: PathBuf) -> Result<()> {
    slowly(handle, move |app| app.export_mashup(&path)).await
}

#[command]
pub async fn dj_keep_mashup(handle: AppHandle, title: String) -> Result<DjSong> {
    slowly(handle, move |app| app.keep_mashup(title)).await
}

#[command]
pub async fn dj_draft_mashup(handle: AppHandle, title: String) -> Result<DraftInfo> {
    slowly(handle, move |app| app.draft_mashup(title)).await
}
