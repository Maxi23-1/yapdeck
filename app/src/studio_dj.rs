//! What the sound editor has of a DJ: mixes between songs, drops, songs taken apart, and mashups.
//!
//! The window sends a project and gets another one back, together with the recordings that this one
//! needs. It decides whether to keep it, so nothing here changes the project that is open.

use crate::{
    app::App,
    error::{AppError, Result},
    mashup::Names as MashupNames,
    studio::{media_file, Open},
    util::{is_safe_id, lock, Id},
};
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc, Mutex, OnceLock,
    },
    thread,
};
use yapdeck_beat::Song;
use yapdeck_studio::{
    dj::{self, Drop, Extra, Join, Joined, Moment, Names, Note, Songs},
    save, Frame, Media, PartOf, Pcm, Project, Store,
};

/// Recordings that are listened to at the same time.
const EARS: usize = 3;
/// Shorter ones have no beat worth looking for, in seconds.
const SHORTEST: f64 = 4.0;
/// A part whose loudest moment is below this is silent.
const SILENT: f32 = 0.01;

/// Filled once somebody has listened. `None` if there was nothing to listen to.
type Slot = Arc<OnceLock<Option<Arc<Song>>>>;

/// What was found out about the recordings of a project. Whoever asks for one that somebody listens
/// to already waits for them.
#[derive(Default)]
pub struct Heard(Mutex<HashMap<Id, Slot>>);

#[derive(Clone, Debug, Serialize)]
pub struct MixDone {
    project: Project,
    joins: Vec<Joined>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DropDone {
    project: Project,
    from: f64,
    at: f64,
    until: f64,
    beats: f64,
    jumped: bool,
    notes: Vec<Note>,
}

/// One of the parts of a song.
#[derive(Clone, Debug, Serialize)]
pub struct Piece {
    media: Media,
    /// How much louder it has to be played, because it was stored more quietly.
    gain: f32,
}

fn cannot(error: dj::Error) -> AppError {
    let kind = match error {
        dj::Error::Gone => return AppError::not_found(),
        dj::Error::TooShort => "tooShort",
        dj::Error::NeedsParts => "needsParts",
    };
    AppError::new(kind, error)
}

/// The song that a recording is, or is a part of.
fn song_of(project: &Project, media: &str) -> Id {
    let known = project.media.iter().find(|known| known.id == media);
    let part = known.and_then(|known| known.part.as_ref());
    part.map_or(media, |part| part.song.as_str()).to_owned()
}

impl App {
    /// Slow the first time: listens to a recording of the open project.
    pub fn studio_song(&self, media: &str) -> Result<Arc<Song>> {
        let open = self.open_studio()?;
        let slot = lock(&open.heard.0)
            .entry(media.to_owned())
            .or_default()
            .clone();
        let listen = || {
            let (_, pcm) = self.recording(media).ok()?;
            let song = yapdeck_beat::analyse(pcm.frames(), |at, out| pcm.read(at, out));
            // The picture of it is only for the decks.
            Some(Arc::new(Song {
                wave: Vec::new(),
                ..song
            }))
        };
        let song = slot.get_or_init(listen).clone();
        if song.is_none() {
            lock(&open.heard.0).remove(media);
        }
        song.ok_or_else(|| AppError::unsupported("it could not be decoded"))
    }

    /// Slow the first time: what there is to know about the recordings behind some clips.
    fn songs_behind(
        &self,
        project: &Project,
        is_of_use: impl Fn(&yapdeck_studio::Clip) -> bool,
    ) -> Songs {
        let long = |id: &str| {
            let known = project.media.iter().find(|media| media.id == id);
            known.is_some_and(|media| media.duration >= SHORTEST)
        };
        let mut wanted: Vec<Id> = project
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .filter(|clip| is_of_use(clip) && long(&clip.media))
            .map(|clip| clip.media.clone())
            .collect();
        wanted.sort();
        wanted.dedup();
        // Whole songs first. A part stands for its song only if that is not there any more.
        let mut ids: Vec<Id> = wanted.iter().map(|id| song_of(project, id)).collect();
        ids.sort();
        ids.dedup();
        let songs = Mutex::new(Songs::new());
        let next = Mutex::new(ids.into_iter());
        thread::scope(|scope| {
            for _ in 0..EARS {
                scope.spawn(|| {
                    yapdeck_engine::work_quietly();
                    loop {
                        let Some(id) = lock(&next).next() else { return };
                        if let Ok(song) = self.studio_song(&id) {
                            lock(&songs).insert(id, song);
                        }
                    }
                });
            }
        });
        let mut songs = songs
            .into_inner()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for id in wanted {
            if !songs.contains_key(&song_of(project, &id)) {
                if let Ok(song) = self.studio_song(&id) {
                    songs.insert(id, song);
                }
            }
        }
        songs
    }

    /// Slow: makes the recordings that a project needs, and keeps them as files of the open one.
    fn make_extras(&self, open: &Open, extras: &[Extra]) -> Result<()> {
        // Two that want the same one would get in each other's way.
        let _making = lock(&open.making);
        let store = &open.live.store;
        for extra in extras {
            let file = open.folder.join(media_file(&extra.media));
            if file.exists() {
                continue;
            }
            for (media, speed, pitch) in extra.recipe.needs() {
                open.settle(Some(&media));
                let name = Store::variant(&media, speed, pitch);
                open.claim(&name, || store.make_variant(&media, speed, pitch))?;
            }
            save(&*extra.make(store)?, &file)?;
        }
        Ok(())
    }

    /// Slow the first time: mixes the songs of `row`, each of them any clip of it, into each other.
    pub fn studio_mix(
        &self,
        project: Project,
        row: &[Id],
        joins: &[Join],
        names: &Names,
    ) -> Result<MixDone> {
        let open = self.open_studio()?;
        let songs = self.songs_behind(&project, |clip| row.contains(&clip.id));
        let mut new_id = crate::util::new_id;
        let mixed = dj::mix(&project, &songs, row, joins, names, &mut new_id).map_err(cannot)?;
        self.make_extras(&open, &mixed.extras)?;
        let heard: Vec<_> = mixed
            .joins
            .iter()
            .map(|join| (join.from, join.to))
            .collect();
        make_heard(&open, &mixed.project, &heard);
        Ok(MixDone {
            project: mixed.project,
            joins: mixed.joins,
        })
    }

    /// Slow the first time.
    pub fn studio_drop(&self, project: Project, wish: &Drop, names: &Names) -> Result<DropDone> {
        /// Seconds around the place in which songs matter.
        const NEAR: f64 = 20.0;
        let open = self.open_studio()?;
        let songs = self.songs_behind(&project, |clip| {
            clip.start < wish.at + NEAR && clip.end() > wish.at - NEAR
        });
        let mut new_id = crate::util::new_id;
        let done = dj::drop(&project, &songs, wish, names, &mut new_id).map_err(cannot)?;
        self.make_extras(&open, &done.extras)?;
        make_heard(&open, &done.project, &[(done.from, done.until)]);
        Ok(DropDone {
            project: done.project,
            from: done.from,
            at: done.at,
            until: done.until,
            beats: done.beats,
            jumped: done.jumped,
            notes: done.notes,
        })
    }

    /// Slow the first time: good places for a drop in the open project.
    pub fn studio_moments(&self) -> Result<Vec<Moment>> {
        const SONG: f64 = 20.0;
        let project = self.open_studio()?.live.project();
        let songs = self.songs_behind(&project, |clip| clip.length >= SONG);
        Ok(dj::moments(&project, &songs))
    }

    /// Makes recordings of the open project known to what works on songs. Returns what they are
    /// called there.
    pub fn studio_guests(&self, media: &[Media]) -> Result<Vec<Id>> {
        let open = self.open_studio()?;
        let guest = |media: &Media| {
            if !is_safe_id(&media.id) || !is_safe_id(&media.ext) {
                return Err(AppError::not_found());
            }
            let file = open.folder.join(media_file(media));
            let song = self.dj_guest(&media.id, media.name.clone(), file, media.duration);
            Ok(song.id)
        };
        media.iter().map(guest).collect()
    }

    /// Slow: takes a recording apart. Parts in which there is nothing are left out. `None` if it
    /// was cancelled.
    pub fn studio_split(&self, media: &Media) -> Result<Option<Vec<Piece>>> {
        let open = self.open_studio()?;
        let guest = self.studio_guests(std::slice::from_ref(media))?;
        let Some(parts) = self.split_song(&guest[0], |_| {})? else {
            return Ok(None);
        };
        let _making = lock(&open.making);
        let mut pieces = Vec::new();
        for (part, pcm) in parts.iter().enumerate() {
            let peak = highest(pcm);
            if peak < SILENT {
                continue;
            }
            // A part can be louder than the song it is from, and a file cannot hold that.
            let gain = (peak / 0.99).max(1.0);
            let piece = Media {
                id: format!("{}-part{part}", media.id),
                name: media.name.clone(),
                ext: "wav".into(),
                duration: pcm.duration(),
                part: Some(PartOf {
                    song: media.id.clone(),
                    part: part as u8,
                }),
            };
            let file = open.folder.join(media_file(&piece));
            if !file.exists() {
                let store = &open.live.store;
                let kept = open.claim(&piece.id, || {
                    store.write(&piece.id, |out| {
                        each(pcm, |audio| {
                            let quieter = |frame: &Frame| frame.map(|x| x / gain);
                            out.push(&audio.iter().map(quieter).collect::<Vec<_>>())
                        })
                    })
                })?;
                save(&kept, &file)?;
            }
            pieces.push(Piece { media: piece, gain });
        }
        Ok(Some(pieces))
    }

    /// Slow: only whoever sings in a recording.
    pub fn studio_singer(&self, media: &Media) -> Result<Arc<Pcm>> {
        let guest = self.studio_guests(std::slice::from_ref(media))?;
        let parts = self.split_song(&guest[0], |_| {})?;
        let [singer, ..] = parts.ok_or_else(|| AppError::new("cancelled", "called off"))?;
        Ok(singer)
    }

    /// Slow: brings the last mashup into the open project, or makes one of its own out of it. The
    /// window puts the tracks where they belong.
    pub fn studio_take_mashup(&self, names: MashupNames, fresh: bool) -> Result<Project> {
        let (mut project, pcms) = self.mashup_tracks(names)?;
        if fresh {
            project = self.adopt_project(project, pcms)?;
        } else {
            let open = self.open_studio()?;
            for media in &mut project.media {
                let pcm = pcms.get(&media.id).ok_or_else(AppError::not_found)?;
                media.ext = "wav".into();
                save(pcm, &open.folder.join(media_file(media)))?;
            }
            open.expect(&project.media);
            open.prepare(&self.handle);
        }
        self.forget_mashup();
        Ok(project)
    }
}

/// Makes what is about to be heard at another speed or pitch, so that it does not begin in silence.
/// If something cannot be made, whoever plays the project says so.
fn make_heard(open: &Open, project: &Project, stretches: &[(f64, f64)]) {
    /// Seconds before and after each stretch.
    const AROUND: f64 = 10.0;
    const AT_ONCE: usize = 3;
    let clips = project.tracks.iter().flat_map(|track| &track.clips);
    let mut wanted: Vec<(&str, f64, f64)> = Vec::new();
    for clip in clips.filter(|clip| clip.speed != 1.0 || clip.pitch != 0.0) {
        let near = |(from, to): &(f64, f64)| clip.start < to + AROUND && clip.end() > from - AROUND;
        let one = (clip.media.as_str(), clip.speed, clip.pitch);
        if stretches.iter().any(near) && !wanted.contains(&one) {
            wanted.push(one);
        }
    }
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..wanted.len().min(AT_ONCE) {
            scope.spawn(|| {
                while let Some((media, speed, pitch)) = wanted.get(next.fetch_add(1, Relaxed)) {
                    open.settle(Some(media));
                    let name = Store::variant(media, *speed, *pitch);
                    let made = || open.live.store.make_variant(media, *speed, *pitch);
                    let _ = open.claim(&name, made);
                }
            });
        }
    });
}

/// Goes through a whole recording.
fn each(pcm: &Pcm, mut take: impl FnMut(&[Frame]) -> std::io::Result<()>) -> std::io::Result<()> {
    let mut audio = vec![[0.0; 2]; 48_000];
    let mut at = 0;
    while at < pcm.frames() {
        let count = (pcm.frames() - at).min(audio.len() as i64) as usize;
        pcm.read(at, &mut audio[..count]);
        take(&audio[..count])?;
        at += count as i64;
    }
    Ok(())
}

fn highest(pcm: &Pcm) -> f32 {
    let mut peak = 0.0f32;
    let _ = each(pcm, |audio| {
        peak = audio
            .iter()
            .flatten()
            .fold(peak, |peak, x| peak.max(x.abs()));
        Ok(())
    });
    peak
}
