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

    pub fn queue(&self) -> PathBuf {
        self.root.join("queue.json")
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

    /// Runs on start as well as on exit, in case the last run ended badly.
    pub fn empty_temporary(&self) -> io::Result<()> {
        for folder in [self.cache(), self.bin()] {
            match fs::remove_dir_all(&folder) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => fs::create_dir_all(&folder)?,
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
