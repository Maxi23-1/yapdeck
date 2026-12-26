use std::fs::{self, DirEntry};
use std::path::Path;

use super::title_from;
use crate::ImportedSound;

const EXTENSIONS: [&str; 10] = [
    "mp3", "m4a", "aac", "ogg", "oga", "opus", "webm", "flac", "wav", "mp4",
];
const MAX_DEPTH: usize = 8;
const MAX_SOUNDS: usize = 20_000;

/// Finds the sounds in a folder and its sub-folders. The folder a sound sits in becomes its
/// category; sounds directly in `dir` have none.
pub fn scan_folder(dir: &Path) -> Vec<ImportedSound> {
    let mut sounds = Vec::new();
    scan(dir, None, 0, &mut sounds);
    sounds
}

fn scan(dir: &Path, category: Option<&str>, depth: usize, sounds: &mut Vec<ImportedSound>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries
        .flatten()
        .filter(|entry| !is_hidden(entry))
        .collect();
    entries.sort_by_key(|entry| entry.file_name().to_string_lossy().to_lowercase());

    let mut folders = Vec::new();
    for entry in entries {
        // Links to folders are not followed, so a loop cannot happen.
        let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let path = entry.path();
        if is_folder {
            folders.push(entry);
        } else if is_sound(&path) && path.is_file() && sounds.len() < MAX_SOUNDS {
            sounds.push(ImportedSound {
                title: title_from(&path),
                path,
                category: category.map(str::to_owned),
                hotkey: None,
                volume: None,
            });
        }
    }
    if depth < MAX_DEPTH {
        for folder in folders {
            let name = folder.file_name().to_string_lossy().into_owned();
            scan(&folder.path(), Some(&name), depth + 1, sounds);
        }
    }
}

fn is_sound(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| {
        let extension = extension.to_ascii_lowercase();
        EXTENSIONS.contains(&extension.as_str())
    })
}

#[cfg(windows)]
fn is_hidden(entry: &DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    let marked = entry
        .metadata()
        .is_ok_and(|data| data.file_attributes() & HIDDEN != 0);
    marked || entry.file_name().to_string_lossy().starts_with('.')
}

#[cfg(not(windows))]
fn is_hidden(entry: &DirEntry) -> bool {
    entry.file_name().to_string_lossy().starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn uses_folders_as_categories() {
        let dir = TempDir::new("scan");
        for file in [
            "b.MP3",
            "notes.txt",
            ".hidden.mp3",
            "Memes/a.ogg",
            "Memes/Old/c.wav",
            ".git/d.mp3",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        let sounds = scan_folder(dir.path());
        let found: Vec<_> = sounds
            .iter()
            .map(|sound| (sound.title.as_str(), sound.category.as_deref()))
            .collect();
        assert_eq!(
            found,
            [("b", None), ("a", Some("Memes")), ("c", Some("Old"))]
        );
        assert!(scan_folder(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn stops_at_the_depth_limit() {
        let dir = TempDir::new("deep");
        let mut path = dir.path().to_owned();
        for _ in 0..=MAX_DEPTH {
            path.push("x");
        }
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("deep.mp3"), "").unwrap();
        fs::write(path.parent().unwrap().join("ok.mp3"), "").unwrap();
        let titles: Vec<_> = scan_folder(dir.path())
            .into_iter()
            .map(|s| s.title)
            .collect();
        assert_eq!(titles, ["ok"]);
    }
}
