//! Tells the voice, the drums, the bass and the rest of a song apart. The program that does it comes
//! as a separate download, for those who want it.

use crate::{
    app::{self, App},
    error::{AppError, Result},
    util::{check_memory, is_safe_id, lock, Id},
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering::*},
        Arc, Mutex, TryLockError,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::AppHandle;
use yapdeck_stems::{Device, Error, Splitter};
use yapdeck_studio::{Pcm, PARTS};

/// It takes seconds to load and a lot of memory while it is there, so it stays this long.
const PATIENCE: Duration = Duration::from_secs(45);

/// Bytes of memory that have to be free for it.
const MEMORY: u64 = 1500 << 20;

pub type Parts = [Arc<Pcm>; PARTS];

#[derive(Default)]
pub struct Stems {
    /// Only one song is taken apart at a time.
    splitter: Mutex<Option<(Splitter, Instant)>>,
    /// Songs that are being taken apart or wait for it, with a flag that calls it off.
    busy: Mutex<HashMap<Id, Arc<AtomicBool>>>,
}

fn cannot(error: Error) -> AppError {
    match error {
        Error::Network(what) => AppError::new("stems", what),
        Error::Write(error) => error.into(),
    }
}

impl App {
    pub fn has_stems(&self) -> bool {
        yapdeck_sources::stems_ready(&self.paths.root).is_some()
    }

    /// Slow: takes a song apart, unless that was done before. `None` if it was cancelled.
    pub fn split_song(&self, id: &str, progress: impl Fn(f32) + Sync) -> Result<Option<Parts>> {
        if !is_safe_id(id) {
            return Err(AppError::not_found());
        }
        let off = lock(&self.stems.busy)
            .entry(id.to_owned())
            .or_default()
            .clone();
        let result = self.split_now(id, &off, &progress);
        lock(&self.stems.busy).remove(id);
        self.announce_split(id, None);
        if let Ok(Some(parts)) = &result {
            self.took_apart(id, parts);
        }
        result
    }

    pub fn cancel_split(&self, id: &str) {
        if let Some(off) = lock(&self.stems.busy).get(id) {
            off.store(true, Release);
        }
        self.announce_split(id, None);
    }

    fn split_now(
        &self,
        id: &str,
        off: &AtomicBool,
        progress: &(impl Fn(f32) + Sync),
    ) -> Result<Option<Parts>> {
        let tell = |done: f32| {
            progress(done);
            self.announce_split(id, Some(done));
        };
        tell(0.0);
        let store = self.dj_store()?;
        let (pcm, _) = self.learn(id)?;
        let mut splitter = loop {
            if off.load(Acquire) {
                return Ok(None);
            }
            match self.stems.splitter.try_lock() {
                Ok(splitter) => break splitter,
                Err(TryLockError::Poisoned(poisoned)) => break poisoned.into_inner(),
                Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(100)),
            }
        };
        // Whoever was here before may have done it.
        if let Some(parts) = store.parts(id) {
            return Ok(Some(parts));
        }
        check_memory(MEMORY)?;
        let folder = yapdeck_sources::stems_ready(&self.paths.root);
        let folder = folder.ok_or_else(|| AppError::new("stems", "not downloaded"))?;
        // On a thread of its own, because its helpers take over how urgent it is.
        let slot = &mut *splitter;
        let work = || -> Result<Option<Parts>> {
            yapdeck_engine::work_quietly();
            let (splitter, _) = match slot {
                Some(ready) => ready,
                empty => {
                    let fresh = Splitter::open(&folder, Device::Auto).map_err(cannot)?;
                    empty.insert((fresh, Instant::now()))
                }
            };
            let mut failed = None;
            let parts = store.write_parts(id, |writer| {
                let split = splitter.split(
                    pcm.frames(),
                    |at, out| pcm.read(at, out),
                    |parts| writer.push(parts),
                    |done| {
                        tell(done);
                        !off.load(Acquire)
                    },
                );
                split.map_err(|error| {
                    let text = error.to_string();
                    failed = Some(cannot(error));
                    std::io::Error::other(text)
                })
            });
            match (failed, parts) {
                (Some(error), _) => Err(error),
                (None, parts) => Ok(parts?),
            }
        };
        let result = thread::scope(|scope| scope.spawn(work).join());
        let result = result.unwrap_or_else(|_| Err(AppError::other("splitting was interrupted")));
        match (&result, &mut *splitter) {
            (Ok(_), Some((_, used))) => *used = Instant::now(),
            // Whatever went wrong should not go wrong again.
            (Err(_), ready) => *ready = None,
            _ => {}
        }
        drop(splitter);
        self.let_go_later();
        self.make_room();
        result
    }

    fn let_go_later(&self) {
        let handle = self.handle.clone();
        thread::spawn(move || {
            thread::sleep(PATIENCE + Duration::from_secs(1));
            app::with(&handle, |app| {
                let Ok(mut splitter) = app.stems.splitter.try_lock() else {
                    return;
                };
                if matches!(&*splitter, Some((_, used)) if used.elapsed() > PATIENCE) {
                    *splitter = None;
                }
            });
        });
    }
}

pub async fn install(handle: &AppHandle) -> Result<()> {
    let sources = app::with(handle, |app| app.sources().clone());
    let progress = |done| app::with(handle, |app| app.announce_stems(done));
    sources
        .install_stems(progress, yapdeck_stems::check)
        .await?;
    Ok(())
}
