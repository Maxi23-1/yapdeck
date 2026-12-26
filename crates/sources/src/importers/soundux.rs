//! Soundux's `config.json`: tabs, which are folders, with their sounds.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{app_data, keys, title_from};
use crate::{ImportedSound, SourceError};

pub(super) fn locations() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    let folders = [
        app_data().filter(|_| cfg!(windows)),
        config.or_else(|| Some(home.as_ref()?.join(".config"))),
        home.map(|home| home.join(".var/app/io.github.Soundux/config")),
    ];
    let files = folders.into_iter().flatten();
    let files = files.map(|folder| folder.join("Soundux").join("config.json"));
    files.filter(|file| file.is_file()).collect()
}

pub(super) fn parse(text: &str, base: &Path) -> Result<Vec<ImportedSound>, SourceError> {
    let unknown = || SourceError::Unsupported("not a Soundux library".into());
    let config: Value = serde_json::from_str(text).map_err(|_| unknown())?;
    let tabs = config.pointer("/data/tabs").or_else(|| config.get("tabs"));
    let tabs = tabs.and_then(Value::as_array).ok_or_else(unknown)?;
    let mut sounds = Vec::new();
    for tab in tabs {
        let category = tab["name"].as_str().filter(|name| !name.is_empty());
        for sound in tab["sounds"].as_array().into_iter().flatten() {
            let Some(path) = sound["path"].as_str() else {
                continue;
            };
            let path = base.join(path);
            let name = sound["name"].as_str().filter(|name| !name.is_empty());
            sounds.push(ImportedSound {
                title: name.map_or_else(|| title_from(&path), str::to_owned),
                category: category.map(str::to_owned),
                hotkey: hotkey(&sound["hotkeys"]),
                volume: volume(&sound["remoteVolume"]).or_else(|| volume(&sound["localVolume"])),
                path,
            });
        }
    }
    Ok(sounds)
}

/// All keys of a combination in one list. The codes come from the system, and only the ones of
/// Windows are the same on every computer.
fn hotkey(keys: &Value) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let mut held = Vec::new();
    let mut main = None;
    for key in keys.as_array()? {
        let key = u32::try_from(key.as_u64()?).ok()?;
        match keys::modifier_name(key) {
            Some(name) if !held.contains(&name) => held.push(name),
            Some(_) => {}
            None if main.is_some() => return None,
            None => main = Some(key),
        }
    }
    let order = ["Ctrl", "Alt", "Shift", "Win"];
    held.sort_by_key(|name| order.iter().position(|known| known == name));
    keys::combination(&held, main?)
}

/// Saved as a fraction by some versions and as a percentage by others.
fn volume(value: &Value) -> Option<f32> {
    let volume = value.as_f64()? as f32;
    Some(if volume > 2.0 {
        volume / 100.0
    } else {
        volume.max(0.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tabs() {
        let text = r#"{ "data": { "tabs": [
            { "name": "Memes", "path": "/sounds", "sounds": [
                { "name": "Horn", "path": "/sounds/horn.mp3", "hotkeys": [160, 162, 97],
                  "remoteVolume": 0.5 },
                { "name": "", "path": "/sounds/bell.mp3", "hotkeys": [], "localVolume": 80 },
                { "name": "broken" }
            ] },
            { "name": "Empty", "sounds": [] }
        ] } }"#;
        let sounds = parse(text, Path::new("")).unwrap();
        assert_eq!(sounds.len(), 2);
        assert_eq!(sounds[0].category.as_deref(), Some("Memes"));
        assert_eq!(sounds[0].volume, Some(0.5));
        let expected = cfg!(windows).then_some("Ctrl+Shift+Num1");
        assert_eq!(sounds[0].hotkey.as_deref(), expected);
        assert_eq!(sounds[1].title, "bell");
        assert_eq!(sounds[1].volume, Some(0.8));
        assert_eq!(sounds[1].hotkey, None);
    }

    #[test]
    fn refuses_other_files() {
        assert!(parse("{}", Path::new("")).is_err());
        assert!(parse("not json", Path::new("")).is_err());
    }
}
