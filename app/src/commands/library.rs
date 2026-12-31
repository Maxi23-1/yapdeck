use super::{slowly, Yapdeck};
use crate::{
    audio,
    error::{AppError, Result},
    model::{Collection, Sound},
    packs::{AddedPack, PackInfo},
    patch::{patched, Patch},
    share,
    util::{lock, new_id, Id},
};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{command, AppHandle};
use yapdeck_dsp::ClipEdit;

#[command]
pub fn update_sound(app: Yapdeck, id: Id, patch: Patch) -> Result<Sound> {
    let changed = app.patch_sounds(&[id], &patch)?;
    changed.into_iter().next().ok_or_else(AppError::not_found)
}

#[command]
pub fn update_sounds(app: Yapdeck, ids: Vec<Id>, patch: Patch) -> Result<()> {
    app.patch_sounds(&ids, &patch).map(drop)
}

#[command]
pub fn assign(app: Yapdeck, ids: Vec<Id>, collection: Id, on: bool) -> Result<()> {
    {
        let mut library = lock(&app.library);
        if library.collection_mut(&collection).is_none() {
            return Err(AppError::not_found());
        }
        library.assign(&ids, &collection, on);
    }
    app.library_changed();
    Ok(())
}

#[command]
pub async fn duplicate_sounds(handle: AppHandle, ids: Vec<Id>) -> Result<Vec<Sound>> {
    slowly(handle, move |app| app.duplicate_sounds(&ids)).await
}

#[command]
pub fn delete_sounds(app: Yapdeck, ids: Vec<Id>) {
    app.delete_sounds(&ids);
}

#[command]
pub fn restore_sounds(app: Yapdeck, ids: Vec<Id>) {
    app.restore_sounds(&ids);
}

#[command]
pub fn reorder_sounds(app: Yapdeck, ids: Vec<Id>, before: Option<Id>) {
    lock(&app.library).move_before(&ids, before.as_deref());
    app.library_changed();
}

#[command]
pub fn create_collection(
    app: Yapdeck,
    name: String,
    color: u8,
    emoji: Option<String>,
) -> Collection {
    let collection = Collection {
        id: new_id(),
        name,
        color,
        emoji,
        hotkey: None,
    };
    lock(&app.library).collections.push(collection.clone());
    app.library_changed();
    collection
}

#[command]
pub fn update_collection(app: Yapdeck, id: Id, patch: Patch) -> Result<()> {
    {
        let mut library = lock(&app.library);
        let collection = library
            .collection_mut(&id)
            .ok_or_else(AppError::not_found)?;
        *collection = patched(collection, &patch, Collection::EDITABLE)?;
    }
    app.library_changed();
    Ok(())
}

#[command]
pub fn delete_collection(app: Yapdeck, id: Id) {
    lock(&app.library).delete_collection(&id);
    app.library_changed();
}

#[command]
pub fn reorder_collections(app: Yapdeck, ids: Vec<Id>) {
    lock(&app.library).order_collections(&ids);
    app.library_changed();
}

#[derive(Serialize)]
pub struct Waveform {
    pub duration: f32,
    pub bars: Vec<f32>,
}

#[command]
pub async fn waveform(handle: AppHandle, id: Id, count: usize) -> Result<Waveform> {
    /// More than any screen has pixels.
    const MOST_BARS: usize = 8192;
    slowly(handle, move |app| {
        let file = app.source_file(&id)?;
        let (duration, bars) = audio::waveform(&file, count.clamp(1, MOST_BARS))?;
        Ok(Waveform { duration, bars })
    })
    .await
}

#[command]
pub async fn preview_edit(
    handle: AppHandle,
    id: Id,
    edit: ClipEdit,
    to_others: bool,
) -> Result<()> {
    slowly(handle, move |app| app.preview_edit(&id, &edit, to_others)).await
}

/// `song` is one for the decks, and not a sound or a draft.
#[command]
pub async fn try_open(handle: AppHandle, id: Id, song: bool) -> Result<()> {
    slowly(handle, move |app| app.try_open(&id, song)).await
}

#[command]
pub async fn try_play(
    handle: AppHandle,
    id: Id,
    song: bool,
    edit: ClipEdit,
    looped: bool,
    to_others: bool,
    from: f32,
) -> Result<()> {
    slowly(handle, move |app| {
        app.try_play(&id, song, edit, looped, to_others, from)
    })
    .await
}

#[command]
pub async fn try_change(handle: AppHandle, id: Id, edit: ClipEdit, looped: bool) -> Result<()> {
    slowly(handle, move |app| {
        app.try_change(&id, edit, looped);
        Ok(())
    })
    .await
}

#[command]
pub async fn try_close(handle: AppHandle, id: Id) -> Result<()> {
    slowly(handle, move |app| {
        app.try_close(&id);
        Ok(())
    })
    .await
}

#[command]
pub async fn apply_edit(handle: AppHandle, id: Id, edit: Option<ClipEdit>) -> Result<Sound> {
    slowly(handle, move |app| app.apply_edit(&id, edit)).await
}

#[command]
pub async fn export_sounds(handle: AppHandle, ids: Vec<Id>, path: PathBuf) -> Result<()> {
    slowly(handle, move |app| app.export_sounds(&ids, &path)).await
}

#[command]
pub async fn share_sounds(
    handle: AppHandle,
    ids: Vec<Id>,
    collection: Option<Id>,
    path: PathBuf,
) -> Result<()> {
    slowly(handle, move |app| {
        app.share_sounds(&ids, collection.as_deref(), &path)
    })
    .await
}

#[command]
pub async fn read_pack(handle: AppHandle, path: PathBuf) -> Result<PackInfo> {
    slowly(handle, move |_| PackInfo::read(&path)).await
}

#[command]
pub async fn add_pack(handle: AppHandle, path: PathBuf) -> Result<AddedPack> {
    slowly(handle, move |app| app.add_pack(&path)).await
}

#[command]
pub async fn reveal_sound(handle: AppHandle, id: Id) -> Result<()> {
    slowly(handle, move |app| {
        tauri_plugin_opener::reveal_item_in_dir(app.source_file(&id)?).map_err(AppError::other)
    })
    .await
}

#[command]
pub async fn add_starter_sounds(handle: AppHandle) -> Result<()> {
    slowly(handle, |app| app.add_starter_sounds()).await
}

/// Copies of sounds that other programs can take. Made when a drag starts, to be there when it
/// leaves the window.
#[command]
pub async fn share_files(handle: AppHandle, ids: Vec<Id>) -> Result<Vec<PathBuf>> {
    slowly(handle, move |app| app.shared_files(&ids)).await
}

#[command]
pub async fn drag_files(handle: AppHandle, files: Vec<PathBuf>) -> Result<bool> {
    share::drag(&handle, files).await
}

#[command]
pub async fn copy_sounds(handle: AppHandle, ids: Vec<Id>) -> Result<()> {
    slowly(handle, move |app| share::copy(&app.shared_files(&ids)?)).await
}

#[command]
pub async fn restore_original(handle: AppHandle, id: Id) -> Result<Sound> {
    slowly(handle, move |app| app.restore_original(&id)).await
}
