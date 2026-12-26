//! Reads other soundboards' libraries and plain folders. Nothing here writes or uses the network.

mod folder;
mod keys;
mod playlist;
mod soundpad;
mod soundux;

use std::fs;
use std::path::{Path, PathBuf};

pub use folder::scan_folder;

use crate::text::without_extension;
use crate::{DetectedApp, ImportedSound, SourceError};

const MAX_LIST_BYTES: u64 = 64 * 1024 * 1024;

/// Soundboards installed on this computer that have at least one sound.
pub fn detect() -> Vec<DetectedApp> {
    let soundpad = soundpad::locations()
        .into_iter()
        .map(|path| ("Soundpad", path));
    let soundux = soundux::locations()
        .into_iter()
        .map(|path| ("Soundux", path));
    soundpad
        .chain(soundux)
        .filter_map(|(app, path)| {
            let count = read_list(&path).ok()?.len();
            (count > 0).then(|| DetectedApp {
                app: app.to_owned(),
                path,
                count,
            })
        })
        .collect()
}

/// Reads a Soundpad list (`.spl`), a Soundux `config.json` or a playlist (`.m3u`, `.m3u8`).
/// Files that were moved or deleted since are still listed.
pub fn read_list(path: &Path) -> Result<Vec<ImportedSound>, SourceError> {
    let extension = path.extension().and_then(|extension| extension.to_str());
    let parse: fn(&str, &Path) -> Result<Vec<ImportedSound>, SourceError> =
        match extension.map(str::to_ascii_lowercase).as_deref() {
            Some("spl") => soundpad::parse,
            Some("json") => soundux::parse,
            Some("m3u" | "m3u8") => playlist::parse,
            _ => return Err(SourceError::Unsupported("this kind of list".into())),
        };
    let size = fs::metadata(path).map_err(read_error)?.len();
    if size > MAX_LIST_BYTES {
        return Err(SourceError::Unsupported("the list is too large".into()));
    }
    let text = decode(&fs::read(path).map_err(read_error)?);
    parse(&text, path.parent().unwrap_or(Path::new("")))
}

fn read_error(error: std::io::Error) -> SourceError {
    match error.kind() {
        std::io::ErrorKind::NotFound => SourceError::NotFound,
        _ => error.into(),
    }
}

/// UTF-8 with or without a mark, or the Latin alphabet old playlists use.
fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

fn title_from(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    without_extension(&name).to_owned()
}

/// Folder where Windows programs keep their settings.
fn app_data() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn picks_the_reader_by_extension() {
        let dir = TempDir::new("read-list");
        let list = dir.path().join("list.SPL");
        fs::write(&list, r#"<Soundlist><Sound url="a.mp3"/></Soundlist>"#).unwrap();
        assert_eq!(read_list(&list).unwrap()[0].path, dir.path().join("a.mp3"));
        assert_eq!(
            read_list(&dir.path().join("none.spl")),
            Err(SourceError::NotFound)
        );
        let other = read_list(&dir.path().join("list.txt"));
        assert!(matches!(other, Err(SourceError::Unsupported(_))));
    }

    #[test]
    fn decodes_old_playlists() {
        assert_eq!(decode(b"\xEF\xBB\xBFa\xC3\xB1o"), "año");
        assert_eq!(decode(b"a\xF1o"), "año");
    }
}
