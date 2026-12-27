//! The strong noise filter. Its neural network is larger than the rest of Yapdeck, so only those who
//! choose it download it. The library is `crates/strong` of this repository.

use super::{
    install::{parse, unpack, verify, Update},
    newest, Tools,
};
use crate::{net::Http, SourceError};
use std::path::{Path, PathBuf};

/// The release that carries the files. They only change together with [`VERSION`].
const RELEASE: &str = "https://github.com/Maxi23-1/yapdeck/releases/download/v0.3.0";
const VERSION: &str = "1";
const MAX_BYTES: u64 = 60 * 1024 * 1024;

/// Published file, library inside it, and the pinned SHA-256 of the file.
#[cfg(all(windows, target_arch = "x86_64"))]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-strong-filter-windows.zip",
    "381b81f79ae004d3b98dab3d63d1aaca340bed92ca35d824619f95e1f2c8d3af",
));
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-strong-filter-macos-aarch64.zip",
    "4deb83dd611f7b58fa3c06ae4da23ff0a3e1bac54cc3a69e2aa69d8c3bf63950",
));
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-strong-filter-macos-x86_64.zip",
    "318eb75e08289e21ecc9fc72f9e332fa9e7265a2b4ce4f0b48fd30ceb766dc37",
));
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-strong-filter-linux.zip",
    "6e161010b36de525bdc0385c9dc8e7d86f17d89982b39b28ed033326818eda20",
));
#[cfg(not(any(
    all(windows, target_arch = "x86_64"),
    target_os = "macos",
    all(target_os = "linux", target_arch = "x86_64")
)))]
const FILE: Option<(&str, &str)> = None;

#[cfg(windows)]
const LIBRARY: &str = "yapdeck_strong.dll";
#[cfg(target_os = "macos")]
const LIBRARY: &str = "libyapdeck_strong.dylib";
#[cfg(not(any(windows, target_os = "macos")))]
const LIBRARY: &str = "libyapdeck_strong.so";

/// The library in this tools folder, if it was downloaded.
pub(crate) fn find(tools: &Path) -> Option<PathBuf> {
    newest(&tools.join("strong"), LIBRARY).map(|tool| tool.path)
}

impl Tools {
    /// Downloads the library unless it is there. `check` says whether this computer can load it.
    pub async fn install_strong_filter(
        &self,
        http: &Http,
        progress: &(dyn Fn(f32) + Send + Sync),
        check: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<PathBuf, SourceError> {
        let _one_at_a_time = self.installing.lock().await;
        if let Some(update) = Update::new(self.root.join("strong"), VERSION, LIBRARY)? {
            let (file, expected) =
                FILE.ok_or_else(|| SourceError::Unsupported("this processor".into()))?;
            let archive = update.staging.join("download.zip");
            let url = parse(&format!("{RELEASE}/{file}"))?;
            let hash = http.open(&url).await?.save(&archive, MAX_BYTES, progress);
            verify(&hash.await?, expected)?;
            let staging = update.staging.clone();
            tokio::task::spawn_blocking(move || unpack(&archive, &staging))
                .await
                .map_err(|error| SourceError::Io(error.to_string()))??;
            check(&update.staging.join(LIBRARY))?;
            update.settle().await?;
        }
        progress(1.0);
        find(&self.root).ok_or(SourceError::NotFound)
    }
}
