//! The strong noise filter comes as a separate download, for those who choose it.

use crate::{
    app::{self, App},
    error::Result,
    model::NoiseFilter,
};
use std::time::Duration;
use tauri::AppHandle;
use yapdeck_engine::{check_strong_filter, set_strong_filter};

/// Lets the start of the app and of the computer pass.
const SETTLING: Duration = Duration::from_secs(8);

impl App {
    pub fn has_strong_filter(&self) -> bool {
        yapdeck_sources::strong_filter(&self.paths.root).is_some()
    }

    /// Tells the engine where the filter is. Whoever chose it when it was still part of the app gets
    /// it now.
    pub fn prepare_strong_filter(&self) {
        if let Some(library) = yapdeck_sources::strong_filter(&self.paths.root) {
            set_strong_filter(library);
        } else if self.settings().noise_filter == NoiseFilter::Strong {
            let handle = self.handle.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(SETTLING).await;
                // Without a connection the next start tries again.
                let _ = install(&handle).await;
            });
        }
    }
}

pub async fn install(handle: &AppHandle) -> Result<()> {
    let sources = app::with(handle, |app| app.sources().clone());
    let progress = |done| app::with(handle, |app| app.announce_filter(done));
    let library = sources
        .install_strong_filter(progress, check_strong_filter)
        .await?;
    set_strong_filter(library);
    app::with(handle, |app| app.engine.reload_noise_filter());
    Ok(())
}
