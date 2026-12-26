//! The voice in use, and changes to the list of voices.

use crate::{
    app::App,
    error::{AppError, Result},
    model::Voice,
    store::Document,
    util::{lock, Id},
};
use serde::Serialize;
use yapdeck_dsp::EffectConfig;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceState {
    pub on: bool,
    pub current: Option<Id>,
    pub hear_self: bool,
}

/// What the engine is doing, as opposed to what is saved.
#[derive(Default)]
pub struct LiveVoice {
    pub on: bool,
    pub current: Option<Id>,
    pub hear_self: bool,
    /// The current voice with changes that may never be saved.
    pub chain: Vec<EffectConfig>,
}

impl App {
    pub fn voice_state(&self) -> VoiceState {
        let live = lock(&self.live_voice);
        VoiceState {
            on: live.on,
            current: live.current.clone(),
            hear_self: live.hear_self,
        }
    }

    pub fn find_voice(&self, name: &str) -> Result<Id> {
        let voices = lock(&self.voices).all();
        let found = voices
            .iter()
            .find(|voice| voice.id == name)
            .or_else(|| voices.iter().find(|v| v.name.eq_ignore_ascii_case(name)));
        found
            .map(|voice| voice.id.clone())
            .ok_or_else(AppError::not_found)
    }

    /// Chooses a voice without switching effects on or off.
    pub fn set_voice(&self, id: Option<&str>) -> Result<()> {
        self.set_live_voice(id, None)
    }

    pub fn pick_voice(&self, id: &str) -> Result<()> {
        self.set_live_voice(Some(id), Some(true))
    }

    fn set_live_voice(&self, id: Option<&str>, on: Option<bool>) -> Result<()> {
        let voice = match id {
            Some(id) => {
                let voice = lock(&self.voices).get(id);
                Some(voice.ok_or_else(AppError::not_found)?)
            }
            None => None,
        };
        {
            let mut live = lock(&self.live_voice);
            live.on = on.unwrap_or(live.on);
            live.current = voice.as_ref().map(|voice| voice.id.clone());
            live.chain = voice.map(|voice| voice.chain).unwrap_or_default();
        }
        self.voice_changed();
        Ok(())
    }

    /// A voice's own hotkey: picks it, or switches effects off if it is already in use.
    pub fn toggle_voice(&self, id: &str) -> Result<()> {
        let state = self.voice_state();
        if state.on && state.current.as_deref() == Some(id) {
            return self.switch_voice(Some(false));
        }
        self.pick_voice(id)
    }

    /// Switches effects on or off, or flips them. Without a current voice the first one is used.
    pub fn switch_voice(&self, on: Option<bool>) -> Result<()> {
        let state = self.voice_state();
        let on = on.unwrap_or(!state.on);
        if on && state.current.is_none() {
            let first = lock(&self.voices).neighbour(0);
            return self.pick_voice(&first.ok_or_else(AppError::not_found)?);
        }
        lock(&self.live_voice).on = on;
        self.voice_changed();
        Ok(())
    }

    pub fn step_voice(&self, step: isize) -> Result<()> {
        let next = {
            let mut voices = lock(&self.voices);
            voices.file.current = self.voice_state().current;
            voices.neighbour(step)
        };
        self.pick_voice(&next.ok_or_else(AppError::not_found)?)
    }

    pub fn hear_self(&self, on: Option<bool>) {
        let on = {
            let mut live = lock(&self.live_voice);
            live.hear_self = on.unwrap_or(!live.hear_self);
            live.hear_self
        };
        self.engine.hear_self(on);
        self.announce_voice();
    }

    pub fn set_param(&self, effect: usize, param: &str, value: f32) {
        let mut live = lock(&self.live_voice);
        if let Some(effect) = live.chain.get_mut(effect) {
            effect.params.insert(param.to_owned(), value);
        }
        self.engine.set_voice_param(effect, param, value);
    }

    pub fn set_effect_enabled(&self, effect: usize, on: bool) {
        let mut live = lock(&self.live_voice);
        if let Some(effect) = live.chain.get_mut(effect) {
            effect.enabled = on;
        }
        self.engine.set_effect_enabled(effect, on);
    }

    pub fn set_chain(&self, chain: Vec<EffectConfig>) {
        lock(&self.live_voice).chain = chain;
        self.apply_voice();
    }

    /// Hands the live voice to the engine.
    pub fn apply_voice(&self) {
        let live = lock(&self.live_voice);
        let active = live.on && live.current.is_some();
        self.engine.set_voice(active.then(|| live.chain.clone()));
    }

    fn voice_changed(&self) {
        self.apply_voice();
        self.keep_voice();
        self.announce_voice();
    }

    /// Remembers the voice for the next start, unless a game's profile chose it.
    fn keep_voice(&self) {
        if self.profile_owns_voice() {
            return;
        }
        let state = self.voice_state();
        {
            let mut voices = lock(&self.voices);
            (voices.file.on, voices.file.current) = (state.on, state.current);
        }
        self.saver.mark(Document::Voices);
    }

    pub fn save_voice(&self, voice: Voice) -> Result<Voice> {
        if voice.name.trim().is_empty() {
            return Err(AppError::other("a voice needs a name"));
        }
        let saved = lock(&self.voices).save(voice);
        let is_current = lock(&self.live_voice).current.as_ref() == Some(&saved.id);
        if is_current && lock(&self.live_voice).chain != saved.chain {
            self.set_chain(saved.chain.clone());
        }
        self.voices_changed();
        Ok(saved)
    }

    /// Forgets the user's version of a voice. Returns the preset, if there is one behind it.
    pub fn discard_voice(&self, id: &str) -> Result<Option<Voice>> {
        let left = {
            let mut voices = lock(&self.voices);
            voices.get(id).ok_or_else(AppError::not_found)?;
            voices.discard(id).then(|| voices.get(id)).flatten()
        };
        if self.voice_state().current.as_deref() == Some(id) {
            let on = left.is_some() && self.voice_state().on;
            self.set_live_voice(left.as_ref().map(|v| v.id.as_str()), Some(on))?;
        }
        self.voices_changed();
        Ok(left)
    }

    pub fn voices_changed(&self) {
        self.saver.mark(Document::Voices);
        self.refresh_hotkeys();
        self.announce_voices();
    }
}
