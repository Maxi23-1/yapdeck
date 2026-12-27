//! Everything the user made, in one zip file.

use crate::{
    app::App,
    error::{AppError, Result},
    model::{Library, Sound, VoiceFile},
    util::{is_safe_id, lock},
};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs::File,
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};
use zip::{read::ZipArchive, write::SimpleFileOptions, CompressionMethod, ZipWriter};

const LIBRARY: &str = "library.json";
const VOICES: &str = "voices.json";
/// Nothing in a real backup comes close: 30 minutes of WAV take a third of this.
const MOST_BYTES: u64 = 1 << 30;

fn stored() -> SimpleFileOptions {
    // Audio does not get smaller.
    SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
}

/// Writes `files`, given as path and name in the archive.
pub fn zip_files(to: &Path, files: impl Iterator<Item = (PathBuf, String)>) -> Result<()> {
    let mut zip = ZipWriter::new(BufWriter::new(File::create(to)?));
    add_files(&mut zip, files)?;
    zip.finish()?.flush()?;
    Ok(())
}

pub fn add_files<W: Write + io::Seek>(
    zip: &mut ZipWriter<W>,
    files: impl Iterator<Item = (PathBuf, String)>,
) -> Result<()> {
    for (path, name) in files {
        let mut file = File::open(path)?;
        zip.start_file(name, stored())?;
        io::copy(&mut file, zip)?;
    }
    Ok(())
}

pub fn add_json<W: Write + io::Seek, T: Serialize>(
    zip: &mut ZipWriter<W>,
    name: &str,
    value: &T,
) -> Result<()> {
    zip.start_file(name, SimpleFileOptions::default())?;
    zip.write_all(&serde_json::to_vec(value)?)?;
    Ok(())
}

pub type Archive = ZipArchive<BufReader<File>>;

pub fn open_archive(path: &Path) -> Result<Archive> {
    Ok(ZipArchive::new(BufReader::new(File::open(path)?))?)
}

pub fn read_json<T: DeserializeOwned>(zip: &mut Archive, name: &str) -> Result<T> {
    let entry = zip.by_name(name)?;
    Ok(serde_json::from_reader(entry.take(MOST_BYTES))?)
}

/// Extracts one file. False if the archive does not have it.
pub fn extract(zip: &mut Archive, name: &str, to: &Path) -> Result<bool> {
    let entry = match zip.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    io::copy(&mut entry.take(MOST_BYTES), &mut File::create(to)?)?;
    Ok(true)
}

fn archived(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    format!("sounds/{name}")
}

/// Ids and extensions become paths, and a backup may come from anywhere.
fn is_safe(sound: &Sound) -> bool {
    is_safe_id(&sound.id) && is_safe_id(&sound.ext)
}

impl App {
    pub fn export_backup(&self, path: &Path) -> Result<()> {
        let library = lock(&self.library).clone();
        let voices = lock(&self.voices).file.clone();
        let mut zip = ZipWriter::new(BufWriter::new(File::create(path)?));
        add_json(&mut zip, LIBRARY, &library)?;
        add_json(&mut zip, VOICES, &voices)?;
        let files = library.sounds.iter().flat_map(|sound| {
            let edited = sound.edit.as_ref().map(|_| self.sound_file(sound));
            [Some(self.original_file(sound)), edited]
        });
        let files = files
            .flatten()
            .filter(|file| file.exists())
            .map(|file| (file.clone(), archived(&file)));
        add_files(&mut zip, files)?;
        zip.finish()?.flush()?;
        Ok(())
    }

    /// Adds what the backup has and the library lacks. Nothing existing is touched.
    pub fn import_backup(&self, path: &Path) -> Result<()> {
        let mut zip = open_archive(path)?;
        let backup: Library = read_json(&mut zip, LIBRARY)?;
        let voices: VoiceFile = match read_json(&mut zip, VOICES) {
            Ok(voices) => voices,
            Err(error) if error == AppError::not_found() => VoiceFile::default(),
            Err(error) => return Err(error),
        };
        let mut restored = Vec::new();
        for mut sound in backup.sounds.into_iter().filter(is_safe) {
            if lock(&self.library).sound(&sound.id).is_some() {
                continue;
            }
            let original = self.original_file(&sound);
            let mut complete = extract(&mut zip, &archived(&original), &original)?;
            if sound.edit.is_some() {
                let edited = self.sound_file(&sound);
                complete &= extract(&mut zip, &archived(&edited), &edited)?;
            }
            if complete {
                // Projects are not part of a backup.
                (sound.project, sound.before) = (None, None);
                restored.push(sound);
            }
        }
        {
            let mut library = lock(&self.library);
            for collection in backup.collections {
                if library.collection_mut(&collection.id).is_none() {
                    library.collections.push(collection);
                }
            }
            library.sounds.extend(restored);
            for playlist in backup.playlists {
                if library.playlist_mut(&playlist.id).is_none() {
                    library.playlists.push(playlist);
                }
            }
            library.tidy_playlists();
        }
        self.announce_playlists();
        lock(&self.voices).merge(voices);
        self.library_changed();
        self.voices_changed();
        self.remote.mark(crate::remote::Topic::Everything);
        Ok(())
    }
}
