use super::{slowly, Yapdeck};
use crate::{
    error::{AppError, Result},
    mic::{Bypass, MicCheck, MicStatus},
    mixer::MixerState,
    model::{Collection, Playlist, Quick, Settings, Sound, Voice},
    patch::Patch,
    paths::{folder_size, is_portable},
    profiles::{running_programs as list_programs, Program},
    queue::QueueState,
    remote::RemoteInfo,
    timing,
    updates::{self, Available},
    util::lock,
    voices::VoiceState,
};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{command, AppHandle};
use yapdeck_dsp::{ClipPreset, EffectSpec};
use yapdeck_engine::DeviceList;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    version: &'static str,
    platform: &'static str,
    sounds: Vec<Sound>,
    collections: Vec<Collection>,
    playlists: Vec<Playlist>,
    queue: QueueState,
    voices: Vec<Voice>,
    effects: &'static [EffectSpec],
    clip_presets: &'static [ClipPreset],
    settings: Settings,
    devices: DeviceList,
    mic: MicStatus,
    voice: VoiceState,
    quick: Quick,
    mixer: MixerState,
    update: Option<Available>,
    /// Everything is next to the program, which the user updates by hand.
    portable: bool,
    /// Somebody measures how long the start takes.
    timing: bool,
}

#[command]
pub async fn boot(handle: AppHandle) -> Result<Boot> {
    slowly(handle, |app| {
        // On Windows the list is kept up to date. While the first look at the system is still going
        // on, the window shows everything else and asks for it afterwards.
        if cfg!(not(windows)) {
            app.refresh_devices();
        }
        let library = lock(&app.library).clone();
        Ok(Boot {
            version: env!("CARGO_PKG_VERSION"),
            platform: std::env::consts::OS,
            sounds: library.sounds,
            collections: library.collections,
            playlists: library.playlists,
            queue: app.queue_state(),
            voices: lock(&app.voices).all(),
            effects: yapdeck_dsp::catalog(),
            clip_presets: yapdeck_dsp::clip_presets(),
            settings: app.settings(),
            devices: app.mic.devices(),
            mic: app.mic_status(),
            voice: app.voice_state(),
            quick: lock(&app.live_voice).quick,
            mixer: app.mixer_state(),
            update: app.updates.found(),
            portable: is_portable(),
            timing: timing::is_on(),
        })
    })
    .await
}

/// A step of the page and when it was reached, in milliseconds since 1970.
#[command]
pub fn mark_time(step: String, at: u64) {
    timing::mark_at(&step, at);
}

#[command]
pub fn update_settings(app: Yapdeck, patch: Patch) -> Result<Settings> {
    app.patch_settings(&patch)
}

#[command]
pub async fn devices(handle: AppHandle) -> Result<DeviceList> {
    slowly(handle, |app| {
        app.refresh_devices();
        Ok(app.mic.devices())
    })
    .await
}

#[command]
pub fn watch_mic(app: Yapdeck, on: bool) {
    app.engine.watch_mic(on);
}

#[command]
pub async fn mic_status(handle: AppHandle) -> Result<MicStatus> {
    slowly(handle, |app| Ok(app.refresh_mic())).await
}

#[command]
pub async fn attach_mic(handle: AppHandle) -> Result<MicStatus> {
    slowly(handle, |app| app.attach_mic()).await
}

#[command]
pub async fn check_mic(handle: AppHandle) -> Result<MicCheck> {
    slowly(handle, |app| Ok(app.check_mic())).await
}

/// Which program records and gets nothing from Yapdeck, if there is one.
#[command]
pub async fn find_bypass(handle: AppHandle) -> Result<Option<Bypass>> {
    slowly(handle, |app| Ok(app.find_bypass())).await
}

/// Opens the voice settings of Discord, in Discord.
#[command]
pub async fn open_discord(handle: AppHandle) -> Result<()> {
    slowly(handle, |_| {
        tauri_plugin_opener::open_url("discord://-/settings/voice", None::<&str>)
            .map_err(AppError::other)
    })
    .await
}

#[command]
pub async fn detach_mic(handle: AppHandle) -> Result<MicStatus> {
    slowly(handle, |app| app.detach_mic()).await
}

#[command]
pub fn take_opened(app: Yapdeck) -> Vec<PathBuf> {
    std::mem::take(&mut lock(&app.opened))
}

#[command]
pub fn suspend_hotkeys(app: Yapdeck, on: bool) {
    app.suspend_hotkeys(on);
}

#[command]
pub async fn running_programs(handle: AppHandle) -> Result<Vec<Program>> {
    slowly(handle, |_| Ok(list_programs())).await
}

#[command]
pub fn remote_info(app: Yapdeck) -> Result<RemoteInfo> {
    app.remote_info()
}

#[command]
pub fn reset_remote_key(app: Yapdeck) -> Result<RemoteInfo> {
    app.reset_remote_key()
}

/// Sizes in bytes.
#[derive(Serialize)]
pub struct Storage {
    sounds: u64,
    cache: u64,
    path: PathBuf,
}

#[command]
pub async fn storage(handle: AppHandle) -> Result<Storage> {
    slowly(handle, |app| {
        Ok(Storage {
            sounds: folder_size(&app.paths.sounds()),
            cache: folder_size(&app.paths.cache()) + folder_size(&app.paths.bin()),
            path: app.paths.root.clone(),
        })
    })
    .await
}

#[command]
pub async fn clear_cache(handle: AppHandle) -> Result<()> {
    slowly(handle, |app| app.clear_cache()).await
}

#[command]
pub async fn open_folder(handle: AppHandle) -> Result<()> {
    slowly(handle, |app| {
        tauri_plugin_opener::open_path(&app.paths.root, None::<&str>).map_err(AppError::other)
    })
    .await
}

#[command]
pub async fn export_backup(handle: AppHandle, path: PathBuf) -> Result<()> {
    slowly(handle, move |app| app.export_backup(&path)).await
}

#[command]
pub async fn import_backup(handle: AppHandle, path: PathBuf) -> Result<()> {
    slowly(handle, move |app| app.import_backup(&path)).await
}

#[command]
pub async fn check_update(handle: AppHandle) -> Result<Option<Available>> {
    updates::check(&handle).await
}

#[command]
pub async fn install_update(handle: AppHandle) -> Result<()> {
    updates::install(&handle).await
}

/// Only web pages: anything else could start a program.
#[command]
pub async fn open_url(handle: AppHandle, url: String) -> Result<()> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(AppError::unsupported("this kind of link"));
    }
    slowly(handle, move |_| {
        tauri_plugin_opener::open_url(url, None::<&str>).map_err(AppError::other)
    })
    .await
}
