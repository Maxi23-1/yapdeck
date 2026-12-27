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
    "0000000000000000000000000000000000000000000000000000000000000000",
));
#[cfg(target_os = "macos")]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-strong-filter-macos.zip",
    "0000000000000000000000000000000000000000000000000000000000000000",
));
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-strong-filter-linux.zip",
    "0000000000000000000000000000000000000000000000000000000000000000",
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
