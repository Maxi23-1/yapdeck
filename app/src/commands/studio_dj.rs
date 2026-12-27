use super::slowly;
use crate::{
    error::Result,
    mashup::Names as MashupNames,
    studio_dj::{DropDone, MixDone, Piece},
    util::Id,
};
use tauri::{command, AppHandle};
use yapdeck_studio::{
    dj::{Drop, Join, Moment, Names},
    Media, Project,
};

/// Mixes songs into each other. The project that comes back is not open yet.
#[command]
pub async fn studio_mix(
    handle: AppHandle,
    project: Project,
    row: Vec<Id>,
    joins: Vec<Join>,
    names: Names,
) -> Result<MixDone> {
    slowly(handle, move |app| {
        app.studio_mix(project, &row, &joins, &names)
    })
    .await
}

#[command]
pub async fn studio_drop(
    handle: AppHandle,
    project: Project,
    wish: Drop,
    names: Names,
) -> Result<DropDone> {
    slowly(handle, move |app| app.studio_drop(project, &wish, &names)).await
}

#[command]
pub async fn studio_moments(handle: AppHandle) -> Result<Vec<Moment>> {
    slowly(handle, |app| app.studio_moments()).await
}

#[command]
pub async fn studio_guests(handle: AppHandle, media: Vec<Media>) -> Result<Vec<Id>> {
    slowly(handle, move |app| app.studio_guests(&media)).await
}

/// `None` if it was cancelled.
#[command]
pub async fn studio_split(handle: AppHandle, media: Media) -> Result<Option<Vec<Piece>>> {
    slowly(handle, move |app| app.studio_split(&media)).await
}

#[command]
pub async fn studio_take_mashup(
    handle: AppHandle,
    names: MashupNames,
    fresh: bool,
) -> Result<Project> {
    slowly(handle, move |app| app.studio_take_mashup(names, fresh)).await
}
