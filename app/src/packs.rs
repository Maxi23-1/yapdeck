//! Sounds to share with somebody: a zip file with the audio and how each sound looks and plays.
//!
//! Hotkeys stay at home. Edited sounds go out as they are heard, because the rest of the recording
//! is nobody else's business.

use crate::{
    app::App,
    backup::{add_files, add_json, extract, open_archive, read_json},
    drafts,
    error::{AppError, Result},
    files::{extension, Arrival},
    imports::{self, ImportItem},
    model::{AddOptions, Collection, Origin, PlayMode, Sound, Target},
    util::{lock, new_id, Id},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};
use tauri::AppHandle;
use zip::ZipWriter;

/// The extension of shared files.
pub const FILE: &str = "yappack";
const CONTENTS: &str = "pack.json";
const VERSION: u32 = 1;
/// A pack may come from anybody, so nothing in it can grow without limit.
const MOST_SOUNDS: usize = 5000;
const LONGEST_NAME: usize = 200;
const LONGEST_EMOJI: usize = 16;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Pack {
    version: u32,
    name: String,
    color: u8,
    emoji: Option<String>,
    sounds: Vec<PackSound>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PackSound {
    title: String,
    /// Name inside the zip.
    file: String,
    duration: f32,
    color: Option<u8>,
    emoji: Option<String>,
    volume: Option<f32>,
    mode: Option<PlayMode>,
    solo: bool,
    target: Option<Target>,
    source: Option<Origin>,
}

/// What the window shows before anything is added.
#[derive(Debug, Serialize)]
pub struct PackInfo {
    name: String,
    color: u8,
    emoji: Option<String>,
    /// Bytes
    size: u64,
    sounds: Vec<PackEntry>,
}

#[derive(Debug, Serialize)]
struct PackEntry {
    title: String,
    emoji: Option<String>,
    duration: f32,
}

#[derive(Debug, Serialize)]
pub struct AddedPack {
    /// Where the sounds go.
    collection: Id,
    /// How many are on their way. The others are already there.
    adding: usize,
    /// The import that brings them, or `None` if there is nothing to do.
    job: Option<Id>,
}

/// One sound on its way out of a pack.
#[derive(Clone, Debug)]
pub struct Packed {
    pack: PathBuf,
    sound: PackSound,
    collection: Id,
}

fn shortened(text: &str, longest: usize) -> String {
    let text = text.trim().chars().filter(|c| !c.is_control());
    text.take(longest).collect()
}

fn read(path: &Path) -> Result<Pack> {
    let mut pack: Pack = read_json(&mut open_archive(path)?, CONTENTS).map_err(|error| {
        if path.exists() && error.kind == "notFound" {
            AppError::unsupported("not a Yapdeck collection")
        } else {
            error
        }
    })?;
    if pack.version > VERSION {
        return Err(AppError::unsupported("made with a newer Yapdeck"));
    }
    let emoji = |emoji: Option<String>| {
        emoji
            .map(|emoji| shortened(&emoji, LONGEST_EMOJI))
            .filter(|emoji| !emoji.is_empty())
    };
    pack.name = shortened(&pack.name, LONGEST_NAME);
    if pack.name.is_empty() {
        pack.name = shortened(&crate::files::title_of(path), LONGEST_NAME);
    }
    pack.emoji = emoji(pack.emoji);
    pack.sounds.truncate(MOST_SOUNDS);
    for sound in &mut pack.sounds {
        sound.title = shortened(&sound.title, LONGEST_NAME);
        if sound.title.is_empty() {
            sound.title = "Sound".into();
        }
        sound.emoji = emoji(sound.emoji.take());
    }
    Ok(pack)
}

impl PackInfo {
    pub fn read(path: &Path) -> Result<Self> {
        let pack = read(path)?;
        Ok(Self {
            name: pack.name,
            color: pack.color,
            emoji: pack.emoji,
            size: path.metadata()?.len(),
            sounds: pack
                .sounds
                .into_iter()
                .map(|sound| PackEntry {
                    title: sound.title,
                    emoji: sound.emoji,
                    duration: sound.duration,
                })
                .collect(),
        })
    }
}

impl PackSound {
    fn new(sound: &Sound, file: String) -> Self {
        Self {
            title: sound.title.clone(),
            file,
            duration: sound.duration,
            color: sound.color,
            emoji: sound.emoji.clone(),
            volume: Some(sound.volume),
            mode: sound.mode,
            solo: sound.solo,
            target: sound.target,
            source: sound.source.clone(),
        }
    }

    fn is(&self, sound: &Sound) -> bool {
        sound.title == self.title && (sound.duration - self.duration).abs() < 0.1
    }
}

impl Packed {
    pub fn title(&self) -> &str {
        &self.sound.title
    }

    pub async fn unpack(self, handle: &AppHandle) -> Result<(Arrival, AddOptions)> {
        let Self {
            pack,
            sound,
            collection,
        } = self;
        // The name in the zip is only looked up, never used as a path.
        let name = format!("pack-{}.{}", new_id(), extension(Path::new(&sound.file)));
        let path = crate::app::with(handle, |app| app.paths.cache().join(name));
        let (from, to) = (sound.file.clone(), path.clone());
        let extracted = tauri::async_runtime::spawn_blocking(move || {
            extract(&mut open_archive(&pack)?, &from, &to)
        });
        if !extracted.await?? {
            return Err(AppError::not_found());
        }
        let arrival = drafts::examine(handle, path, sound.title, sound.source).await?;
        let options = AddOptions {
            collections: Some(vec![collection]),
            emoji: sound.emoji,
            color: sound.color,
            volume: sound.volume,
            mode: sound.mode,
            solo: sound.solo,
            target: sound.target,
            ..AddOptions::default()
        };
        Ok((arrival, options))
    }
}

impl App {
    /// Writes a whole collection, or the sounds in `ids`, into one file.
    pub fn share_sounds(&self, ids: &[Id], collection: Option<&str>, path: &Path) -> Result<()> {
        let (about, sounds) = {
            let library = lock(&self.library);
            let mut sounds: Vec<Sound> = match collection {
                Some(id) => library.in_collection(id).cloned().collect(),
                None => {
                    let chosen = library.sounds.iter().filter(|s| ids.contains(&s.id));
                    chosen.cloned().collect()
                }
            };
            // The order they are added in, so that they look the same on the other side.
            sounds.sort_by_key(|sound| sound.added);
            let known = library.collections.iter();
            let mut known = known.filter(|known| Some(known.id.as_str()) == collection);
            let about = known.next().cloned().unwrap_or_else(|| Collection {
                name: crate::files::title_of(path),
                ..Collection::default()
            });
            (about, sounds)
        };
        let files: Vec<(PathBuf, String)> = sounds
            .iter()
            .enumerate()
            .map(|(n, sound)| {
                let file = self.sound_file(sound);
                let name = format!("sounds/{}.{}", n + 1, extension(&file));
                (file, name)
            })
            .collect();
        if files.is_empty() {
            return Err(AppError::not_found());
        }
        let pack = Pack {
            version: VERSION,
            name: about.name,
            color: about.color,
            emoji: about.emoji,
            sounds: sounds
                .iter()
                .zip(&files)
                .map(|(sound, (_, name))| PackSound::new(sound, name.clone()))
                .collect(),
        };
        let mut zip = ZipWriter::new(BufWriter::new(File::create(path)?));
        add_json(&mut zip, CONTENTS, &pack)?;
        add_files(&mut zip, files.into_iter())?;
        zip.finish()?.flush()?;
        Ok(())
    }

    /// Starts adding a pack to the collection of the same name, which is made if there is none.
    pub fn add_pack(&self, path: &Path) -> Result<AddedPack> {
        let pack = read(path)?;
        let (collection, items) = {
            let mut library = lock(&self.library);
            let collection =
                library.collection_named(&pack.name, pack.color, pack.emoji.as_deref());
            let known: Vec<&Sound> = library.in_collection(&collection).collect();
            let new = pack
                .sounds
                .into_iter()
                .filter(|sound| !known.iter().any(|known| sound.is(known)));
            let items: Vec<ImportItem> = new
                .map(|sound| {
                    ImportItem::Packed(Packed {
                        pack: path.to_owned(),
                        sound,
                        collection: collection.clone(),
                    })
                })
                .collect();
            (collection, items)
        };
        self.library_changed();
        let adding = items.len();
        Ok(AddedPack {
            collection,
            adding,
            job: (adding > 0).then(|| imports::start(self, items)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(name: &str, contents: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("{name}-{}.{FILE}", new_id()));
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        zip.start_file(CONTENTS, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(contents.as_bytes()).unwrap();
        zip.finish().unwrap();
        path
    }

    #[test]
    fn reads_what_it_writes() {
        let sound = Sound {
            title: "Horn".into(),
            duration: 1.5,
            emoji: Some("📯".into()),
            hotkey: Some("Ctrl+1".into()),
            mode: Some(PlayMode::Loop),
            ..Sound::default()
        };
        let pack = Pack {
            version: VERSION,
            name: "Memes".into(),
            sounds: vec![PackSound::new(&sound, "sounds/1.mp3".into())],
            ..Pack::default()
        };
        let text = serde_json::to_string(&pack).unwrap();
        assert!(!text.contains("Ctrl"), "hotkeys are nobody else's business");
        let path = write("round", &text);
        let pack = read(&path).unwrap();
        assert_eq!(pack.sounds[0].mode, Some(PlayMode::Loop));
        assert!(pack.sounds[0].is(&sound));
        assert_eq!(PackInfo::read(&path).unwrap().sounds[0].title, "Horn");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn strange_packs_do_no_harm() {
        let path = write(
            "strange",
            r#"{ "name": "\n", "someday": 1, "sounds": [{ "title": "\u0007" }] }"#,
        );
        let pack = read(&path).unwrap();
        assert!(pack.name.starts_with("strange"));
        assert_eq!(pack.sounds[0].title, "Sound");
        std::fs::remove_file(path).unwrap();

        let newer = write("newer", r#"{ "version": 99 }"#);
        assert_eq!(read(&newer).unwrap_err().kind, "unsupported");
        std::fs::remove_file(newer).unwrap();

        assert_eq!(read(Path::new("missing")).unwrap_err().kind, "notFound");
    }
}
