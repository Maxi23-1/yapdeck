//! What takes songs apart: a neural network and the library that runs it. Together they are larger
//! than Yapdeck, so only those who use it download them. `crates/stems` loads them.

use super::{
    install::{parse, unpack, verify, Update},
    newest, Tools,
};
use crate::{
    net::{hash, Http},
    SourceError,
};
use std::{
    fmt::Display,
    fs, io,
    path::{Path, PathBuf},
};

/// The release that carries the files. They only change together with [`VERSION`].
const RELEASE: &str = "https://github.com/Maxi23-1/yapdeck/releases/download/v0.4.0";
const VERSION: &str = "1";
const MAX_BYTES: u64 = 60 * 1024 * 1024;
const FOLDER: &str = "stems";
/// In every download, whatever the system.
const NETWORK: &str = "scnet.onnx";
/// Beginning of the names of libraries that were in use when they had to go.
const OLD: &str = ".old-";

/// Published file and its pinned SHA-256.
#[cfg(all(windows, target_arch = "x86_64"))]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-stems-windows.zip",
    "b3fed637365634c546c59c7dd1fbdd906f889c80e3239c5e7cfea40749f00f19",
));
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-stems-macos-aarch64.zip",
    "42c7dcf222d9ccf3424c53a1ed872871e33f2539fa4d51388cb26d2d36fd4efe",
));
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-stems-macos-x86_64.zip",
    "ff0fb914c1ec983e9042d895dc1026efe41e6a554aa46cdee06029aced11ea0f",
));
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const FILE: Option<(&str, &str)> = Some((
    "yapdeck-stems-linux.zip",
    "b3a7c8e9bdbbb40e2cf1984820687d8d5d3b9ec7da88f01792329b037228a613",
));
#[cfg(not(any(
    all(windows, target_arch = "x86_64"),
    target_os = "macos",
    all(target_os = "linux", target_arch = "x86_64")
)))]
const FILE: Option<(&str, &str)> = None;

/// The folder with the library and the network, if they were downloaded.
pub(crate) fn find(tools: &Path) -> Option<PathBuf> {
    let network = newest(&tools.join(FOLDER), NETWORK)?.path;
    network.parent().map(Path::to_owned)
}

/// A library that is in use can be moved but not deleted. It goes the next time this runs.
pub(crate) fn remove(tools: &Path) -> io::Result<()> {
    let folder = tools.join(FOLDER);
    if !folder.exists() || fs::remove_dir_all(&folder).is_ok() {
        return Ok(());
    }
    for version in fs::read_dir(&folder)? {
        let version = version?.path();
        if !version.is_dir() {
            continue;
        }
        for file in fs::read_dir(&version)? {
            let file = file?.path();
            if fs::remove_file(&file).is_err() {
                let mut places = (0..).map(|n| folder.join(format!("{OLD}{n}")));
                let free = places.find(|place| !place.exists());
                fs::rename(&file, free.expect("the numbers do not run out"))?;
            }
        }
        fs::remove_dir(&version)?;
    }
    Ok(())
}

impl Tools {
    /// Downloads both unless they are there. `check` says whether this computer can use them.
    /// `local` is a file, or a folder with the files of all systems, to use instead of the release.
    pub async fn install_stems<E: Display>(
        &self,
        http: &Http,
        local: Option<PathBuf>,
        progress: &(dyn Fn(f32) + Send + Sync),
        check: impl FnOnce(&Path) -> Result<(), E> + Send + 'static,
    ) -> Result<PathBuf, SourceError> {
        let _one_at_a_time = self.installing.lock().await;
        if let Some(update) = Update::new(self.root.join(FOLDER), VERSION, NETWORK)? {
            let (file, expected) =
                FILE.ok_or_else(|| SourceError::Unsupported("this processor".into()))?;
            let archive = update.staging.join("download.zip");
            let actual = match local {
                Some(local) => {
                    let source = if local.is_dir() {
                        local.join(file)
                    } else {
                        local
                    };
                    let bytes = tokio::fs::read(source).await?;
                    tokio::fs::write(&archive, &bytes).await?;
                    hash(&bytes)
                }
                None => {
                    let url = parse(&format!("{RELEASE}/{file}"))?;
                    let answer = http.open(&url).await?;
                    answer.save(&archive, MAX_BYTES, progress).await?
                }
            };
            verify(&actual, expected)?;
            let staging = update.staging.clone();
            let ready = tokio::task::spawn_blocking(move || {
                unpack(&archive, &staging)?;
                check(&staging).map_err(|error| SourceError::Other(error.to_string()))
            });
            ready
                .await
                .map_err(|error| SourceError::Io(error.to_string()))??;
            update.settle().await?;
        }
        progress(1.0);
        find(&self.root).ok_or(SourceError::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;
    use std::convert::Infallible;

    fn put(folder: &Path, name: &str) {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(name), "").unwrap();
    }

    #[test]
    fn finds_and_removes_the_download() {
        let dir = TempDir::new("stems");
        let version = dir.path().join("stems/1");
        assert_eq!(find(dir.path()), None);
        remove(dir.path()).unwrap();
        put(&version, "library");
        assert_eq!(find(dir.path()), None);
        put(&version, NETWORK);
        assert_eq!(find(dir.path()), Some(version));
        remove(dir.path()).unwrap();
        assert!(!dir.path().join("stems").exists());
    }

    #[cfg(windows)]
    #[test]
    fn removes_a_library_that_is_in_use() {
        use std::os::windows::ffi::OsStrExt;
        extern "system" {
            fn LoadLibraryW(path: *const u16) -> isize;
            fn FreeLibrary(library: isize) -> i32;
        }
        let dir = TempDir::new("stems-in-use");
        let version = dir.path().join("stems/1");
        put(&version, NETWORK);
        let library = version.join("library.dll");
        fs::copy("C:/Windows/System32/version.dll", &library).unwrap();
        let path: Vec<u16> = library.as_os_str().encode_wide().chain([0]).collect();
        let handle = unsafe { LoadLibraryW(path.as_ptr()) };
        assert_ne!(handle, 0);

        remove(dir.path()).unwrap();
        assert_eq!(find(dir.path()), None);
        // It can be installed again right away.
        assert!(!version.exists());
        assert!(dir.path().join("stems/.old-0").exists());
        assert_ne!(unsafe { FreeLibrary(handle) }, 0);
        remove(dir.path()).unwrap();
        assert!(!dir.path().join("stems").exists());
    }

    #[tokio::test]
    async fn refuses_a_damaged_download() {
        let dir = TempDir::new("stems-damaged");
        let file = dir.path().join("file.zip");
        fs::write(&file, "not the right one").unwrap();
        let tools = Tools::new(dir.path().join("tools"));
        let check = |_: &Path| -> Result<(), Infallible> { panic!("nothing to check") };
        let http = Http::new();
        let result = tools.install_stems(&http, Some(file), &|_| (), check).await;
        assert!(result.is_err());
        assert_eq!(find(&tools.root), None);
    }

    /// With `YAPDECK_STEMS_SOURCE`, a folder with the files of the release.
    #[tokio::test]
    #[ignore]
    async fn installs_the_download() {
        let local = std::env::var_os("YAPDECK_STEMS_SOURCE").expect("where the files are");
        let dir = TempDir::new("stems-install");
        let tools = Tools::new(dir.path().to_owned());
        let check = |folder: &Path| -> Result<(), io::Error> {
            fs::metadata(folder.join("LICENSE-SCNet.txt")).map(drop)
        };
        let installed = tools
            .install_stems(&Http::new(), Some(local.into()), &|_| (), check)
            .await
            .unwrap();
        assert_eq!(find(dir.path()), Some(installed));
    }
}
