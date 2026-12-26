use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use super::{extension_for, safe_stem};
use crate::SourceError;

const PREFIX: &str = ".yapdeck-";
const HEAD_BYTES: u64 = 64 * 1024;

/// A hidden folder next to the final file, so that finishing a download is one atomic rename.
/// Dropping it removes whatever was left unfinished.
pub(crate) struct Staging {
    target: PathBuf,
    folder: PathBuf,
}

impl Staging {
    pub fn new(target: &Path) -> Result<Self, SourceError> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        fs::create_dir_all(target)?;
        remove_abandoned(target);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = target.join(format!("{PREFIX}{}-{unique}", std::process::id()));
        // A crashed run with the same process id may have left this behind.
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir(&folder)?;
        Ok(Self {
            target: target.to_owned(),
            folder,
        })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Moves a finished download out under a free name and the extension its content calls for.
    pub fn publish(self, file: &Path, title: &str) -> Result<PathBuf, SourceError> {
        let mut head = Vec::new();
        fs::File::open(file)?
            .take(HEAD_BYTES)
            .read_to_end(&mut head)?;
        let extension = extension_for(&head)
            .ok_or_else(|| SourceError::Unsupported("not a playable audio file".into()))?;
        let stem = safe_stem(title);
        for number in 1..10_000 {
            let name = match number {
                1 => format!("{stem}.{extension}"),
                n => format!("{stem} ({n}).{extension}"),
            };
            let path = self.target.join(name);
            // Creating the empty file first claims the name against parallel downloads.
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => {
                    if let Err(error) = fs::rename(file, &path) {
                        let _ = fs::remove_file(&path);
                        return Err(error.into());
                    }
                    return Ok(path);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(SourceError::Io("too many files with the same name".into()))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if fs::remove_dir_all(&self.folder).is_ok() || !self.folder.exists() {
            return;
        }
        // Windows keeps files locked for a moment after their process was killed.
        let folder = std::mem::take(&mut self.folder);
        std::thread::spawn(move || {
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(100));
                if fs::remove_dir_all(&folder).is_ok() {
                    return;
                }
            }
        });
    }
}

/// Clears folders left by a crash. No download runs for a whole day.
fn remove_abandoned(target: &Path) {
    let Ok(entries) = fs::read_dir(target) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(PREFIX);
        let modified = || entry.metadata().and_then(|data| data.modified()).ok();
        let age = |time| SystemTime::now().duration_since(time).unwrap_or_default();
        if ours && modified().is_some_and(|time| age(time) > Duration::from_secs(86_400)) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    const MP3: &[u8] = b"\xFF\xFB\x90\x00";

    #[test]
    fn publishes_under_unique_names() {
        let dir = TempDir::new("publish");
        for expected in ["a b.mp3", "a b (2).mp3", "a b (3).mp3"] {
            let staging = Staging::new(dir.path()).unwrap();
            let file = staging.folder().join("audio");
            fs::write(&file, MP3).unwrap();
            let path = staging.publish(&file, "a/b").unwrap();
            assert_eq!(path, dir.path().join(expected));
            assert_eq!(fs::read(path).unwrap(), MP3);
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[test]
    fn leaves_nothing_behind_when_dropped_or_refused() {
        let dir = TempDir::new("staging-drop");
        let staging = Staging::new(dir.path()).unwrap();
        fs::write(staging.folder().join("partial"), MP3).unwrap();
        drop(staging);

        let staging = Staging::new(dir.path()).unwrap();
        let file = staging.folder().join("audio");
        fs::write(&file, "<html>").unwrap();
        assert!(staging.publish(&file, "page").is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
