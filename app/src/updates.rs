use crate::{
    app::{self, App},
    error::{AppError, Result},
    paths::is_portable,
    util::lock,
};
use serde::Serialize;
use std::{sync::Mutex, time::Duration};
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};

/// Stands in `tauri.conf.json` until releases are signed.
const NO_KEY: &str = "REPLACE_WITH_UPDATER_PUBLIC_KEY";
/// Where the portable version sends the user, because there the installer would make a second Yapdeck.
const DOWNLOADS: &str = "https://github.com/Maxi23-1/yapdeck/releases/latest";
/// Seconds to wait before each try. The first lets the app start in peace, and the others are for a
/// computer that has only just been switched on and has no connection yet.
const TRIES: [u64; 4] = [2, 20, 60, 300];

#[derive(Clone, Debug, Serialize)]
pub struct Available {
    version: String,
    notes: String,
}

/// What the last look found. Kept because the window is closed most of the time.
#[derive(Default)]
pub struct Updates(Mutex<Option<Available>>);

impl Updates {
    pub fn found(&self) -> Option<Available> {
        lock(&self.0).clone()
    }
}

impl From<&Update> for Available {
    fn from(update: &Update) -> Self {
        Self {
            version: update.version.clone(),
            notes: update.body.clone().unwrap_or_default(),
        }
    }
}

fn is_configured(handle: &AppHandle) -> bool {
    let updater = handle.config().plugins.0.get("updater");
    let key = updater.and_then(|updater| updater["pubkey"].as_str());
    key.is_some_and(|key| !key.is_empty() && key != NO_KEY)
}

/// The newer version, if there is one and this build can be updated at all.
async fn find(handle: &AppHandle) -> Result<Option<Update>> {
    if !is_configured(handle) {
        return Ok(None);
    }
    let closing = handle.clone();
    // On Windows the installer starts and this process ends without the usual farewell.
    let updater = handle
        .updater_builder()
        .on_before_exit(move || app::with(&closing, App::shut_down))
        .build()
        .map_err(AppError::other)?;
    updater.check().await.map_err(AppError::other)
}

pub async fn check(handle: &AppHandle) -> Result<Option<Available>> {
    let found = find(handle).await?.as_ref().map(Available::from);
    app::with(handle, |app| {
        *lock(&app.updates.0) = found.clone();
        app.announce_update();
    });
    Ok(found)
}

pub async fn install(handle: &AppHandle) -> Result<()> {
    if is_portable() {
        return tauri_plugin_opener::open_url(DOWNLOADS, None::<&str>).map_err(AppError::other);
    }
    let update = find(handle).await?.ok_or_else(AppError::not_found)?;
    let mut done = 0;
    let progress = |more: usize, total: Option<u64>| {
        done += more as u64;
        if let Some(total) = total.filter(|total| *total > 0) {
            let fraction = done as f32 / total as f32;
            app::with(handle, |app| app.announce_updating(fraction));
        }
    };
    update
        .download_and_install(progress, || ())
        .await
        .map_err(AppError::other)?;
    handle.restart()
}

/// Looks once whenever the app starts, if the user wants that. Bringing its window back from the tray
/// is not a start.
pub fn look_at_start(handle: AppHandle) {
    if !is_configured(&handle) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        for wait in TRIES {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let wanted = app::with(&handle, |app| app.settings().check_updates);
            if !wanted || check(&handle).await.is_ok() {
                return;
            }
        }
    });
}
