//! Listens to an edit while it is still being made. The recording is decoded once, when the dialog
//! opens, and every change is heard at once. Only saving renders the whole of it.

use crate::{
    app::App,
    audio,
    error::Result,
    gain,
    util::{lock, new_id, Id},
};
use std::{path::PathBuf, sync::Arc};
use yapdeck_dsp::ClipEdit;
use yapdeck_engine::Play;
use yapdeck_studio::{Pcm, Trial, Tryout};

/// What playback calls whatever is being tried. Its position is a moment of the recording.
pub const TRIED: &str = "try-edit";
/// What the decoded recordings are called in the store of the decks.
pub const PREFIX: &str = "tried-";

/// The recording that the dialog is open for.
pub struct Tried {
    id: Id,
    /// In the store.
    name: String,
    pcm: Arc<Pcm>,
    gain: f32,
    trial: Option<Arc<Trial>>,
}

impl App {
    /// Slow: gets a sound, a draft or a song for the decks ready.
    pub fn try_open(&self, id: &str, song: bool) -> Result<()> {
        let mut tried = lock(&self.tried);
        self.get_ready(&mut tried, id, song)
    }

    /// The caller holds the lock, so whoever wants to play it waits until it is there.
    fn get_ready(&self, tried: &mut Option<Tried>, id: &str, song: bool) -> Result<()> {
        if tried.as_ref().is_some_and(|tried| tried.id == id) {
            return Ok(());
        }
        self.put_away(tried);
        let file = if song {
            self.dj_original(id)?
        } else {
            self.source_file(id)?
        };
        let samples = audio::decode(&file)?;
        let about = yapdeck_engine::analyse(&samples);
        let name = format!("{PREFIX}{}", new_id());
        let pcm = self
            .dj_store()?
            .write(&name, |out| out.push(samples.as_chunks::<2>().0))?;
        let target = self.settings().loudness_target();
        *tried = Some(Tried {
            id: id.to_owned(),
            name,
            pcm,
            gain: gain::for_sound(1.0, about.loudness, about.peak, target),
            trial: None,
        });
        Ok(())
    }

    fn put_away(&self, tried: &mut Option<Tried>) {
        if let Some(old) = tried.take() {
            self.stop_sound(TRIED);
            if let Ok(store) = self.dj_store() {
                store.forget(&old.name);
            }
        }
    }

    /// Plays it from a moment of the recording, or from the start of the edit if that is outside of
    /// it. Slow only if it is not ready yet.
    pub fn try_play(
        &self,
        id: &str,
        song: bool,
        edit: ClipEdit,
        looped: bool,
        to_others: bool,
        from: f32,
    ) -> Result<()> {
        let mut tried = lock(&self.tried);
        self.get_ready(&mut tried, id, song)?;
        let Some(tried) = tried.as_mut() else {
            return Ok(());
        };
        let trial = Arc::new(Trial::new(tried.pcm.clone(), edit, looped));
        tried.trial = Some(trial.clone());
        let volume = lock(&self.library).sound(id).map_or(1.0, |s| s.volume);
        let play = Play {
            sound: TRIED.to_owned(),
            path: PathBuf::new(),
            gain: tried.gain * volume,
            start: from.max(0.0),
            looping: false,
            to_monitor: true,
            to_mic: to_others && self.reaches_others(),
            duration: Some(tried.pcm.duration() as f32),
        };
        let is_even = self.settings().loudness_target().is_some();
        self.play_stream(play, Box::new(Tryout::new(trial, is_even)));
        Ok(())
    }

    /// Another version of the edit, for what plays already.
    pub fn try_change(&self, id: &str, edit: ClipEdit, looped: bool) {
        let tried = lock(&self.tried);
        let trial = tried
            .as_ref()
            .filter(|tried| tried.id == id)
            .and_then(|tried| tried.trial.as_ref());
        if let Some(trial) = trial {
            trial.change(edit, looped);
        }
    }

    pub fn try_close(&self, id: &str) {
        let mut tried = lock(&self.tried);
        if tried.as_ref().is_some_and(|tried| tried.id == id) {
            self.put_away(&mut tried);
        }
    }
}
