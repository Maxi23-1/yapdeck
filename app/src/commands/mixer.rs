use super::{slowly, Yapdeck};
use crate::{error::Result, mixer::MixerView};
use tauri::{command, ipc::Response, AppHandle};

/// Polled many times a second while the mixer is on screen.
#[command]
pub async fn mixer(handle: AppHandle) -> Result<MixerView> {
    slowly(handle, |app| Ok(app.mixer_view())).await
}

#[command]
pub fn mute_mic(app: Yapdeck, on: bool) {
    app.mute_mic(Some(on));
}

#[command]
pub fn mute_sounds(app: Yapdeck, on: bool) {
    if app.is_muted() != on {
        app.toggle_mute();
    }
}

#[command]
pub fn set_program_volume(app: Yapdeck, id: String, volume: f32) {
    app.set_program_volume(&id, volume);
}

#[command]
pub fn set_program_muted(app: Yapdeck, id: String, muted: bool) {
    app.set_program_muted(&id, muted);
}

/// `voice` is the id of the voice whose effects to use, or none.
#[command]
pub async fn set_program_effect(
    handle: AppHandle,
    id: String,
    voice: Option<String>,
) -> Result<()> {
    slowly(handle, move |app| {
        app.set_program_effect(&id, voice.as_deref())
    })
    .await
}

#[command]
pub async fn set_program_output(
    handle: AppHandle,
    id: String,
    output: Option<String>,
) -> Result<()> {
    slowly(handle, move |app| {
        app.set_program_output(&id, output.as_deref())
    })
    .await
}

#[command]
pub async fn share_program(
    handle: AppHandle,
    id: String,
    name: String,
    level: Option<f32>,
) -> Result<()> {
    slowly(handle, move |app| app.share_program(&id, &name, level)).await
}

#[command]
pub fn set_master(app: Yapdeck, volume: Option<f32>, muted: Option<bool>) {
    app.set_master(volume, muted);
}

/// A PNG file, or nothing at all.
#[command]
pub async fn program_icon(handle: AppHandle, id: String) -> Result<Response> {
    slowly(handle, move |app| {
        Ok(Response::new(app.program_icon(&id).unwrap_or_default()))
    })
    .await
}
