use crate::error::Result;
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

/// Points the app at another data folder, for tests and portable use.
const OVERRIDE: &str = "YAPDECK_DATA_DIR";

/// Another data folder is another Yapdeck, which may run next to the usual one.
pub fn instance_name(identifier: &str) -> String {
    match std::env::var_os(OVERRIDE) {
        Some(root) => {
            let mut hasher = DefaultHasher::new();
            root.hash(&mut hasher);
            format!("{identifier}.{:x}", hasher.finish())
        }
        None => identifier.to_owned(),
    }
}

pub struct Paths {
    pub root: PathBuf,
    /// Set only for an overridden data folder; otherwise the system decides.
    pub browser: Option<PathBuf>,
}

impl Paths {
    pub fn new(app: &AppHandle) -> Result<Self> {
        let paths = match std::env::var_os(OVERRIDE) {
            Some(root) => Self {
                browser: Some(Path::new(&root).join("browser")),
                root: root.into(),
            },
            None => Self {
                root: app.path().data_dir()?.join("Yapdeck"),
                browser: None,
            },
        };
        fs::create_dir_all(paths.sounds())?;
        paths.empty_temporary()?;
        Ok(paths)
    }

    pub fn library(&self) -> PathBuf {
        self.root.join("library.json")
    }

    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn voices(&self) -> PathBuf {
        self.root.join("voices.json")
    }

    pub fn window(&self) -> PathBuf {
        self.root.join("window.json")
    }

    pub fn sounds(&self) -> PathBuf {
        self.root.join("sounds")
    }

    /// What was made in the sound editor, a folder for each project.
    pub fn projects(&self) -> PathBuf {
        self.root.join("projects")
    }

    /// Deleted sounds, until the app closes.
    pub fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    /// Drafts, previews and downloads on their way to the library.
    pub fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }

    /// Decoded audio of the sound editor, the one thing in the cache that outlives the app. The
    /// number goes up when the files change, and with it the old ones go.
    pub fn decoded(&self) -> PathBuf {
        self.cache().join("editor-2")
    }

    /// Runs on start as well as on exit, in case the last run ended badly.
    pub fn empty_temporary(&self) -> io::Result<()> {
        for folder in [self.cache(), self.bin()] {
            fs::create_dir_all(&folder)?;
            for entry in fs::read_dir(&folder)? {
                let path = entry?.path();
                if path == self.decoded() {
                    continue;
                }
                if path.is_dir() {
                    fs::remove_dir_all(path)?;
                } else {
                    fs::remove_file(path)?;
                }
            }
        }
        Ok(())
    }
}

/// Bytes used by a folder and everything in it.
pub fn folder_size(folder: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(data) if data.is_dir() => folder_size(&entry.path()),
            Ok(data) => data.len(),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_decoded_audio_outlives_the_app() {
        let root = std::env::temp_dir().join(format!("yapdeck-test-{}", crate::util::new_id()));
        let paths = Paths {
            root: root.clone(),
            browser: None,
        };
        fs::create_dir_all(paths.decoded()).unwrap();
        fs::create_dir_all(paths.cache().join("share")).unwrap();
        fs::write(paths.decoded().join("a.pcm"), "x").unwrap();
        fs::write(paths.cache().join("draft.mp3"), "x").unwrap();
        paths.empty_temporary().unwrap();
        assert!(paths.decoded().join("a.pcm").exists() && paths.bin().exists());
        assert_eq!(fs::read_dir(paths.cache()).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
