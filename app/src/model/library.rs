use crate::util::Id;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use yapdeck_dsp::ClipEdit;
use yapdeck_engine::Analysis;
use yapdeck_sources::{SoundHit, SourceId};

const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayMode {
    #[default]
    Restart,
    Toggle,
    Overlap,
    Hold,
    Loop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Me,
    Others,
}

/// Where a sound was found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub id: SourceId,
    pub url: String,
    pub author: Option<String>,
    pub license: Option<String>,
}

impl From<&SoundHit> for Origin {
    fn from(hit: &SoundHit) -> Self {
        Self {
            id: hit.source,
            url: hit.page_url.clone(),
            author: hit.author.clone(),
            license: hit.license.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sound {
    pub id: Id,
    pub title: String,
    pub duration: f32,
    pub bars: Vec<u8>,
    pub color: Option<u8>,
    pub emoji: Option<String>,
    pub collections: Vec<Id>,
    pub favorite: bool,
    pub volume: f32,
    pub mode: Option<PlayMode>,
    pub solo: bool,
    pub target: Option<Target>,
    pub hotkey: Option<String>,
    pub edit: Option<ClipEdit>,
    pub source: Option<Origin>,
    pub added: u64,
    pub plays: u32,
    pub last_played: Option<u64>,
    /// Of the original file, which is `sounds/<id>.<ext>`.
    pub ext: String,
    /// The project it was made with in the sound editor.
    pub project: Option<Id>,
    /// Extension of the file it had before the sound editor replaced it, `sounds/<id>.before.<ext>`.
    pub before: Option<String>,
    /// LUFS, after edits.
    pub loudness: f32,
    /// Linear, after edits.
    pub peak: f32,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            id: Id::new(),
            title: String::new(),
            duration: 0.0,
            bars: Vec::new(),
            color: None,
            emoji: None,
            collections: Vec::new(),
            favorite: false,
            volume: 1.0,
            mode: None,
            solo: false,
            target: None,
            hotkey: None,
            edit: None,
            source: None,
            added: 0,
            plays: 0,
            last_played: None,
            ext: String::new(),
            project: None,
            before: None,
            loudness: -16.0,
            peak: 1.0,
        }
    }
}

impl Sound {
    /// Fields the window may change through a patch.
    pub const EDITABLE: &[&str] = &[
        "title",
        "color",
        "emoji",
        "collections",
        "favorite",
        "volume",
        "mode",
        "solo",
        "target",
        "hotkey",
    ];

    pub fn measured(&mut self, analysis: Analysis) {
        self.duration = analysis.duration;
        self.bars = analysis.bars;
        self.loudness = analysis.loudness;
        self.peak = analysis.peak;
    }
}

/// What the user chose while adding a sound.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddOptions {
    pub title: Option<String>,
    pub collections: Option<Vec<Id>>,
    pub emoji: Option<String>,
    pub color: Option<u8>,
    pub hotkey: Option<String>,
    pub volume: Option<f32>,
    pub mode: Option<PlayMode>,
    pub solo: bool,
    pub target: Option<Target>,
    pub edit: Option<ClipEdit>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Collection {
    pub id: Id,
    pub name: String,
    pub color: u8,
    pub emoji: Option<String>,
    pub hotkey: Option<String>,
}

impl Collection {
    pub const EDITABLE: &[&str] = &["name", "color", "emoji", "hotkey"];
}

/// Version 0.4 had playlists next to the collections.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Playlist {
    id: Id,
    name: String,
    color: u8,
    emoji: Option<String>,
    sounds: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    version: u32,
    pub sounds: Vec<Sound>,
    pub collections: Vec<Collection>,
    /// Only read. See [`Library::adopt_playlists`].
    #[serde(skip_serializing)]
    playlists: Vec<Playlist>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            version: VERSION,
            sounds: Vec::new(),
            collections: Vec::new(),
            playlists: Vec::new(),
        }
    }
}

impl Library {
    pub fn sound(&self, id: &str) -> Option<&Sound> {
        self.sounds.iter().find(|sound| sound.id == id)
    }

    pub fn sound_mut(&mut self, id: &str) -> Option<&mut Sound> {
        self.sounds.iter_mut().find(|sound| sound.id == id)
    }

    /// Puts `copy` right after the sound it was made from, under a name of its own.
    pub fn insert_copy(&mut self, original: &str, mut copy: Sound) -> Sound {
        copy.title = self.free_title(&copy.title);
        let place = self.sounds.iter().position(|sound| sound.id == original);
        let place = place.map_or(self.sounds.len(), |place| place + 1);
        self.sounds.insert(place, copy.clone());
        copy
    }

    /// "Horn" becomes "Horn 2", and "Horn 2" becomes "Horn 3".
    fn free_title(&self, title: &str) -> String {
        let base = match title.rsplit_once(' ') {
            Some((base, number)) if number.parse::<u16>().is_ok() && self.has_title(base) => base,
            _ => title,
        };
        (2..)
            .map(|number| format!("{base} {number}"))
            .find(|title| !self.has_title(title))
            .unwrap_or_default()
    }

    fn has_title(&self, title: &str) -> bool {
        self.sounds.iter().any(|sound| sound.title == title)
    }

    pub fn collection_mut(&mut self, id: &str) -> Option<&mut Collection> {
        self.collections.iter_mut().find(|c| c.id == id)
    }

    pub fn in_collection<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Sound> {
        let inside = move |sound: &&Sound| sound.collections.iter().any(|c| c == id);
        self.sounds.iter().filter(inside)
    }

    /// The first collection called `name`, created if there is none.
    pub fn collection_named(&mut self, name: &str, color: u8, emoji: Option<&str>) -> Id {
        if let Some(known) = self.collections.iter().find(|c| c.name == name) {
            return known.id.clone();
        }
        let id = crate::util::new_id();
        self.collections.push(Collection {
            id: id.clone(),
            name: name.to_owned(),
            color,
            emoji: emoji.map(str::to_owned),
            ..Collection::default()
        });
        id
    }

    pub fn assign(&mut self, ids: &[Id], collection: &str, on: bool) {
        for sound in self.sounds.iter_mut().filter(|s| ids.contains(&s.id)) {
            sound.collections.retain(|c| c != collection);
            if on {
                sound.collections.push(collection.to_owned());
            }
        }
    }

    pub fn delete_collection(&mut self, id: &str) {
        self.collections.retain(|c| c.id != id);
        for sound in &mut self.sounds {
            sound.collections.retain(|c| c != id);
        }
    }

    /// Moves sounds, in the order given, in front of another one or to the end.
    pub fn move_before(&mut self, ids: &[Id], before: Option<&str>) {
        // The target may be one of the moved sounds: aim for the next one that stays.
        let anchor = before
            .and_then(|before| self.sounds.iter().position(|s| s.id == before))
            .and_then(|at| self.sounds[at..].iter().find(|s| !ids.contains(&s.id)))
            .map(|sound| sound.id.clone());
        let (mut moved, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.sounds)
            .into_iter()
            .partition(|sound| ids.contains(&sound.id));
        moved.sort_by_key(|sound| ids.iter().position(|id| *id == sound.id));
        let at = anchor
            .and_then(|anchor| rest.iter().position(|sound| sound.id == anchor))
            .unwrap_or(rest.len());
        rest.splice(at..at, moved);
        self.sounds = rest;
    }

    /// Every sound there is.
    pub fn known(&self) -> HashSet<&str> {
        self.sounds.iter().map(|sound| sound.id.as_str()).collect()
    }

    /// Turns the playlists of an older version into collections, so that nobody loses one. They keep
    /// their ids, so it makes no difference how often this happens before the library is saved.
    pub fn adopt_playlists(&mut self) {
        for playlist in std::mem::take(&mut self.playlists) {
            let is_inside = |sound: &Sound| playlist.sounds.contains(&sound.id);
            if !self.sounds.iter().any(is_inside) {
                continue;
            }
            let same = self.collections.iter().find(|c| c.name == playlist.name);
            let id = same.map_or(&playlist.id, |known| &known.id).clone();
            for sound in self.sounds.iter_mut().filter(|sound| is_inside(sound)) {
                if !sound.collections.contains(&id) {
                    sound.collections.push(id.clone());
                }
            }
            if self.collection_mut(&id).is_none() {
                self.collections.push(Collection {
                    id,
                    name: playlist.name,
                    color: playlist.color,
                    emoji: playlist.emoji,
                    hotkey: None,
                });
            }
        }
    }

    /// Collections missing from `ids` keep their order at the end.
    pub fn order_collections(&mut self, ids: &[Id]) {
        self.collections
            .sort_by_key(|c| ids.iter().position(|id| *id == c.id).unwrap_or(usize::MAX));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(ids: &[&str]) -> Library {
        Library {
            sounds: ids
                .iter()
                .map(|id| Sound {
                    id: (*id).into(),
                    ..Sound::default()
                })
                .collect(),
            ..Library::default()
        }
    }

    fn order(library: &Library) -> String {
        library.sounds.iter().map(|s| s.id.as_str()).collect()
    }

    fn ids(ids: &[&str]) -> Vec<Id> {
        ids.iter().map(|id| (*id).into()).collect()
    }

    #[test]
    fn moves_sounds() {
        let mut library = library(&["a", "b", "c", "d"]);
        library.move_before(&ids(&["d", "a"]), Some("c"));
        assert_eq!(order(&library), "bdac");
        library.move_before(&ids(&["b"]), None);
        assert_eq!(order(&library), "dacb");
        library.move_before(&ids(&["a", "c"]), Some("a"));
        assert_eq!(order(&library), "dacb");
        library.move_before(&ids(&["d"]), Some("gone"));
        assert_eq!(order(&library), "acbd");
    }

    #[test]
    fn copies_follow_their_original_under_a_free_name() {
        let mut library = library(&["a", "b"]);
        library.sounds[0].title = "Horn".into();
        library.sounds[1].title = "Area 51".into();
        for (original, id, title) in [
            ("a", "c", "Horn 2"),
            ("a", "d", "Horn 3"),
            ("c", "e", "Horn 4"),
            // Not a copy of a sound called "Area".
            ("b", "f", "Area 51 2"),
        ] {
            let copy = Sound {
                id: id.into(),
                ..library.sound(original).unwrap().clone()
            };
            assert_eq!(library.insert_copy(original, copy).title, title);
        }
        assert_eq!(order(&library), "adcebf");
    }

    #[test]
    fn collections_are_removed_from_sounds() {
        let mut library = library(&["a", "b"]);
        let memes = library.collection_named("Memes", 3, Some("😂"));
        assert_eq!(library.collection_named("Memes", 5, None), memes);
        library.assign(&ids(&["a", "b"]), &memes, true);
        library.assign(&ids(&["a"]), &memes, true);
        assert_eq!(library.sounds[0].collections, std::slice::from_ref(&memes));
        library.delete_collection(&memes);
        assert!(library.sounds.iter().all(|s| s.collections.is_empty()));
    }

    #[test]
    fn playlists_of_an_older_version_become_collections() {
        let text = r#"{ "sounds": [{ "id": "a" }, { "id": "b", "collections": ["m"] }],
            "collections": [{ "id": "m", "name": "Memes" }],
            "playlists": [
                { "id": "p", "name": "Party", "color": 4, "sounds": ["b", "gone", "a", "b"] },
                { "id": "q", "name": "Memes", "sounds": ["a", "b"] },
                { "id": "r", "name": "Empty", "sounds": [] }
            ] }"#;
        let mut library: Library = serde_json::from_str(text).unwrap();
        library.adopt_playlists();
        let names: Vec<_> = library.collections.iter().map(|c| &*c.name).collect();
        assert_eq!(names, ["Memes", "Party"]);
        assert_eq!(library.collections[1].color, 4);
        assert_eq!(library.sounds[0].collections, ids(&["p", "m"]));
        assert_eq!(library.sounds[1].collections, ids(&["m", "p"]));
        let saved = serde_json::to_string(&library).unwrap();
        assert!(!saved.contains("playlists"));
    }

    #[test]
    fn older_and_newer_files_can_be_read() {
        let text = r#"{ "version": 7, "future": true,
            "sounds": [{ "id": "a", "title": "Horn", "mode": "loop", "new": [1] }] }"#;
        let library: Library = serde_json::from_str(text).unwrap();
        assert_eq!(library.sounds[0].mode, Some(PlayMode::Loop));
        assert_eq!(library.sounds[0].volume, 1.0);
    }
}
