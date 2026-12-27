use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::Url;

use super::{newest, parse_version, system, versions, Tools};
use crate::net::Http;
use crate::{SourceError, ToolsStatus};

const RELEASES: &str = "https://github.com/yt-dlp/yt-dlp-nightly-builds/releases";
const QUICKJS: &str = "https://github.com/quickjs-ng/quickjs/releases/download";
const QUICKJS_VERSION: &str = "0.19.0";
const MAX_BYTES: u64 = 150 * 1024 * 1024;
/// Share of the progress bar for yt-dlp; QuickJS is a tenth of its size.
const YTDLP_SHARE: f32 = 0.93;

/// Published file, program inside our folder and, for QuickJS, the pinned SHA-256.
///
/// yt-dlp uses the unpacked builds: the single-file ones unpack themselves on every start, which
/// costs about two seconds each time.
macro_rules! platform {
    ($ytdlp:literal, $program:literal, $quickjs:literal, $hash:literal) => {
        const YTDLP_ARCHIVE: &str = $ytdlp;
        pub(super) const YTDLP_PROGRAM: &str = $program;
        const QUICKJS_FILE: &str = $quickjs;
        const QUICKJS_SHA256: &str = $hash;
    };
}

#[cfg(all(windows, target_arch = "x86_64"))]
platform!(
    "yt-dlp_win.zip",
    "yt-dlp.exe",
    "qjs-windows-x86_64.exe",
    "b1315b129faab4fd7fa466946289f33446917476e86cbb5ad523124318e6628c"
);
// There is no ARM build of QuickJS for Windows. Windows 10 on ARM only emulates 32-bit programs.
#[cfg(all(windows, target_arch = "aarch64"))]
platform!(
    "yt-dlp_win_arm64.zip",
    "yt-dlp_arm64.exe",
    "qjs-windows-x86.exe",
    "316e9105a7d31a203a008443d495477e8dea749ad646bf35ded6165887b198b8"
);
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
platform!(
    "yt-dlp_macos.zip",
    "yt-dlp_macos",
    "qjs-darwin-x86_64",
    "e1238931b00aa6957cd47d87708d01004c316be42e35bc973e54b519f75ea0a1"
);
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
platform!(
    "yt-dlp_macos.zip",
    "yt-dlp_macos",
    "qjs-darwin-arm64",
    "7d5cb645b74e3c3f69b5b3b1c0467851d8d6e597c6edff12f60492a5af09e662"
);
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
platform!(
    "yt-dlp_linux.zip",
    "yt-dlp_linux",
    "qjs-linux-x86_64",
    "a3ccc5e977de30b9441a9100fa07479f2e307330d9df6cd62dec0ea7e14393cb"
);
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
platform!(
    "yt-dlp_linux_aarch64.zip",
    "yt-dlp_linux_aarch64",
    "qjs-linux-aarch64",
    "c2169b136a273bd2663285eced4f6a192ed2d1786bc29e3e24b723dbd4ddbf12"
);

#[cfg(windows)]
pub(super) const QUICKJS_PROGRAM: &str = "qjs.exe";
#[cfg(not(windows))]
pub(super) const QUICKJS_PROGRAM: &str = "qjs";

impl Tools {
    /// Installs or updates both tools. Files are only downloaded when there is a newer version.
    pub async fn install(
        &self,
        http: &Http,
        progress: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<ToolsStatus, SourceError> {
        let _one_at_a_time = self.installing.lock().await;
        self.install_quickjs(http, &|part| progress(part * (1.0 - YTDLP_SHARE)))
            .await?;
        self.install_ytdlp(http, &|part| {
            progress(1.0 - YTDLP_SHARE + part * YTDLP_SHARE)
        })
        .await?;
        *self.lock() = None;
        progress(1.0);
        Ok(self.status().await)
    }

    async fn install_quickjs(
        &self,
        http: &Http,
        progress: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<(), SourceError> {
        let update = Update::new(self.root.join("quickjs"), QUICKJS_VERSION, QUICKJS_PROGRAM)?;
        let Some(update) = update else { return Ok(()) };
        let url = parse(&format!("{QUICKJS}/v{QUICKJS_VERSION}/{QUICKJS_FILE}"))?;
        let program = update.staging.join(QUICKJS_PROGRAM);
        let hash = http.open(&url).await?.save(&program, MAX_BYTES, progress);
        verify(&hash.await?, QUICKJS_SHA256)?;
        make_executable(&program)?;
        update.finish().await
    }

    async fn install_ytdlp(
        &self,
        http: &Http,
        progress: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<(), SourceError> {
        // Redirects to /releases/tag/<version>. Pinning the version here keeps the checksums and
        // the archive from the same release even if a new one appears meanwhile.
        let latest = http.open(&parse(&format!("{RELEASES}/latest"))?).await?;
        let version = latest
            .url()
            .path_segments()
            .and_then(|mut parts| parts.next_back());
        let version = version
            .filter(|version| parse_version(version).is_some())
            .ok_or_else(|| SourceError::Changed("github.com".into()))?
            .to_owned();
        drop(latest);

        let update = Update::new(self.root.join("yt-dlp"), &version, YTDLP_PROGRAM)?;
        let Some(update) = update else { return Ok(()) };
        let base = format!("{RELEASES}/download/{version}");
        let sums = http.text(&parse(&format!("{base}/SHA2-256SUMS"))?).await?;
        let expected = checksum(&sums, YTDLP_ARCHIVE)
            .ok_or_else(|| SourceError::Changed("yt-dlp checksums".into()))?;
        let archive = update.staging.join("download.zip");
        let url = parse(&format!("{base}/{YTDLP_ARCHIVE}"))?;
        let hash = http.open(&url).await?.save(&archive, MAX_BYTES, progress);
        verify(&hash.await?, expected)?;

        let staging = update.staging.clone();
        tokio::task::spawn_blocking(move || unpack(&archive, &staging))
            .await
            .map_err(|error| SourceError::Io(error.to_string()))??;
        update.finish().await
    }
}

/// A version being prepared. Dropping it before `finish` leaves the installed one as it was.
pub(super) struct Update {
    folder: PathBuf,
    version: String,
    program: &'static str,
    pub staging: PathBuf,
}

impl Update {
    /// `None` when this version or a newer one is already in place.
    pub fn new(
        folder: PathBuf,
        version: &str,
        program: &'static str,
    ) -> Result<Option<Self>, SourceError> {
        let installed = newest(&folder, program).and_then(|tool| parse_version(&tool.version));
        if installed >= parse_version(version) {
            return Ok(None);
        }
        let staging = folder.join(format!(".new-{version}"));
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir_all(&staging)?;
        Ok(Some(Self {
            folder,
            version: version.to_owned(),
            program,
            staging,
        }))
    }

    async fn finish(self) -> Result<(), SourceError> {
        // An antivirus or a missing system library shows up here, before the old copy is retired.
        if system::version_of(&self.staging.join(self.program))
            .await
            .is_none()
        {
            return Err(SourceError::Other(format!("{} does not run", self.program)));
        }
        self.settle().await
    }

    /// Puts the new version in place.
    pub(super) async fn settle(self) -> Result<(), SourceError> {
        let target = self.folder.join(&self.version);
        let _ = fs::remove_dir_all(&target);
        // An antivirus may still be looking at the program that just ran.
        let mut attempts = 10;
        while let Err(error) = fs::rename(&self.staging, &target) {
            attempts -= 1;
            if attempts == 0 {
                return Err(error.into());
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        // The previous version stays as a fallback. Files in use survive until the next update.
        for (_, old) in versions(&self.folder).into_iter().skip(2) {
            let _ = fs::remove_dir_all(old);
        }
        Ok(())
    }
}

impl Drop for Update {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.staging);
    }
}

pub(super) fn unpack(archive: &Path, folder: &Path) -> Result<(), SourceError> {
    let broken = |error: zip::result::ZipError| SourceError::Io(error.to_string());
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?).map_err(broken)?;
    zip.extract(folder).map_err(broken)?;
    drop(zip);
    fs::remove_file(archive)?;
    Ok(())
}

/// Looks a file up in the output format of `sha256sum`.
fn checksum<'a>(sums: &'a str, file: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (name.trim_start_matches([' ', '*']).trim_end() == file && hash.len() == 64).then_some(hash)
    })
}

pub(super) fn verify(actual: &str, expected: &str) -> Result<(), SourceError> {
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(SourceError::Other(
            "the download is damaged (wrong checksum)".into(),
        ))
    }
}

pub(super) fn parse(url: &str) -> Result<Url, SourceError> {
    crate::net::parse_public(url)
}

#[cfg(unix)]
fn make_executable(program: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(program, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_program: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn reads_checksums() {
        let hash = "ab".repeat(32);
        let sums = format!("{hash}  tool.zip\n{} *tool\nshort  bad\n", "cd".repeat(32));
        assert_eq!(checksum(&sums, "tool.zip"), Some(hash.as_str()));
        assert_eq!(checksum(&sums, "tool"), Some("cd".repeat(32).as_str()));
        assert_eq!(checksum(&sums, "bad"), None);
        assert_eq!(checksum(&sums, "missing"), None);
        assert!(verify(&hash.to_uppercase(), &hash).is_ok());
        assert!(verify("", &hash).is_err());
    }

    #[test]
    fn a_failed_update_keeps_the_installed_version() {
        let dir = TempDir::new("update");
        let folder = dir.path().to_owned();
        fs::create_dir(folder.join("1.0")).unwrap();
        fs::write(folder.join("1.0/tool"), "").unwrap();

        assert!(Update::new(folder.clone(), "1.0", "tool")
            .unwrap()
            .is_none());
        assert!(Update::new(folder.clone(), "0.9", "tool")
            .unwrap()
            .is_none());
        let update = Update::new(folder.clone(), "1.1", "tool").unwrap().unwrap();
        fs::write(update.staging.join("tool"), "half").unwrap();
        drop(update);
        assert_eq!(newest(&folder, "tool").unwrap().version, "1.0");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }
}
