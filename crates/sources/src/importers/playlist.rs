//! `.m3u` and `.m3u8` playlists.

use std::path::{Path, PathBuf};

use super::title_from;
use crate::text::percent_decode;
use crate::{ImportedSound, SourceError};

pub(super) fn parse(text: &str, base: &Path) -> Result<Vec<ImportedSound>, SourceError> {
    let mut sounds = Vec::new();
    let mut title = None;
    let mut category = None;
    for line in text.lines().map(str::trim) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            title = info
                .split_once(',')
                .map(|(_, title)| title.trim().to_owned());
        } else if let Some(group) = line.strip_prefix("#EXTGRP:") {
            category = Some(group.trim().to_owned()).filter(|group| !group.is_empty());
        } else if !line.is_empty() && !line.starts_with('#') {
            let title = title.take().filter(|title| !title.is_empty());
            let Some(path) = local_path(line) else {
                continue;
            };
            let path = base.join(path);
            sounds.push(ImportedSound {
                title: title.unwrap_or_else(|| title_from(&path)),
                path,
                category: category.clone(),
                hotkey: None,
                volume: None,
            });
        }
    }
    Ok(sounds)
}

/// Entries are paths or addresses; only files on this computer are of use.
fn local_path(entry: &str) -> Option<PathBuf> {
    let Some((scheme, rest)) = entry.split_once("://") else {
        return Some(PathBuf::from(entry));
    };
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let path = percent_decode(rest.strip_prefix("localhost").unwrap_or(rest));
    // file:///C:/a.mp3 has a slash before the drive letter.
    let drive = path
        .strip_prefix('/')
        .filter(|path| path.as_bytes().get(1) == Some(&b':'));
    Some(PathBuf::from(drive.unwrap_or(&path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_titles_and_paths() {
        let text = "#EXTM3U\n#EXTGRP:Memes\n#EXTINF:3,Loud, horn\nhorn.mp3\n\nsub/bell.ogg\n\
                    #EXTINF:-1,Radio\nhttps://example.com/live\nfile:///C:/My%20sounds/x.wav\n";
        let sounds = parse(text, Path::new("base")).unwrap();
        let titles: Vec<_> = sounds.iter().map(|sound| sound.title.as_str()).collect();
        assert_eq!(titles, ["Loud, horn", "bell", "x"]);
        assert_eq!(sounds[0].path, Path::new("base").join("horn.mp3"));
        assert_eq!(sounds[0].category.as_deref(), Some("Memes"));
        assert!(sounds[2].path.ends_with("C:/My sounds/x.wav"));
    }
}
