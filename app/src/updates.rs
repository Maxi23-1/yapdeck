use crate::{
    app::{self, App},
    error::{AppError, Result},
};
use serde::Serialize;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};

/// Stands in `tauri.conf.json` until releases are signed.
const NO_KEY: &str = "REPLACE_WITH_UPDATER_PUBLIC_KEY";
const FIRST_LOOK: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug, Serialize)]
pub struct Available {
    version: String,
    notes: String,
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
    Ok(find(handle).await?.as_ref().map(Available::from))
}

pub async fn install(handle: &AppHandle) -> Result<()> {
    let update = find(handle).await?.ok_or_else(AppError::not_found)?;
    update
        .download_and_install(|_, _| (), || ())
        .await
        .map_err(AppError::other)?;
    handle.restart()
}

/// Looks once a day while the user wants that.
pub fn watch(handle: AppHandle) {
    if !is_configured(&handle) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_LOOK).await;
        loop {
            let wanted = app::with(&handle, |app| app.settings().check_updates);
            // Without a connection there will be another chance tomorrow.
            if let (true, Ok(Some(update))) = (wanted, check(&handle).await) {
                app::with(&handle, |app| app.announce_update(update));
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}
