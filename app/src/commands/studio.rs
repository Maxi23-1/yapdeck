use super::{slowly, Yapdeck};
use crate::{
    error::Result,
    model::{AddOptions, Sound},
    studio::{AddMedia, Beats, Copied, Loudness, Making, ProjectInfo, Tool},
    util::Id,
};
use std::path::PathBuf;
use tauri::{command, ipc::Response, AppHandle};
use yapdeck_studio::{Media, Project, Region};

fn region(from: Option<f64>, to: Option<f64>, looped: bool) -> Option<Region> {
    let (from, to) = (from?, to?);
    Some(Region { from, to, looped })
}

#[command]
pub async fn studio_current(handle: AppHandle) -> Result<Option<Project>> {
    slowly(handle, |app| app.current_project()).await
}

#[command]
pub async fn studio_new(handle: AppHandle, sound: Option<Id>) -> Result<Project> {
    slowly(handle, move |app| app.new_project(sound.as_deref())).await
}

#[command]
pub async fn studio_open(handle: AppHandle, id: Id) -> Result<Project> {
    slowly(handle, move |app| app.open_project(&id)).await
}

#[command]
pub fn studio_set(app: Yapdeck, project: Project) -> Result<()> {
    app.set_project(project)
}

#[command]
pub async fn studio_projects(handle: AppHandle) -> Result<Vec<ProjectInfo>> {
    slowly(handle, |app| Ok(app.list_projects())).await
}

#[command]
pub async fn studio_delete(handle: AppHandle, id: Id) -> Result<()> {
    slowly(handle, move |app| app.delete_project(&id)).await
}

#[command]
pub async fn studio_add(handle: AppHandle, from: AddMedia) -> Result<Media> {
    slowly(handle, move |app| app.add_media(from)).await
}

#[command]
pub async fn studio_overview(handle: AppHandle, media: Id) -> Result<Response> {
    slowly(handle, move |app| {
        app.media_overview(&media).map(Response::new)
    })
    .await
}

#[command]
pub async fn studio_detail(
    handle: AppHandle,
    media: Id,
    from: f64,
    to: f64,
    count: usize,
) -> Result<Response> {
    slowly(handle, move |app| {
        app.media_detail(&media, from, to, count).map(Response::new)
    })
    .await
}

#[command]
pub fn studio_play(
    app: Yapdeck,
    at: f64,
    from: Option<f64>,
    to: Option<f64>,
    looped: bool,
    to_others: bool,
) -> Result<()> {
    app.play_project(at, region(from, to, looped), to_others)
}

#[command]
pub async fn studio_tool(
    handle: AppHandle,
    media: Id,
    from: f64,
    to: f64,
    tool: Tool,
) -> Result<Media> {
    slowly(handle, move |app| app.run_tool(&media, from, to, tool)).await
}

#[command]
pub async fn studio_make(
    handle: AppHandle,
    what: Making,
    seconds: f64,
    hertz: f32,
) -> Result<Media> {
    slowly(handle, move |app| app.make_media(what, seconds, hertz)).await
}

#[command]
pub async fn studio_silences(
    handle: AppHandle,
    media: Id,
    from: f64,
    to: f64,
    below: f32,
    shortest: f64,
) -> Result<Vec<(f64, f64)>> {
    slowly(handle, move |app| {
        app.find_silences(&media, (from, to), below, shortest)
    })
    .await
}

#[command]
pub async fn studio_loudness(handle: AppHandle, media: Id, from: f64, to: f64) -> Result<Loudness> {
    slowly(handle, move |app| app.measure_media(&media, from, to)).await
}

#[command]
pub async fn studio_beats(handle: AppHandle, media: Id) -> Result<Beats> {
    slowly(handle, move |app| app.find_beats(&media)).await
}

#[command]
pub async fn studio_export(
    handle: AppHandle,
    from: Option<f64>,
    to: Option<f64>,
    path: PathBuf,
) -> Result<()> {
    slowly(handle, move |app| {
        app.export_project(region(from, to, false), &path)
    })
    .await
}

#[command]
pub async fn studio_save(
    handle: AppHandle,
    sound: Option<Id>,
    options: AddOptions,
) -> Result<Sound> {
    slowly(handle, move |app| app.save_sound(sound.as_deref(), options)).await
}

#[command]
pub async fn studio_share(handle: AppHandle, clips: Project) -> Result<PathBuf> {
    slowly(handle, move |app| app.share_clips(clips)).await
}

#[command]
pub async fn studio_copy(handle: AppHandle, clips: Project) -> Result<()> {
    slowly(handle, move |app| app.copy_clips(clips)).await
}

#[command]
pub async fn studio_clipboard(handle: AppHandle) -> Result<Copied> {
    slowly(handle, |app| Ok(app.clipboard())).await
}
