use crate::error::{AppError, Result};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use tauri::{AppHandle, Manager};

/// Points the app at another data folder, for tests.
const OVERRIDE: &str = "YAPDECK_DATA_DIR";
/// The folder of the portable version, next to the program.
const PORTABLE: &str = "data";

/// Where the portable version keeps everything: next to the program, if there is a file called
/// `portable` or the folder is already there.
fn portable_folder(program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    let marked = ["portable", "portable.txt"]
        .iter()
        .any(|name| folder.join(name).is_file());
    let data = folder.join(PORTABLE);
    (marked || data.is_dir()).then_some(data)
}

/// The data folder of the portable version, if this is it. Only on Windows: an AppImage or an app
/// on a Mac cannot write next to itself.
fn portable() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    let find = || {
        let program = std::env::current_exe().ok().filter(|_| cfg!(windows))?;
        portable_folder(&program)
    };
    FOLDER.get_or_init(find).as_deref()
}

/// A data folder that is not where the system says.
fn own_root() -> Option<PathBuf> {
    let named = std::env::var_os(OVERRIDE).map(PathBuf::from);
    named.or_else(|| portable().map(Path::to_owned))
}

pub fn is_portable() -> bool {
    std::env::var_os(OVERRIDE).is_none() && portable().is_some()
}

/// Another data folder is another Yapdeck, which may run next to the usual one.
pub fn instance_name(identifier: &str) -> String {
    match own_root() {
        Some(root) => {
            let mut hasher = DefaultHasher::new();
            root.as_os_str().hash(&mut hasher);
            format!("{identifier}.{:x}", hasher.finish())
        }
        None => identifier.to_owned(),
    }
}

pub struct Paths {
    pub root: PathBuf,
    /// Set only for a data folder of our own; otherwise the system decides.
    pub browser: Option<PathBuf>,
}

impl Paths {
    pub fn new(app: &AppHandle) -> Result<Self> {
        let own = own_root();
        let paths = Self {
            browser: own.as_ref().map(|root| root.join("browser")),
            root: match own {
                Some(root) => root,
                None => app.path().data_dir()?.join("Yapdeck"),
            },
        };
        paths.prepare().map_err(|error| {
            // The user is told which folder it is.
            AppError::new("io", format!("{}\n{error}", paths.root.display()))
        })?;
        Ok(paths)
    }

    /// Fails if nothing can be written there.
    fn prepare(&self) -> io::Result<()> {
        fs::create_dir_all(self.sounds())?;
        let probe = self.root.join(".writable");
        fs::write(&probe, [])?;
        fs::remove_file(probe)?;
        self.clear_leftovers()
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

    /// Decoded audio of the sound editor. The number goes up when the files change, and with it the
    /// old ones go.
    pub fn decoded(&self) -> PathBuf {
        self.cache().join("editor-2")
    }

    /// Decoded songs of the decks.
    pub fn decks(&self) -> PathBuf {
        self.cache().join("decks-1")
    }

    /// Everything temporary, except for decoded audio, which outlives the app.
    fn leftovers(&self) -> Vec<PathBuf> {
        let kept = [self.decoded(), self.decks()];
        [self.cache(), self.bin()]
            .iter()
            .flat_map(|folder| fs::read_dir(folder).into_iter().flatten().flatten())
            .map(|entry| entry.path())
            .filter(|path| !kept.contains(path))
            .collect()
    }

    /// What a run that ended badly left behind. That may be gigabytes, so it is only put aside here
    /// and deleted while the app goes on starting.
    fn clear_leftovers(&self) -> io::Result<()> {
        let aside = self.root.join("old");
        let leftovers = self.leftovers();
        if !leftovers.is_empty() {
            fs::create_dir_all(&aside)?;
        }
        for path in leftovers {
            let name = path.file_name().unwrap_or_default();
            if fs::rename(&path, aside.join(name)).is_err() {
                remove(&path)?;
            }
        }
        fs::create_dir_all(self.cache())?;
        fs::create_dir_all(self.bin())?;
        std::thread::spawn(move || {
            // What cannot be deleted now goes with the next start.
            let _ = fs::remove_dir_all(aside);
        });
        Ok(())
    }

    /// For when the app closes.
    pub fn empty_temporary(&self) -> io::Result<()> {
        for path in self.leftovers() {
            remove(&path)?;
        }
        Ok(())
    }
}

fn remove(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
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

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let name = format!("yapdeck-test-{}", crate::util::new_id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_file_or_a_folder_makes_it_portable() {
        let folder = Folder::new();
        let program = folder.0.join("yapdeck.exe");
        let data = folder.0.join("data");
        assert_eq!(portable_folder(&program), None);
        for marker in ["portable", "portable.txt"] {
            let marker = folder.0.join(marker);
            fs::write(&marker, "").unwrap();
            assert_eq!(portable_folder(&program), Some(data.clone()));
            fs::remove_file(marker).unwrap();
        }
        fs::create_dir(&data).unwrap();
        assert_eq!(portable_folder(&program), Some(data));
    }

    #[test]
    fn leftovers_go_and_the_rest_stays() {
        let folder = Folder::new();
        let paths = Paths {
            root: folder.0.clone(),
            browser: None,
        };
        paths.prepare().unwrap();
        fs::write(paths.cache().join("leftover.wav"), "x").unwrap();
        fs::write(paths.sounds().join("kept.mp3"), "x").unwrap();
        paths.prepare().unwrap();
        assert_eq!(folder_size(&paths.cache()), 0);
        assert_eq!(folder_size(&paths.sounds()), 1);
        assert!(!paths.root.join(".writable").exists());
    }

    #[test]
    fn a_folder_that_cannot_be_written_to_is_noticed() {
        let folder = Folder::new();
        let root = folder.0.join("file");
        fs::write(&root, "in the way").unwrap();
        let paths = Paths {
            root,
            browser: None,
        };
        assert!(paths.prepare().is_err());
    }

    #[test]
    fn only_decoded_audio_outlives_the_app() {
        let root = std::env::temp_dir().join(format!("yapdeck-test-{}", crate::util::new_id()));
        let paths = Paths {
            root: root.clone(),
            browser: None,
        };
        fs::create_dir_all(paths.decoded()).unwrap();
        fs::create_dir_all(paths.cache().join("share")).unwrap();
        fs::create_dir_all(paths.bin()).unwrap();
        fs::write(paths.decoded().join("a.pcm"), "x").unwrap();
        fs::write(paths.cache().join("draft.mp3"), "x").unwrap();
        paths.empty_temporary().unwrap();
        assert!(paths.decoded().join("a.pcm").exists() && paths.bin().exists());
        assert_eq!(fs::read_dir(paths.cache()).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
