//! The songs for the decks, and everything between the decks and the rest of the app.
//!
//! A song is decoded and listened to once. What was learned about it is kept in the data folder, the
//! decoded sound only in the cache.

use crate::{
    app::{self, App},
    audio,
    drafts::{self, DraftInfo},
    error::{AppError, Result},
    files::{extension, title_of, Arrival},
    mashup,
    model::{AddOptions, Origin, Sound},
    playback::Preview,
    stems::Parts,
    store::{self, Document},
    studio::rename_soon,
    util::{is_safe_id, lock, new_id, now_ms, Id},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::*},
        Arc, Condvar, Mutex, OnceLock, PoisonError,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use tauri::AppHandle;
use yapdeck_beat::{Key, Label, Section, Song};
use yapdeck_dj::{Action, Desk, Grid, Look, Outputs, Rig, Side, State, Track, DECKS};
use yapdeck_dsp::{ClipEdit, EffectConfig};
use yapdeck_engine::Decoder;
use yapdeck_studio::{link_or_copy, Pcm, Store};

/// Longest song or set that is taken, in seconds.
const LONGEST: f64 = 3.0 * 60.0 * 60.0;
/// Decoded songs are kept until they take this much room, in bytes.
const ROOM: u64 = 3 << 30;
/// And once the app closes, this much.
const ROOM_AFTER: u64 = 1 << 30;
/// Songs that only the sound editor knows are called this at the start.
const GUEST: &str = "guest-";
/// What playback calls a song that is being edited.
const TRIED: &str = "dj-edit";
/// What playback calls a song of the list that is listened to.
const LISTENED: &str = "dj-song";
/// Longest sound for a pad, in seconds.
const PAD: f64 = 60.0;
/// A song is not chosen again by itself until this many others have played.
const REST: usize = 12;

/// Where the file of a song is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Place {
    /// A sound of the library.
    Sound { id: Id },
    /// Wherever the user keeps it.
    File { path: PathBuf },
    /// Downloaded for the decks.
    Own { ext: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DjSong {
    pub id: Id,
    pub title: String,
    pub artist: Option<String>,
    pub place: Place,
    /// The sound of the library that the sound editor made of it. Saving that one changes the song.
    pub sound: Option<Id>,
    /// Goes up whenever it becomes another recording.
    pub take: u32,
    pub source: Option<Origin>,
    pub duration: f64,
    /// Milliseconds since 1970.
    pub added: u64,
    /// Version of what was learned about it, or 0 if nobody has listened yet.
    pub heard: u32,
    pub bpm: f32,
    pub key: Option<Key>,
    pub sure: f32,
    /// How much is going on in its strongest part, against other songs, 0 to 1.
    pub energy: f32,
    pub cues: Vec<Option<f64>>,
    /// What the user changed about it. Its file stays as it was.
    pub edit: Option<ClipEdit>,
    /// The voice, the drums and the rest have been told apart.
    pub split: bool,
    /// It could not be read.
    pub broken: bool,
}

impl Place {
    fn is_sound(&self, sound: &str) -> bool {
        matches!(self, Self::Sound { id } if id == sound)
    }
}

impl DjSong {
    /// Whether it changes together with this sound of the library.
    fn follows(&self, sound: &str) -> bool {
        self.place.is_sound(sound) || self.sound.as_deref() == Some(sound)
    }
}

impl Default for DjSong {
    fn default() -> Self {
        Self {
            id: Id::default(),
            title: String::new(),
            artist: None,
            place: Place::Own { ext: String::new() },
            sound: None,
            take: 0,
            source: None,
            duration: 0.0,
            added: 0,
            heard: 0,
            bpm: 0.0,
            key: None,
            sure: 0.0,
            energy: 0.0,
            cues: Vec::new(),
            edit: None,
            split: false,
            broken: false,
        }
    }
}

/// Where the part begins that everybody waits for.
fn best_part(song: &Song) -> f64 {
    let peak = |section: &&Section| section.label == Label::Peak;
    let best = song.sections.iter().find(peak);
    best.map_or(song.start, |section| section.from)
}

/// What is remembered between runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Crate {
    pub songs: Vec<DjSong>,
    /// What comes next when it mixes alone.
    pub queue: Vec<Id>,
    /// Goes on with songs that fit when the queue is empty.
    pub endless: bool,
    /// Others hear the decks.
    pub to_others: bool,
}

/// What the window draws.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub id: Id,
    #[serde(flatten)]
    pub song: Song,
    pub columns: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DjState {
    #[serde(flatten)]
    pub desk: State,
    pub to_others: bool,
    /// The user muted all sounds, so nobody hears the decks either.
    pub muted: bool,
    /// Seconds since recording began.
    pub recording: Option<f64>,
}

/// News about listening to songs.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listening {
    /// Songs that still wait.
    pub left: usize,
}

struct Tape {
    since: Instant,
    writer: thread::JoinHandle<std::io::Result<Arc<Pcm>>>,
}

/// A sound for the decks, with the time its file was written, as the user may edit it.
type Pad = (Option<SystemTime>, Arc<Pcm>);

#[derive(Default)]
pub struct Dj {
    songs: Mutex<Option<Crate>>,
    /// Recordings of the sound editor, treated like songs but not in the list.
    guests: Mutex<Vec<DjSong>>,
    desk: OnceLock<Desk>,
    store: OnceLock<Store>,
    /// What is on the decks.
    loaded: Mutex<[Option<Arc<Track>>; DECKS]>,
    /// Goes up with every load, so that of two loads for one deck the later one wins.
    turns: [AtomicUsize; DECKS],
    /// Songs that somebody is listening to right now.
    busy: Mutex<HashSet<Id>>,
    done: Condvar,
    waiting: Mutex<Vec<Id>>,
    is_listening: AtomicBool,
    is_minding: AtomicBool,
    played: Mutex<Vec<Id>>,
    pads: Mutex<HashMap<Id, Pad>>,
    tape: Mutex<Option<Tape>>,
    /// The last recording, until the next one.
    taped: Mutex<Option<Arc<Pcm>>>,
}

impl Dj {
    /// The desk, if anybody has used it yet.
    fn desk(&self) -> Option<&Desk> {
        self.desk.get()
    }
}

/// `Artist - Title` is how most files are called.
fn split_title(name: &str) -> (Option<String>, String) {
    match name.split_once(" - ") {
        Some((artist, title)) if !artist.trim().is_empty() && !title.trim().is_empty() => {
            (Some(artist.trim().to_owned()), title.trim().to_owned())
        }
        _ => (None, name.to_owned()),
    }
}

/// The mixer before anybody has touched it.
fn resting() -> State {
    static RESTING: OnceLock<State> = OnceLock::new();
    RESTING.get_or_init(|| Rig::new().state()).clone()
}

/// Takes out what uploaders add: `Song [Official Video] | Label` is only called `Song`.
fn plain_title(title: &str) -> String {
    const EXTRAS: [&str; 16] = [
        "official",
        "video",
        "audio",
        "lyric",
        "letra",
        "visuali",
        "copyright",
        "release",
        "ncs",
        "remaster",
        "explicit",
        "hd",
        "hq",
        "4k",
        "music",
        "clip",
    ];
    let is_extra = |part: &str| {
        let part = part.to_lowercase();
        let mut words = part.split(|c: char| !c.is_alphanumeric());
        words.any(|word| {
            EXTRAS
                .iter()
                .any(|extra| word == *extra || (extra.len() > 3 && word.starts_with(extra)))
        })
    };
    let first = title.split(" | ").next().unwrap_or(title);
    let mut plain = String::new();
    let mut rest = first;
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') {
            ')'
        } else {
            ']'
        };
        let Some(length) = rest[open..].find(close) else {
            break;
        };
        let (inside, after) = (&rest[open..=open + length], &rest[open + length + 1..]);
        plain.push_str(&rest[..open]);
        if !is_extra(inside) {
            plain.push_str(inside);
        }
        rest = after;
    }
    plain.push_str(rest);
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.is_empty() {
        title.to_owned()
    } else {
        plain
    }
}

impl App {
    fn dj_folder(&self) -> PathBuf {
        self.paths.root.join("dj")
    }

    fn dj_file(&self, name: &str) -> PathBuf {
        self.dj_folder().join(name)
    }

    fn dj_list(&self) -> PathBuf {
        self.dj_file("songs.json")
    }

    /// Runs `action` with the list of songs, which is read when it is first needed.
    pub fn with_crate<T>(&self, action: impl FnOnce(&mut Crate) -> T) -> T {
        let mut songs = lock(&self.dj.songs);
        let songs = songs.get_or_insert_with(|| store::load(&self.dj_list()));
        action(songs)
    }

    pub fn save_crate(&self) -> std::io::Result<()> {
        let Some(songs) = lock(&self.dj.songs).clone() else {
            return Ok(());
        };
        fs::create_dir_all(self.dj_folder())?;
        store::save(&self.dj_list(), &songs)
    }

    pub fn dj_store(&self) -> Result<&Store> {
        if let Some(store) = self.dj.store.get() {
            return Ok(store);
        }
        let store = Store::new(self.paths.decks())?;
        // Only songs are of use a second time.
        let passing = ["take-", "pad-", GUEST, mashup::PREFIX];
        store.forget_all(|name| passing.iter().any(|kind| name.starts_with(kind)));
        Ok(self.dj.store.get_or_init(|| store))
    }

    fn dj_desk(&self) -> &Desk {
        self.dj.desk.get_or_init(|| {
            let (ears, others) = (self.handle.clone(), self.handle.clone());
            let desk = Desk::new(Outputs {
                ears: Box::new(move || app::with(&ears, |app| app.engine.feed())),
                others: Box::new(move |level, delay| {
                    app::with(&others, |app| app.engine.share(level, delay))
                }),
            });
            desk.set_others(self.dj_level());
            desk
        })
    }

    pub fn dj_song(&self, id: &str) -> Result<DjSong> {
        let find = |songs: &mut Crate| songs.songs.iter().find(|song| song.id == id).cloned();
        if id.starts_with(GUEST) {
            let guests = lock(&self.dj.guests);
            let guest = guests.iter().find(|song| song.id == id).cloned();
            return guest.ok_or_else(AppError::not_found);
        }
        self.with_crate(find).ok_or_else(AppError::not_found)
    }

    fn change_song(&self, id: &str, change: impl FnOnce(&mut DjSong)) -> Option<DjSong> {
        if id.starts_with(GUEST) {
            let mut guests = lock(&self.dj.guests);
            let song = guests.iter_mut().find(|song| song.id == id)?;
            change(song);
            return Some(song.clone());
        }
        let song = self.with_crate(|songs| {
            let song = songs.songs.iter_mut().find(|song| song.id == id)?;
            change(song);
            Some(song.clone())
        });
        if let Some(song) = &song {
            self.saver.mark(Document::Dj);
            self.announce_dj_song(song);
        }
        song
    }

    fn song_file(&self, song: &DjSong) -> Result<PathBuf> {
        match &song.place {
            Place::Sound { id } => {
                let library = lock(&self.library);
                let sound = library.sound(id).ok_or_else(AppError::not_found)?;
                Ok(self.sound_file(sound))
            }
            Place::File { path } => Ok(path.clone()),
            Place::Own { ext } => Ok(self.dj_file(&format!("{}.{ext}", song.id))),
        }
    }

    // The list

    fn add_songs(&self, fresh: Vec<DjSong>) -> Vec<DjSong> {
        let added = self.with_crate(|songs| {
            let mut added = Vec::with_capacity(fresh.len());
            for song in fresh {
                // What is there already is only pointed at.
                let same = |known: &&DjSong| {
                    known.place == song.place && !matches!(song.place, Place::Own { .. })
                };
                match songs.songs.iter().find(same) {
                    Some(known) => added.push(known.clone()),
                    None => {
                        songs.songs.push(song.clone());
                        added.push(song);
                    }
                }
            }
            added
        });
        self.saver.mark(Document::Dj);
        self.listen_to(added.iter().map(|song| song.id.clone()).collect(), false);
        added
    }

    /// Takes in files, which stay where they are.
    pub fn dj_add_files(&self, paths: Vec<PathBuf>) -> Vec<DjSong> {
        let song = |path: PathBuf| {
            let duration = Decoder::open(&path).ok()?.duration();
            let (artist, title) = split_title(&title_of(&path));
            Some(DjSong {
                id: new_id(),
                title,
                artist,
                place: Place::File { path },
                duration: duration.map_or(0.0, f64::from),
                added: now_ms(),
                ..DjSong::default()
            })
        };
        self.add_songs(paths.into_iter().filter_map(song).collect())
    }

    pub fn dj_add_sounds(&self, ids: &[Id]) -> Vec<DjSong> {
        let songs = {
            let library = lock(&self.library);
            let known = ids.iter().filter_map(|id| library.sound(id));
            let song = |sound: &crate::model::Sound| {
                let (artist, title) = split_title(&sound.title);
                let author = sound
                    .source
                    .as_ref()
                    .and_then(|source| source.author.clone());
                DjSong {
                    id: new_id(),
                    title,
                    artist: artist.or(author),
                    place: Place::Sound {
                        id: sound.id.clone(),
                    },
                    source: sound.source.clone(),
                    duration: f64::from(sound.duration),
                    added: now_ms(),
                    ..DjSong::default()
                }
            };
            known.map(song).collect()
        };
        self.add_songs(songs)
    }

    /// Moves a download to the songs of the decks.
    pub fn dj_keep(&self, arrival: Arrival) -> Result<DjSong> {
        let id = new_id();
        let ext = extension(&arrival.path);
        fs::create_dir_all(self.dj_folder())?;
        let place = if arrival.keep_file {
            Place::File {
                path: arrival.path.clone(),
            }
        } else {
            fs::rename(&arrival.path, self.dj_file(&format!("{id}.{ext}")))?;
            Place::Own { ext }
        };
        let (artist, title) = split_title(&plain_title(&arrival.title));
        let author = arrival
            .source
            .as_ref()
            .and_then(|source| source.author.clone());
        let song = DjSong {
            id,
            title,
            artist: artist.or(author),
            place,
            source: arrival.source,
            duration: f64::from(arrival.analysis.duration),
            added: now_ms(),
            ..DjSong::default()
        };
        let mut added = self.add_songs(vec![song]);
        added.pop().ok_or_else(AppError::not_found)
    }

    /// Deletes songs with everything there is of them. Files that the user keeps somewhere, and
    /// sounds of the library, stay.
    pub fn dj_remove(&self, ids: &[Id]) {
        let gone = self.with_crate(|songs| {
            let (gone, kept) = std::mem::take(&mut songs.songs)
                .into_iter()
                .partition::<Vec<_>, _>(|song| ids.contains(&song.id));
            songs.songs = kept;
            songs.queue.retain(|id| !ids.contains(id));
            gone
        });
        self.saver.mark(Document::Dj);
        self.let_go_of(ids);
        for song in &gone {
            self.erase(&song.id);
            if let Place::Own { ext } = &song.place {
                self.erase_file(&song.id, ext);
            }
        }
    }

    /// Ends whatever is done with songs that are gone.
    fn let_go_of(&self, ids: &[Id]) {
        lock(&self.dj.waiting).retain(|id| !ids.contains(id));
        lock(&self.dj.played).retain(|id| !ids.contains(id));
        self.stop_sound(TRIED);
        self.stop_sound(LISTENED);
        self.forget_mashups_of(ids);
        for id in ids {
            self.cancel_split(id);
        }
        let mut loaded = lock(&self.dj.loaded);
        for (deck, slot) in loaded.iter_mut().enumerate() {
            if slot.as_ref().is_some_and(|track| ids.contains(&track.id)) {
                *slot = None;
                self.dj_desk().unload(deck);
            }
        }
    }

    fn erase_file(&self, id: &str, extension: &str) {
        // It comes from a file that anybody can write to.
        if is_safe_id(id) && !extension.contains(['/', '\\', '.']) {
            let _ = fs::remove_file(self.dj_file(&format!("{id}.{extension}")));
        }
    }

    /// Deletes what was made of a song or found out about it, but not the song.
    fn erase(&self, id: &str) {
        for extension in ["json", "json.bak", "wave"] {
            if is_safe_id(id) {
                let _ = fs::remove_file(self.dj_file(&format!("{id}.{extension}")));
            }
        }
        if let Ok(store) = self.dj_store() {
            store.forget(id);
        }
    }

    // Changing them

    /// Slow: changes a song, or makes it what it was. Its beats are found again. Decks that play it
    /// go on with what they have.
    pub fn dj_edit_song(&self, id: &str, edit: Option<ClipEdit>) -> Result<DjSong> {
        let edit = edit.filter(|edit| !edit.is_noop());
        let before = self.dj_song(id)?;
        if before.edit == edit {
            return Ok(before);
        }
        // Made before anything is lost, as there may be nothing left after the edit.
        let audio = match &edit {
            Some(edit) => Some(audio::edited(&self.song_file(&before)?, edit)?),
            None => None,
        };
        let cues = before.cues.iter();
        let cues =
            cues.map(|cue| cue.and_then(|at| moved(at, before.edit.as_ref(), edit.as_ref())));
        let cues = cues.collect();
        let store = || -> Result<()> {
            if let Some(audio) = audio {
                let store = self.dj_store()?;
                store.write(id, |writer| writer.push(audio.as_chunks::<2>().0))?;
            }
            Ok(())
        };
        self.renew_song(id, store, |song| (song.edit, song.cues) = (edit, cues))?;
        self.learn(id)?;
        self.load_again(id)?;
        self.dj_song(id)
    }

    /// Makes another recording of a song. Whatever was made of the old one or found out about it is
    /// forgotten before `store` puts the new one where it belongs. If that fails, the song stays as
    /// it was.
    fn renew_song(
        &self,
        id: &str,
        store: impl FnOnce() -> Result<()>,
        change: impl FnOnce(&mut DjSong),
    ) -> Result<()> {
        self.stop_sound(TRIED);
        self.stop_sound(LISTENED);
        self.cancel_split(id);
        self.forget_mashups_of(&[id.to_owned()]);
        self.reserve_song(id);
        self.erase(id);
        let stored = store();
        if stored.is_ok() {
            self.change_song(id, |song| {
                change(song);
                (song.heard, song.split, song.broken) = (0, false, false);
                song.take += 1;
            });
        }
        self.free_song(id);
        stored
    }

    /// Brings a song that has changed to the decks that hold it. Those that play it go on with what
    /// they have.
    fn load_again(&self, id: &str) -> Result<()> {
        let Some(desk) = self.dj.desk() else {
            return Ok(());
        };
        let state = desk.state();
        let resting = {
            let loaded = lock(&self.dj.loaded);
            let holds = |deck: &Side| {
                let track = loaded[*deck].as_ref();
                track.is_some_and(|track| track.id == id) && !state.decks[*deck].playing
            };
            (0..loaded.len()).filter(holds).collect::<Vec<_>>()
        };
        for deck in resting {
            self.dj_load(deck, id)?;
        }
        Ok(())
    }

    /// Slow: the sound of the library that the sound editor opens for a song. From now on, saving
    /// that sound changes the song as well.
    pub fn dj_to_studio(&self, id: &str) -> Result<Sound> {
        let song = self.dj_song(id)?;
        if song.edit.is_none() {
            let library = lock(&self.library);
            let place = match &song.place {
                Place::Sound { id } => Some(id),
                _ => None,
            };
            let mut known = song.sound.iter().chain(place);
            if let Some(sound) = known.find_map(|id| library.sound(id)) {
                return Ok(sound.clone());
            }
        }
        let draft = self.dj_draft_song(id)?;
        let options = AddOptions {
            title: Some(draft.title),
            ..AddOptions::default()
        };
        let sound = self.add_draft(&draft.id, options)?;
        self.change_song(id, |song| song.sound = Some(sound.id.clone()));
        Ok(sound)
    }

    /// A sound of the library has become another recording, and so do the songs that come from it.
    pub fn sound_renewed(&self, sound: &Sound) {
        let songs = self.with_crate(|songs| {
            let songs = songs.songs.iter();
            let follows = |song: &&DjSong| song.follows(&sound.id);
            songs.filter(follows).cloned().collect::<Vec<_>>()
        });
        let mut renewed = Vec::new();
        for song in songs {
            match self.follow_sound(&song, sound) {
                Ok(()) => renewed.push(song.id),
                Err(error) => {
                    self.report(Err(error));
                }
            }
        }
        if renewed.is_empty() {
            return;
        }
        let handle = self.handle.clone();
        // Whoever saves should not have to wait until the beats are found.
        thread::spawn(move || {
            yapdeck_engine::work_quietly();
            app::with(&handle, |app| {
                for id in &renewed {
                    let done = app.learn(id).and_then(|_| app.load_again(id));
                    app.report(done);
                }
            });
        });
    }

    fn follow_sound(&self, song: &DjSong, sound: &Sound) -> Result<()> {
        let id = song.id.as_str();
        let duration = f64::from(sound.duration);
        let fits = |cue: Option<f64>| cue.filter(|at| *at < duration);
        if song.place.is_sound(&sound.id) {
            // Its marks count from the start of what is left of it after its own edit.
            let shift = |song: &mut DjSong| {
                if song.edit.is_none() {
                    song.cues = song.cues.iter().copied().map(fits).collect();
                }
            };
            return self.renew_song(id, || Ok(()), shift);
        }
        // It gets a file of its own, so that it stays when the sound is deleted.
        let file = self.sound_file(sound);
        let ext = extension(&file);
        let fresh = self.dj_file(&format!("{id}.fresh"));
        fs::create_dir_all(self.dj_folder())?;
        let _ = fs::remove_file(&fresh);
        link_or_copy(&file, &fresh)?;
        let own = self.dj_file(&format!("{id}.{ext}"));
        let store = || -> Result<()> { Ok(rename_soon(&fresh, &own)?) };
        self.renew_song(id, store, |song| {
            // The edit is in the recording already.
            (song.place, song.edit) = (Place::Own { ext: ext.clone() }, None);
            song.cues = song.cues.iter().copied().map(fits).collect();
        })?;
        match &song.place {
            Place::Own { ext: old } if *old != ext => self.erase_file(id, old),
            _ => {}
        }
        Ok(())
    }

    /// Slow: lets the user hear an edit.
    pub fn dj_try_edit(&self, id: &str, edit: &ClipEdit) -> Result<()> {
        self.play_edited(TRIED, &self.dj_song(id)?, edit, 0.0)
    }

    /// Plays a song without a deck, from its best part on. Slow if it has an edit.
    pub fn dj_listen(&self, id: &str) -> Result<()> {
        let song = self.dj_song(id)?;
        let known = self.read_song(id).filter(|_| song.heard != 0);
        let start = known.as_ref().map_or(0.0, best_part) as f32;
        if let Some(edit) = &song.edit {
            return self.play_edited(LISTENED, &song, edit, start);
        }
        // As loud as most songs are, until somebody has listened to it.
        let (loudness, peak) = known.map_or((-10.0, 1.0), |known| (known.loudness, known.peak));
        let target = self.settings().loudness_target();
        self.preview(Preview {
            id: LISTENED.to_owned(),
            path: self.song_file(&song)?,
            duration: song.duration as f32,
            gain: crate::gain::for_sound(1.0, loudness, peak, target),
            start,
            to_others: false,
        });
        Ok(())
    }

    fn play_edited(&self, name: &str, song: &DjSong, edit: &ClipEdit, start: f32) -> Result<()> {
        let from = self.song_file(song)?;
        let file = self.paths.cache().join(format!("preview-{}.wav", new_id()));
        let analysis = audio::render(&from, edit, &file)?;
        let target = self.settings().loudness_target();
        self.preview(Preview {
            id: name.to_owned(),
            path: file.clone(),
            duration: analysis.duration,
            gain: crate::gain::for_sound(1.0, analysis.loudness, analysis.peak, target),
            start,
            to_others: false,
        });
        // The one before may still be fading out; the system deletes it once it is closed.
        if let Some(old) = lock(&self.last_preview).replace(file) {
            let _ = fs::remove_file(old);
        }
        Ok(())
    }

    /// Duration and peaks of a song without its edit.
    pub fn dj_song_wave(&self, id: &str, count: usize) -> Result<(f32, Vec<f32>)> {
        audio::waveform(&self.song_file(&self.dj_song(id)?)?, count.clamp(1, 4000))
    }

    /// Slow the first time: counts twice as many beats in a song, or half of them.
    pub fn dj_song_pace(&self, id: &str, twice: bool) -> Result<DjSong> {
        let holds = |track: &Option<Arc<Track>>| track.as_ref().is_some_and(|it| it.id == id);
        let deck = lock(&self.dj.loaded).iter().position(holds);
        if let Some(deck) = deck {
            // The desk does it, and it is remembered from there.
            self.dj_act(Action::PaceGrid { deck, twice });
            return self.dj_song(id);
        }
        let (_, mut song) = self.learn(id)?;
        let grid = Grid::new(&song.beats, song.downbeat, song.bpm);
        let next = grid.bpm() * if twice { 2.0 } else { 0.5 };
        if !(40.0..=250.0).contains(&next) {
            return self.dj_song(id);
        }
        let grid = grid.at_pace(twice);
        song.beats = grid.beats().iter().map(|beat| *beat as f32).collect();
        song.downbeat = grid.downbeat();
        song.bpm = grid.bpm() as f32;
        song.sure = 1.0;
        self.write_song(id, &song)?;
        let change = |known: &mut DjSong| (known.bpm, known.sure) = (song.bpm, 1.0);
        self.change_song(id, change).ok_or_else(AppError::not_found)
    }

    /// Slow: a song as a sound that can be tried, added or edited.
    pub fn dj_draft_song(&self, id: &str) -> Result<DraftInfo> {
        let song = self.dj_song(id)?;
        let title = match &song.artist {
            Some(artist) => format!("{artist} - {}", song.title),
            None => song.title.clone(),
        };
        let arrival = if song.edit.is_some() {
            let (pcm, _) = self.learn(id)?;
            self.arrival_of(&pcm, title)?
        } else {
            let from = self.song_file(&song)?;
            let analysis = audio::examine(&from)?;
            let keep_file = matches!(song.place, Place::File { .. });
            let path = if keep_file {
                from
            } else {
                let name = format!("song-{}.{}", new_id(), extension(&from));
                let copy = self.paths.cache().join(name);
                link_or_copy(&from, &copy)?;
                copy
            };
            Arrival {
                path,
                keep_file,
                title,
                source: song.source,
                analysis,
            }
        };
        Ok(self.keep_draft(arrival))
    }

    /// Makes a recording of the sound editor known here, so that it can be listened to, taken
    /// apart and mashed up like a song. The same `key` always stands for the same recording. Gone
    /// when the app closes.
    pub fn dj_guest(&self, key: &str, title: String, file: PathBuf, duration: f64) -> DjSong {
        let id = format!("{GUEST}{key}");
        let mut guests = lock(&self.dj.guests);
        if let Some(known) = guests.iter_mut().find(|song| song.id == id) {
            // The same recording can be in another project now.
            known.place = Place::File { path: file };
            return known.clone();
        }
        let song = DjSong {
            id,
            title,
            place: Place::File { path: file },
            duration,
            added: now_ms(),
            ..DjSong::default()
        };
        guests.push(song.clone());
        song
    }

    fn forget_guests(&self) {
        let guests = std::mem::take(&mut *lock(&self.dj.guests));
        for guest in &guests {
            self.erase(&guest.id);
        }
    }

    pub fn dj_rename(&self, id: &str, title: String, artist: Option<String>) -> Result<DjSong> {
        let change = |song: &mut DjSong| (song.title, song.artist) = (title, artist);
        self.change_song(id, change).ok_or_else(AppError::not_found)
    }

    pub fn dj_set_queue(&self, queue: Vec<Id>, endless: bool) {
        self.with_crate(|songs| (songs.queue, songs.endless) = (queue, endless));
        self.saver.mark(Document::Dj);
    }

    // Listening

    /// Learns about songs one after another, without getting in the way of anything.
    fn listen_to(&self, ids: Vec<Id>, first: bool) {
        {
            let mut waiting = lock(&self.dj.waiting);
            waiting.retain(|id| !ids.contains(id));
            // The last one is taken next.
            let at = if first { waiting.len() } else { 0 };
            waiting.splice(at..at, ids.into_iter().rev());
        }
        if self.dj.is_listening.swap(true, AcqRel) {
            return;
        }
        let handle = self.handle.clone();
        thread::spawn(move || {
            yapdeck_engine::work_quietly();
            app::with(&handle, |app| {
                while let Some(id) = app.next_to_hear() {
                    let _ = app.learn(&id);
                    let left = lock(&app.dj.waiting).len();
                    app.announce_dj_listening(&Listening { left });
                }
            });
        });
    }

    fn next_to_hear(&self) -> Option<Id> {
        let mut waiting = lock(&self.dj.waiting);
        while let Some(id) = waiting.pop() {
            if self
                .dj_song(&id)
                .is_ok_and(|song| song.heard != yapdeck_beat::VERSION)
            {
                return Some(id);
            }
        }
        // Under the same lock that new ones are added with, so none is left behind.
        self.dj.is_listening.store(false, Release);
        None
    }

    /// Songs that nobody has listened to yet, or that can be understood better now.
    pub fn dj_catch_up(&self) {
        self.check_parts();
        let ids = self.with_crate(|songs| {
            let is_new = |song: &&DjSong| song.heard != yapdeck_beat::VERSION && !song.broken;
            songs
                .songs
                .iter()
                .filter(is_new)
                .map(|song| song.id.clone())
                .collect::<Vec<_>>()
        });
        if !ids.is_empty() {
            self.listen_to(ids, false);
        }
    }

    /// Slow the first time: decodes a song and finds its beats. If somebody is already at it, this
    /// waits for them.
    pub fn learn(&self, id: &str) -> Result<(Arc<Pcm>, Song)> {
        self.reserve_song(id);
        let result = self.learn_now(id);
        self.free_song(id);
        if self.dj_song(id).is_err() {
            // It was deleted meanwhile.
            self.erase(id);
        }
        if let Err(error) = &result {
            // The file may only be on a disk that is not plugged in.
            if error.kind == "unsupported" {
                self.change_song(id, |song| song.broken = true);
            }
        }
        result
    }

    /// Waits until nobody else works on a song, and keeps others from it until it is released.
    fn reserve_song(&self, id: &str) {
        let mut busy = lock(&self.dj.busy);
        while busy.contains(id) {
            busy = self
                .dj
                .done
                .wait(busy)
                .unwrap_or_else(PoisonError::into_inner);
        }
        busy.insert(id.to_owned());
    }

    fn free_song(&self, id: &str) {
        lock(&self.dj.busy).remove(id);
        self.dj.done.notify_all();
    }

    fn learn_now(&self, id: &str) -> Result<(Arc<Pcm>, Song)> {
        let known = self.dj_song(id)?;
        let store = self.dj_store()?;
        let pcm = match store.get(id) {
            Some(pcm) => pcm,
            None => {
                let file = self.song_file(&known)?;
                if !file.exists() {
                    return Err(AppError::not_found());
                }
                self.make_room();
                match &known.edit {
                    Some(edit) => {
                        let audio = audio::edited(&file, edit)?;
                        store.write(id, |writer| writer.push(audio.as_chunks::<2>().0))?
                    }
                    None => store
                        .decode(id, &file, LONGEST, |_| {})
                        .map_err(AppError::unsupported)?,
                }
            }
        };
        if known.heard == yapdeck_beat::VERSION {
            if let Some(song) = self.read_song(id) {
                return Ok((pcm, song));
            }
        }
        let song = yapdeck_beat::analyse(pcm.frames(), |at, out| pcm.read(at, out));
        self.write_song(id, &song)?;
        fs::write(self.dj_file(&format!("{id}.wave")), &song.wave)?;
        let strongest = song
            .sections
            .iter()
            .map(|part| part.energy)
            .fold(0.0, f32::max);
        self.change_song(id, |known| {
            known.heard = song.version;
            known.duration = song.duration;
            known.bpm = song.bpm;
            known.key = song.key;
            known.sure = song.sure;
            known.energy = strongest;
            known.broken = false;
        });
        Ok((pcm, song))
    }

    fn read_song(&self, id: &str) -> Option<Song> {
        let text = fs::read(self.dj_file(&format!("{id}.json"))).ok()?;
        let song: Song = serde_json::from_slice(&text).ok()?;
        (song.version == yapdeck_beat::VERSION).then_some(song)
    }

    fn write_song(&self, id: &str, song: &Song) -> Result<()> {
        fs::create_dir_all(self.dj_folder())?;
        store::save(&self.dj_file(&format!("{id}.json")), song)?;
        Ok(())
    }

    /// Lets go of songs that were decoded long ago.
    pub fn make_room(&self) {
        if let Ok(store) = self.dj_store() {
            store.prune(ROOM);
            self.check_parts();
        }
    }

    /// Whether songs are still taken apart, as that may have been long ago.
    fn check_parts(&self) {
        let Ok(store) = self.dj_store() else { return };
        let changed = self.with_crate(|songs| {
            let mut changed = Vec::new();
            for song in &mut songs.songs {
                let split = store.has_parts(&song.id);
                if song.split != split {
                    song.split = split;
                    changed.push(song.clone());
                }
            }
            changed
        });
        for song in &changed {
            self.announce_dj_song(song);
        }
    }

    /// A song was taken apart. If it is on a deck, that is of use right away.
    pub fn took_apart(&self, id: &str, parts: &Parts) {
        let loaded = lock(&self.dj.loaded).clone();
        for track in loaded.iter().flatten().filter(|track| track.id == id) {
            let _ = track.stems.set(parts.clone());
            // Whoever mixes wants to know what each of them does.
            track.warm();
        }
        if self.change_song(id, |song| song.split = true).is_none() {
            // It was deleted meanwhile.
            self.erase(id);
        }
    }

    /// For when the app closes.
    pub fn put_decks_away(&self) {
        self.stop_decks();
        if let Some(desk) = self.dj.desk() {
            desk.stop_mashup();
        }
        if let Some(store) = self.dj.store.get() {
            *lock(&self.dj.loaded) = Default::default();
            lock(&self.dj.pads).clear();
            lock(&self.dj.taped).take();
            self.close_lab();
            self.forget_guests();
            store.prune(ROOM_AFTER);
        }
    }

    /// Slow the first time.
    pub fn dj_sheet(&self, id: &str) -> Result<Sheet> {
        let song = match self.read_song(id) {
            Some(song) if self.dj_song(id).is_ok() => song,
            _ => self.learn(id)?.1,
        };
        Ok(Sheet {
            id: id.to_owned(),
            song,
            columns: yapdeck_beat::COLUMNS,
        })
    }

    /// Coloured columns of the wave.
    pub fn dj_wave(&self, id: &str) -> Result<Vec<u8>> {
        if !is_safe_id(id) {
            return Err(AppError::not_found());
        }
        Ok(fs::read(self.dj_file(&format!("{id}.wave")))?)
    }

    // The decks

    /// Slow the first time: puts a song on a deck.
    pub fn dj_load(&self, deck: Side, id: &str) -> Result<()> {
        let turn = self.dj.turns.get(deck).ok_or_else(AppError::not_found)?;
        let mine = turn.fetch_add(1, AcqRel) + 1;
        // Whatever waits in the background waits a little longer.
        let (pcm, song) = self.learn(id)?;
        let known = self.dj_song(id)?;
        let title = known.title.clone();
        let track = Arc::new(Track::from_song(id.to_owned(), title, pcm, &song));
        let store = self.dj_store()?;
        store.touch(id);
        if let Some(parts) = store.parts(id) {
            let _ = track.stems.set(parts);
        }
        if turn.load(Acquire) != mine {
            return Ok(());
        }
        let desk = self.dj_desk();
        lock(&self.dj.loaded)[deck] = Some(track.clone());
        desk.load(deck, track.clone());
        desk.act(Action::Cues {
            deck,
            cues: known.cues.clone(),
        });
        let mut played = lock(&self.dj.played);
        played.retain(|other| other != id);
        played.push(id.to_owned());
        drop(played);
        // The system then has it in memory, and the disk can sleep.
        thread::spawn(move || {
            yapdeck_engine::work_quietly();
            track.warm();
        });
        self.mind_the_decks();
        Ok(())
    }

    /// Puts one of the ready-made looks on a deck, or takes it off.
    pub fn dj_look(&self, deck: Side, look: Option<&str>) -> Result<()> {
        let look = match look {
            Some(id) => Some(Look::preset(id).ok_or_else(AppError::not_found)?),
            None => None,
        };
        self.dj_desk().wear(deck, look);
        Ok(())
    }

    /// Effects that the user put together, for a whole deck.
    pub fn dj_effects(&self, deck: Side, effects: &[EffectConfig]) {
        let look = Look::own(effects);
        self.dj_desk()
            .wear(deck, look.has_effects().then_some(look));
    }

    pub fn dj_act(&self, action: Action) {
        let deck = match &action {
            Action::Hot { deck, .. } | Action::ClearHot { deck, .. } => Some((*deck, true)),
            Action::TurnGrid { deck, .. }
            | Action::ShiftGrid { deck, .. }
            | Action::PaceGrid { deck, .. } => Some((*deck, false)),
            _ => None,
        };
        self.dj_desk().act(action);
        if let Some((deck, cues)) = deck {
            self.remember_soon(deck, cues);
        }
        self.mind_the_decks();
    }

    /// Keeps cues or corrected beats for the next time, once the desk has seen to them.
    fn remember_soon(&self, deck: Side, cues: bool) {
        let handle = self.handle.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            app::with(&handle, |app| {
                let track = lock(&app.dj.loaded).get(deck).cloned().flatten();
                let Some(track) = track else { return };
                if cues {
                    let state = app.dj_desk().state();
                    let deck = &state.decks[deck];
                    if deck.track.as_ref() == Some(&track.id) {
                        let cues = deck.cues.to_vec();
                        app.change_song(&track.id, |song| song.cues = cues);
                    }
                    return;
                }
                let grid = track.grid();
                let Some(mut song) = app.read_song(&track.id) else {
                    return;
                };
                song.beats = grid.beats().iter().map(|beat| *beat as f32).collect();
                song.downbeat = grid.downbeat();
                song.bpm = grid.bpm() as f32;
                // The user has seen to it.
                song.sure = 1.0;
                if let Err(error) = app.write_song(&track.id, &song) {
                    app.report(Err(error));
                }
                app.change_song(&track.id, |known| (known.bpm, known.sure) = (song.bpm, 1.0));
            });
        });
    }

    pub fn dj_state(&self) -> DjState {
        let recording = lock(&self.dj.tape);
        DjState {
            desk: self.dj.desk().map_or_else(resting, Desk::state),
            to_others: self.with_crate(|songs| songs.to_others),
            muted: self.is_muted(),
            recording: recording
                .as_ref()
                .map(|tape| tape.since.elapsed().as_secs_f64()),
        }
    }

    /// Plays one of the user's sounds over the mix.
    pub fn dj_pad(&self, id: &str, on_beat: bool) -> Result<()> {
        let sound = lock(&self.library).sound(id).cloned();
        let sound = sound.ok_or_else(AppError::not_found)?;
        let gain = crate::playback::sound_gain(&sound, &self.settings());
        let file = self.sound_file(&sound);
        let written = fs::metadata(&file).and_then(|about| about.modified()).ok();
        let known = lock(&self.dj.pads).get(id).cloned();
        let pcm = match known {
            Some((same, pcm)) if same == written => pcm,
            _ => {
                let name = format!("pad-{}-{}", sound.id, new_id());
                let store = self.dj_store()?;
                let pcm = store.decode(&name, &file, PAD, |_| {});
                let pcm = pcm.map_err(AppError::unsupported)?;
                lock(&self.dj.pads).insert(sound.id.clone(), (written, pcm.clone()));
                pcm
            }
        };
        self.dj_desk().play_pad(id.to_owned(), pcm, gain, on_beat);
        Ok(())
    }

    /// Level at which others hear the decks.
    fn dj_level(&self) -> Option<f32> {
        let wanted = self.with_crate(|songs| songs.to_others);
        (wanted && !self.is_muted() && self.reaches_others()).then(|| self.settings().mic_volume)
    }

    pub fn dj_to_others(&self, on: bool) {
        self.with_crate(|songs| songs.to_others = on);
        self.saver.mark(Document::Dj);
        self.refresh_dj_level();
    }

    /// Call when sounds were muted, or when the way to others changed.
    pub fn refresh_dj_level(&self) {
        if let Some(desk) = self.dj.desk() {
            desk.set_others(self.dj_level());
        }
    }

    pub fn desk_plays_mashup(&self, mix: Arc<Pcm>, at: f64) {
        self.dj_desk().play_mashup(mix, at);
        self.mind_the_decks();
    }

    pub fn pause_mashup(&self, paused: bool) {
        self.dj_desk().pause_mashup(paused);
        self.mind_the_decks();
    }

    pub fn stop_mashup(&self) {
        if let Some(desk) = self.dj.desk() {
            desk.stop_mashup();
        }
    }

    /// False if the decks were silent anyway.
    pub fn stop_decks(&self) {
        if let Some(desk) = self.dj.desk() {
            desk.stop();
        }
    }

    // Alone

    /// Follows the decks while they play: tells the window, and brings the next song.
    fn mind_the_decks(&self) {
        if self.dj.is_minding.swap(true, AcqRel) {
            return;
        }
        let handle = self.handle.clone();
        thread::spawn(move || {
            let mut was_playing = None;
            let mut idle = Instant::now();
            loop {
                thread::sleep(Duration::from_millis(150));
                let goes_on = app::with(&handle, |app| {
                    let Some(desk) = app.dj.desk() else {
                        return false;
                    };
                    let state = desk.peek();
                    let playing = state.decks.iter().any(|deck| deck.playing)
                        || state.mashup.is_some_and(|mashup| mashup.playing);
                    if was_playing != Some(playing) {
                        was_playing = Some(playing);
                        app.announce_dj_playing(playing);
                    }
                    if state.auto.on {
                        if let Some(deck) = state.auto.wants {
                            app.bring_next(deck, &state);
                        }
                    }
                    if playing || state.auto.on {
                        idle = Instant::now();
                    }
                    idle.elapsed() < Duration::from_secs(3)
                });
                if !goes_on {
                    app::with(&handle, |app| app.dj.is_minding.store(false, Release));
                    return;
                }
            }
        });
    }

    fn bring_next(&self, deck: Side, state: &State) {
        let queued = self.with_crate(|songs| {
            let known: HashSet<&Id> = songs.songs.iter().map(|song| &song.id).collect();
            songs.queue.retain(|id| known.contains(id));
            (!songs.queue.is_empty()).then(|| songs.queue.remove(0))
        });
        let next = match queued {
            Some(id) => {
                self.saver.mark(Document::Dj);
                self.announce_dj_queue();
                Some(id)
            }
            None => self.choose_next(state),
        };
        let Some(id) = next else {
            // Nothing left: the last song plays to its end.
            if !state.decks.iter().any(|deck| deck.playing) {
                self.dj_desk().act(Action::Auto { on: false });
            }
            return;
        };
        if let Err(error) = self.dj_load(deck, &id) {
            // It is not tried again in this set.
            lock(&self.dj.played).push(id);
            self.report(Err(error));
        }
        // The desk needs a moment before it stops asking.
        thread::sleep(Duration::from_millis(60));
    }

    /// A song that goes well with the one that plays and was not heard lately.
    fn choose_next(&self, state: &State) -> Option<Id> {
        let current = state.decks.iter().find(|deck| deck.playing);
        let current = current.and_then(|deck| deck.track.clone());
        let played = lock(&self.dj.played).clone();
        self.with_crate(|songs| {
            if !songs.endless {
                return None;
            }
            let from = songs
                .songs
                .iter()
                .find(|song| Some(&song.id) == current.as_ref());
            let is_song = |song: &&DjSong| {
                song.heard > 0
                    && !song.broken
                    && song.duration > 45.0
                    && Some(&song.id) != current.as_ref()
            };
            let rested = |song: &DjSong| {
                let ago = played.iter().rev().position(|id| *id == song.id);
                ago.map_or(0.0, |ago| (REST as f32 - ago as f32).max(0.0))
            };
            let cost = |song: &DjSong| from.map_or(0.0, |from| distance(from, song)) + rested(song);
            let all = songs.songs.iter().filter(is_song);
            all.min_by(|a, b| cost(a).total_cmp(&cost(b)))
                .map(|song| song.id.clone())
        })
    }

    /// Puts songs in an order in which each goes well into the next.
    pub fn dj_arrange(&self, ids: Vec<Id>) -> Vec<Id> {
        let songs = self.with_crate(|songs| {
            let find = |id: &Id| songs.songs.iter().find(|song| song.id == *id).cloned();
            ids.iter().filter_map(find).collect::<Vec<_>>()
        });
        arrange(songs)
    }

    // Recording

    pub fn dj_record(&self) -> Result<()> {
        let mut tape = lock(&self.dj.tape);
        if tape.is_some() {
            return Ok(());
        }
        let pieces = self.dj_desk().record();
        let name = format!("take-{}", new_id());
        self.dj_store()?;
        let handle = self.handle.clone();
        let writer = thread::spawn(move || {
            app::with(&handle, |app| {
                let store = app
                    .dj_store()
                    .map_err(|error| std::io::Error::other(error.detail.unwrap_or_default()))?;
                store.write(&name, |writer| {
                    let most = (LONGEST * 48_000.0) as usize;
                    let mut count = 0;
                    for piece in pieces {
                        count += piece.len();
                        writer.push(&piece)?;
                        if count > most {
                            break;
                        }
                    }
                    Ok(())
                })
            })
        });
        *tape = Some(Tape {
            since: Instant::now(),
            writer,
        });
        Ok(())
    }

    /// Ends the recording. Returns how long it is, in seconds.
    pub fn dj_stop_recording(&self) -> Result<f64> {
        let tape = lock(&self.dj.tape).take().ok_or_else(AppError::not_found)?;
        self.dj_desk().stop_recording();
        let pcm = tape.writer.join();
        let pcm = pcm.map_err(|_| AppError::other("the recording was interrupted"))??;
        let duration = pcm.duration();
        *lock(&self.dj.taped) = Some(pcm);
        Ok(duration)
    }

    fn last_take(&self) -> Result<Arc<Pcm>> {
        lock(&self.dj.taped).clone().ok_or_else(AppError::not_found)
    }

    /// Slow: writes the last recording to a file. What kind of file is up to its name.
    pub fn dj_export(&self, path: &Path) -> Result<()> {
        let pcm = self.last_take()?;
        Ok(yapdeck_studio::save(&pcm, path)?)
    }

    /// Slow: the last recording as a sound that can be tried, added or edited.
    pub fn dj_draft(&self, title: String) -> Result<DraftInfo> {
        let pcm = self.last_take()?;
        Ok(self.keep_draft(self.arrival_of(&pcm, title)?))
    }

    /// Slow: a recording as a file that something can be done with.
    pub fn arrival_of(&self, pcm: &Pcm, title: String) -> Result<Arrival> {
        if pcm.duration() > f64::from(audio::LONGEST) {
            return Err(AppError::unsupported("longer than 30 minutes"));
        }
        let path = self.paths.cache().join(format!("mix-{}.mp3", new_id()));
        yapdeck_studio::save(pcm, &path)?;
        let analysis = audio::examine(&path)?;
        Ok(Arrival {
            path,
            keep_file: false,
            title,
            source: None,
            analysis,
        })
    }
}

/// Downloads a search result for the decks.
pub async fn download(handle: &AppHandle, hit: &yapdeck_sources::SoundHit) -> Result<DjSong> {
    let arrival = drafts::download(handle, hit).await?;
    app::with(handle, |app| app.dj_keep(arrival))
}

/// Where a moment of a song is after another edit, in seconds. `None` if it was cut off.
fn moved(at: f64, from: Option<&ClipEdit>, to: Option<&ClipEdit>) -> Option<f64> {
    let speed = |edit: &ClipEdit| f64::from(edit.speed).max(0.01);
    let original = match from {
        // Backwards, a mark means something else.
        Some(edit) if edit.reverse => return None,
        Some(edit) => f64::from(edit.start) + at * speed(edit),
        None => at,
    };
    match to {
        Some(edit) if edit.reverse => None,
        Some(edit) => {
            let end = edit.end.map_or(f64::INFINITY, f64::from);
            let start = f64::from(edit.start);
            (start..end)
                .contains(&original)
                .then(|| (original - start) / speed(edit))
        }
        None => Some(original),
    }
}

/// How far two songs are apart for a DJ. Under 1 is a good match.
fn distance(from: &DjSong, to: &DjSong) -> f32 {
    let tempo = if from.bpm > 0.0 && to.bpm > 0.0 {
        let octaves = (to.bpm / from.bpm).log2();
        (octaves - octaves.round()).abs() * 10.0
    } else {
        1.5
    };
    let key = match (from.key, to.key) {
        (Some(a), Some(b)) => a.distance(b) * 0.6,
        _ => 0.5,
    };
    let same_artist = from.artist.is_some() && from.artist == to.artist;
    let drop = (from.energy - to.energy - 0.15).max(0.0);
    tempo + key + drop * 2.0 + if same_artist { 0.8 } else { 0.0 }
}

/// The best way through all songs: the closest next one from every start, then swapped around for as
/// long as that helps.
fn arrange(songs: Vec<DjSong>) -> Vec<Id> {
    let count = songs.len();
    if count < 3 {
        return songs.into_iter().map(|song| song.id).collect();
    }
    let cost: Vec<Vec<f32>> = songs
        .iter()
        .map(|a| songs.iter().map(|b| distance(a, b)).collect())
        .collect();
    // Calm at first, and the strongest songs after three quarters.
    let highest = songs.iter().map(|song| song.bpm).fold(1.0, f32::max);
    let arc = |song: usize, place: usize| {
        let at = place as f32 / (count - 1) as f32;
        let goal = if at < 0.75 {
            0.6 + 0.4 * at / 0.75
        } else {
            1.0 - (at - 0.75)
        };
        let own = songs[song].bpm / highest;
        (own - goal).abs()
    };
    let total = |order: &[usize]| {
        let ways: f32 = order.windows(2).map(|pair| cost[pair[0]][pair[1]]).sum();
        let shape: f32 = order
            .iter()
            .enumerate()
            .map(|(place, song)| arc(*song, place))
            .sum();
        ways + shape
    };
    let walk = |start: usize| {
        let mut order = vec![start];
        while order.len() < count {
            let last = order[order.len() - 1];
            let left = (0..count).filter(|song| !order.contains(song));
            let next = left.min_by(|a, b| cost[last][*a].total_cmp(&cost[last][*b]));
            order.extend(next);
        }
        order
    };
    let starts = (0..count).step_by(count.div_ceil(24));
    let mut best = starts
        .map(walk)
        .min_by(|a, b| total(a).total_cmp(&total(b)))
        .unwrap_or_default();
    let mut least = total(&best);
    for _ in 0..20 {
        let before = least;
        for from in 0..count {
            for to in 0..count {
                if from == to {
                    continue;
                }
                let mut moved = best.clone();
                let song = moved.remove(from);
                moved.insert(to, song);
                let mut turned = best.clone();
                turned[from.min(to)..=from.max(to)].reverse();
                for order in [moved, turned] {
                    let now = total(&order);
                    if now < least - 1e-4 {
                        (least, best) = (now, order);
                    }
                }
            }
        }
        if least >= before || count > 80 {
            break;
        }
    }
    best.into_iter().map(|at| songs[at].id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_stay_where_they_were_in_the_music() {
        let cut = ClipEdit {
            start: 10.0,
            end: Some(50.0),
            speed: 2.0,
            ..ClipEdit::default()
        };
        assert_eq!(moved(30.0, None, Some(&cut)), Some(10.0));
        assert_eq!(moved(10.0, Some(&cut), None), Some(30.0));
        assert_eq!(moved(5.0, None, Some(&cut)), None);
        assert_eq!(moved(60.0, None, Some(&cut)), None);
        assert_eq!(moved(7.0, Some(&cut), Some(&cut)), Some(7.0));
    }

    #[test]
    fn songs_follow_the_sounds_they_come_from() {
        let from = |place: Place, sound: Option<&str>| DjSong {
            place,
            sound: sound.map(Into::into),
            ..DjSong::default()
        };
        let own = || Place::Own { ext: "mp3".into() };
        assert!(from(Place::Sound { id: "a".into() }, None).follows("a"));
        assert!(from(own(), Some("a")).follows("a"));
        assert!(!from(own(), Some("a")).follows("b"));
        assert!(!from(own(), None).follows("a"));
        // Lists of earlier versions know nothing about it.
        let old: DjSong = serde_json::from_str(r#"{"id":"x","title":"T"}"#).unwrap();
        assert_eq!((old.sound, old.take), (None, 0));
    }

    #[test]
    fn titles_lose_what_uploaders_add() {
        for (title, plain) in [
            (
                "Alan Walker - Fade [COPYRIGHTED NCS Release]",
                "Alan Walker - Fade",
            ),
            (
                "Lost Sky - Fearless pt.II (feat. Chris Linton) | Trap | NCS",
                "Lost Sky - Fearless pt.II (feat. Chris Linton)",
            ),
            ("Song (Official Music Video) [4K] (Remix)", "Song (Remix)"),
            ("Broken (bracket", "Broken (bracket"),
            ("(Official Video)", "(Official Video)"),
        ] {
            assert_eq!(plain_title(title), plain);
        }
    }

    fn song(id: &str, bpm: f32, tonic: u8) -> DjSong {
        DjSong {
            id: id.into(),
            bpm,
            key: Some(Key {
                tonic,
                minor: false,
            }),
            energy: 1.0,
            ..DjSong::default()
        }
    }

    #[test]
    fn songs_that_fit_end_up_next_to_each_other() {
        let songs = vec![
            song("fast", 140.0, 0),
            song("slow", 100.0, 0),
            song("middle", 120.0, 0),
            song("quick", 130.0, 0),
            song("easy", 110.0, 0),
        ];
        assert_eq!(arrange(songs), ["slow", "easy", "middle", "quick", "fast"]);
        assert!(arrange(Vec::new()).is_empty());
    }

    #[test]
    fn half_the_tempo_is_the_same_tempo() {
        let a = song("a", 140.0, 0);
        assert!(distance(&a, &song("b", 70.0, 0)) < 0.01);
        assert!(distance(&a, &song("c", 100.0, 0)) > 3.0);
        assert!(distance(&a, &song("d", 140.0, 6)) > distance(&a, &song("e", 140.0, 7)));
    }

    #[test]
    fn names_of_files_are_understood() {
        assert_eq!(
            split_title("Someone - A Song"),
            (Some("Someone".into()), "A Song".into())
        );
        assert_eq!(split_title("just-a-song"), (None, "just-a-song".into()));
        assert_eq!(split_title(" - x"), (None, " - x".into()));
    }

    #[test]
    fn the_list_survives_being_saved() {
        let songs = Crate {
            songs: vec![DjSong {
                place: Place::File {
                    path: "C:/music/a.mp3".into(),
                },
                cues: vec![None, Some(3.5)],
                ..song("a", 128.0, 3)
            }],
            queue: vec!["a".into()],
            ..Crate::default()
        };
        let text = serde_json::to_string(&songs).unwrap();
        let read: Crate = serde_json::from_str(&text).unwrap();
        assert_eq!(read.songs, songs.songs);
        assert_eq!(read.queue, songs.queue);
        assert!(serde_json::from_str::<Crate>("{}")
            .unwrap()
            .songs
            .is_empty());
    }
}
