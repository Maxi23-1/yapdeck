//! The library's sounds and the files behind them.

use crate::{
    app::App,
    audio,
    error::{AppError, Result},
    gain,
    model::{AddOptions, Origin, Sound},
    patch::{patched, Patch},
    playback::{sound_gain, Preview},
    remote::Topic,
    store::Document,
    util::{lock, new_id, now_ms, Id},
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
use yapdeck_dsp::{starter_sounds, ClipEdit};
use yapdeck_engine::{write_wav, Analysis, RATE};

/// Characters no file system objects to.
pub fn file_name(title: &str) -> String {
    let name: String = title
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(100)
        .collect();
    let name = name.trim().trim_end_matches('.').trim_end();
    if name.is_empty() {
        "Sound".into()
    } else {
        name.to_owned()
    }
}

pub fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|ext| ext.len() <= 5 && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "audio".into())
}

pub fn title_of(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    name.trim().to_owned()
}

/// A checked file on its way into the library.
pub struct Arrival {
    pub path: PathBuf,
    /// Downloads are moved, the user's own files are copied.
    pub keep_file: bool,
    pub title: String,
    pub source: Option<Origin>,
    pub analysis: Analysis,
}

impl App {
    pub fn original_file(&self, sound: &Sound) -> PathBuf {
        let name = format!("{}.{}", sound.id, sound.ext);
        self.paths.sounds().join(name)
    }

    pub fn edited_file(&self, id: &str) -> PathBuf {
        self.paths.sounds().join(format!("{id}.edit.wav"))
    }

    /// The file from before the sound editor replaced it.
    pub fn earlier_file(&self, sound: &Sound) -> Option<PathBuf> {
        let ext = sound.before.as_ref()?;
        let name = format!("{}.before.{ext}", sound.id);
        Some(self.paths.sounds().join(name))
    }

    /// What is heard when the sound plays.
    pub fn sound_file(&self, sound: &Sound) -> PathBuf {
        match sound.edit {
            Some(_) => self.edited_file(&sound.id),
            None => self.original_file(sound),
        }
    }

    pub fn find_sound(&self, name: &str) -> Result<Id> {
        let library = lock(&self.library);
        let title = name.to_lowercase();
        let found = library.sound(name).or_else(|| {
            library
                .sounds
                .iter()
                .find(|s| s.title.to_lowercase() == title)
        });
        found
            .map(|sound| sound.id.clone())
            .ok_or_else(AppError::not_found)
    }

    /// Slow part of adding a sound: works on files only, so the library stays usable.
    pub fn add_sound(&self, arrival: Arrival, options: AddOptions) -> Result<Sound> {
        let mut sound = Sound {
            id: new_id(),
            title: options.title.unwrap_or(arrival.title),
            color: options.color,
            emoji: options.emoji,
            collections: options.collections.unwrap_or_default(),
            volume: options.volume.unwrap_or(1.0).clamp(0.0, 2.0),
            mode: options.mode,
            solo: options.solo,
            target: options.target,
            hotkey: options.hotkey,
            source: arrival.source,
            added: now_ms(),
            ext: extension(&arrival.path),
            ..Sound::default()
        };
        sound.measured(arrival.analysis);
        if let Some(edit) = options.edit.filter(|edit| !edit.is_noop()) {
            sound.measured(audio::render(
                &arrival.path,
                &edit,
                &self.edited_file(&sound.id),
            )?);
            sound.edit = Some(edit);
        }
        let file = self.original_file(&sound);
        if arrival.keep_file {
            fs::copy(&arrival.path, file)?;
        } else {
            fs::rename(&arrival.path, file)?;
        }
        {
            let mut library = lock(&self.library);
            // A collection may have been deleted during a long download.
            let known: Vec<Id> = library.collections.iter().map(|c| c.id.clone()).collect();
            sound.collections.retain(|id| known.contains(id));
            library.sounds.push(sound.clone());
        }
        // Only the new sound: an import adds hundreds.
        self.library_touched();
        self.announce_sound(&sound);
        Ok(sound)
    }

    /// Call after changing the library.
    pub fn library_changed(&self) {
        self.library_touched();
        self.announce_library();
    }

    /// The same for changes that the window hears of in another way.
    pub fn library_touched(&self) {
        self.saver.mark(Document::Library);
        self.refresh_hotkeys();
        self.remote.mark(Topic::Library);
    }

    /// A change to one sound that neither hotkeys nor phones care about.
    pub fn change_sound(&self, id: &str, change: impl FnOnce(&mut Sound)) {
        let changed = lock(&self.library).sound_mut(id).map(|sound| {
            change(sound);
            sound.clone()
        });
        if let Some(sound) = changed {
            self.saver.mark(Document::Library);
            self.announce_sound(&sound);
        }
    }

    pub fn patch_sounds(&self, ids: &[Id], patch: &Patch) -> Result<Vec<Sound>> {
        let changed = {
            let mut library = lock(&self.library);
            let mut changed = Vec::with_capacity(ids.len());
            for id in ids {
                let sound = library.sound(id).ok_or_else(AppError::not_found)?;
                changed.push(patched(sound, patch, Sound::EDITABLE)?);
            }
            for new in &changed {
                if let Some(sound) = library.sound_mut(&new.id) {
                    *sound = new.clone();
                }
            }
            changed
        };
        if patch.contains_key("volume") {
            let settings = self.settings();
            for sound in &changed {
                self.engine
                    .set_sound_gain(&sound.id, sound_gain(sound, &settings));
            }
        }
        self.library_touched();
        for sound in &changed {
            self.announce_sound(sound);
        }
        Ok(changed)
    }

    /// The unedited audio of a sound or a draft.
    pub fn source_file(&self, id: &str) -> Result<PathBuf> {
        if let Some(draft) = lock(&self.drafts).get(id) {
            return Ok(draft.path.clone());
        }
        let library = lock(&self.library);
        let sound = library.sound(id).ok_or_else(AppError::not_found)?;
        Ok(self.original_file(sound))
    }

    pub fn preview_edit(&self, id: &str, edit: &ClipEdit, to_others: bool) -> Result<()> {
        let from = self.source_file(id)?;
        let file = self.paths.cache().join(format!("preview-{}.wav", new_id()));
        let analysis = audio::render(&from, edit, &file)?;
        let settings = self.settings();
        let volume = lock(&self.library).sound(id).map_or(1.0, |s| s.volume);
        let gain = gain::for_sound(
            volume,
            analysis.loudness,
            analysis.peak,
            settings.loudness_target(),
        );
        self.preview(Preview {
            id: id.to_owned(),
            path: file.clone(),
            duration: analysis.duration,
            gain,
            start: 0.0,
            to_others,
        });
        // The one before may still be fading out; the system deletes it once it is closed.
        if let Some(old) = lock(&self.last_preview).replace(file) {
            let _ = fs::remove_file(old);
        }
        Ok(())
    }

    pub fn apply_edit(&self, id: &str, edit: Option<ClipEdit>) -> Result<Sound> {
        let sound = lock(&self.library).sound(id).cloned();
        let sound = sound.ok_or_else(AppError::not_found)?;
        let original = self.original_file(&sound);
        let edit = edit.filter(|edit| !edit.is_noop());
        self.stop_sound(id);
        let analysis = match &edit {
            Some(edit) => {
                let fresh = self.paths.cache().join(format!("edit-{}.wav", new_id()));
                let analysis = audio::render(&original, edit, &fresh)?;
                fs::rename(fresh, self.edited_file(id))?;
                analysis
            }
            None => audio::examine(&original)?,
        };
        if edit.is_none() && sound.edit.is_some() {
            let _ = fs::remove_file(self.edited_file(id));
        }
        let changed = {
            let mut library = lock(&self.library);
            let sound = library.sound_mut(id).ok_or_else(AppError::not_found)?;
            sound.measured(analysis);
            sound.edit = edit;
            sound.clone()
        };
        self.library_touched();
        self.announce_sound(&changed);
        self.sound_renewed(&changed);
        Ok(changed)
    }

    /// Makes a copy next to each sound, with files of its own so that both can be edited. Hotkeys
    /// stay with the original.
    pub fn duplicate_sounds(&self, ids: &[Id]) -> Result<Vec<Sound>> {
        let originals: Vec<Sound> = {
            let library = lock(&self.library);
            let known = ids.iter().filter_map(|id| library.sound(id));
            known.cloned().collect()
        };
        if originals.is_empty() {
            return Err(AppError::not_found());
        }
        let mut copies = Vec::with_capacity(originals.len());
        for original in originals {
            let copy = Sound {
                id: new_id(),
                hotkey: None,
                plays: 0,
                last_played: None,
                project: None,
                before: None,
                ..original.clone()
            };
            fs::copy(self.original_file(&original), self.original_file(&copy))?;
            if original.edit.is_some() {
                fs::copy(self.edited_file(&original.id), self.edited_file(&copy.id))?;
            }
            // One by one, so that a full disk half way loses nothing.
            copies.push(lock(&self.library).insert_copy(&original.id, copy));
        }
        self.library_changed();
        Ok(copies)
    }

    pub fn delete_sounds(&self, ids: &[Id]) {
        let mut binned = Vec::new();
        {
            let mut library = lock(&self.library);
            for (place, sound) in library.sounds.iter().enumerate() {
                if ids.contains(&sound.id) {
                    binned.push((place, sound.clone()));
                }
            }
            library.sounds.retain(|sound| !ids.contains(&sound.id));
        }
        for (_, sound) in &binned {
            self.stop_sound(&sound.id);
            self.move_files(sound, &self.paths.sounds(), &self.paths.bin());
        }
        lock(&self.bin).extend(binned);
        self.library_changed();
    }

    /// Brings deleted sounds back to where they were.
    pub fn restore_sounds(&self, ids: &[Id]) {
        let mut wanted = Vec::new();
        lock(&self.bin).retain(|entry| {
            let keep = !ids.contains(&entry.1.id);
            if !keep {
                wanted.push(entry.clone());
            }
            keep
        });
        wanted.sort_by_key(|(place, _)| *place);
        for (_, sound) in &wanted {
            self.move_files(sound, &self.paths.bin(), &self.paths.sounds());
        }
        {
            let mut library = lock(&self.library);
            for (place, sound) in wanted {
                let place = place.min(library.sounds.len());
                library.sounds.insert(place, sound);
            }
        }
        self.library_changed();
    }

    fn move_files(&self, sound: &Sound, from: &Path, to: &Path) {
        let files = [self.original_file(sound), self.edited_file(&sound.id)];
        for file in files.into_iter().chain(self.earlier_file(sound)) {
            let Some(name) = file.file_name() else {
                continue;
            };
            let from = from.join(name);
            if !from.exists() {
                continue;
            }
            if let Err(error) = fs::rename(from, to.join(name)) {
                self.problem("io", format!("{}: {error}", sound.title));
            }
        }
    }

    /// Adds the sounds that come with the app, skipping those already there.
    pub fn add_starter_sounds(&self) -> Result<()> {
        // The newest sound comes first in the library, so the best one is added last.
        for starter in starter_sounds().iter().rev() {
            let known = lock(&self.library)
                .sounds
                .iter()
                .any(|sound| sound.title == starter.name);
            if known {
                continue;
            }
            let samples: Vec<f32> = (starter.render)(RATE as f32)
                .into_iter()
                .flat_map(|sample| [sample, sample])
                .collect();
            let path = self
                .paths
                .cache()
                .join(format!("starter-{}.wav", starter.id));
            write_wav(&path, &samples)?;
            let (color, emoji) = match starter.category {
                "Reactions" => (9, "😂"),
                "Cartoon" => (2, "🤪"),
                "Drums" => (0, "🥁"),
                "Games" => (7, "🎮"),
                _ => (8, "👻"),
            };
            let collection =
                lock(&self.library).collection_named(starter.category, color, Some(emoji));
            self.add_sound(
                Arrival {
                    path,
                    keep_file: false,
                    title: starter.name.to_owned(),
                    source: None,
                    analysis: yapdeck_engine::analyse(&samples),
                },
                AddOptions {
                    collections: Some(vec![collection]),
                    emoji: Some(starter.emoji.to_owned()),
                    ..AddOptions::default()
                },
            )?;
        }
        self.announce_library();
        Ok(())
    }

    /// One sound becomes the file `path`. Several go into it as a folder, or as a `.zip`.
    pub fn export_sounds(&self, ids: &[Id], path: &Path) -> Result<()> {
        let sounds: Vec<Sound> = {
            let library = lock(&self.library);
            let known = ids.iter().filter_map(|id| library.sound(id));
            known.cloned().collect()
        };
        let is_zip = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
        match sounds.as_slice() {
            [] => Err(AppError::not_found()),
            files if is_zip => {
                let names = export_names(files);
                let files = files.iter().map(|sound| self.sound_file(sound)).zip(names);
                crate::backup::zip_files(path, files)
            }
            [only] if !path.is_dir() => {
                fs::copy(self.sound_file(only), path)?;
                Ok(())
            }
            files => {
                fs::create_dir_all(path)?;
                for (sound, name) in files.iter().zip(export_names(files)) {
                    fs::copy(self.sound_file(sound), path.join(name))?;
                }
                Ok(())
            }
        }
    }
}

/// File names from titles, numbered where titles repeat.
pub fn export_names(sounds: &[Sound]) -> Vec<String> {
    let mut used: HashMap<String, u32> = HashMap::new();
    sounds
        .iter()
        .map(|sound| {
            let ext = if sound.edit.is_some() {
                "wav"
            } else {
                &sound.ext
            };
            let base = file_name(&sound.title);
            loop {
                let count = used.entry(base.to_lowercase()).or_default();
                *count += 1;
                let name = match *count {
                    1 => base.clone(),
                    count => format!("{base} ({count})"),
                };
                if name == base || !used.contains_key(&name.to_lowercase()) {
                    used.entry(name.to_lowercase()).or_insert(1);
                    return format!("{name}.{ext}");
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_and_unique() {
        assert_eq!(file_name("a/b: c?"), "a_b_ c_");
        assert_eq!(file_name(" .. "), "Sound");
        let sound = |title: &str| Sound {
            title: title.into(),
            ext: "mp3".into(),
            ..Sound::default()
        };
        let names = export_names(&[sound("Horn"), sound("horn"), sound("Horn (2)")]);
        assert_eq!(names[0], "Horn.mp3");
        assert_eq!(names[1], "horn (2).mp3");
        let unique: std::collections::HashSet<_> = names.iter().map(|n| n.to_lowercase()).collect();
        assert_eq!(unique.len(), 3);
    }

    #[test]
    fn odd_extensions_are_dropped() {
        assert_eq!(extension(Path::new("a.MP3")), "mp3");
        assert_eq!(extension(Path::new("a.b c")), "audio");
        assert_eq!(extension(Path::new("a")), "audio");
    }
}
