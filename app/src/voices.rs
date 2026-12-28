//! The voice in use, and changes to the list of voices.

use crate::{
    app::App,
    error::{AppError, Result},
    model::{Quick, Voice, VoiceBook},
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
    /// Goes on top of any voice, and also works without one.
    pub quick: Quick,
    /// The effects of `quick` are in the engine, after those of the voice.
    quick_ready: bool,
}

/// What the engine has to be told after `quick` moved.
#[derive(Debug, PartialEq)]
enum Change {
    /// The effects themselves are others now.
    Everything,
    Param(usize, String, f32),
    Enabled(usize, bool),
}

impl LiveVoice {
    /// What was on when the app was last closed.
    pub fn new(book: &VoiceBook) -> Self {
        let saved = &book.file;
        let voice = saved.current.as_ref().and_then(|id| book.get(id));
        Self {
            on: saved.on,
            current: saved.current.clone(),
            quick: saved.quick,
            chain: voice.map(|voice| voice.chain).unwrap_or_default(),
            ..Self::default()
        }
    }

    fn is_active(&self) -> bool {
        self.on && self.current.is_some()
    }

    /// The effects the engine should run, or none to leave the microphone alone.
    fn effects(&mut self) -> Option<Vec<EffectConfig>> {
        self.quick_ready = !self.quick.is_neutral();
        let mut effects = self.active_chain().to_vec();
        if self.quick_ready {
            effects.extend(self.quick.effects());
        }
        (self.is_active() || self.quick_ready).then_some(effects)
    }

    fn active_chain(&self) -> &[EffectConfig] {
        if self.is_active() {
            &self.chain
        } else {
            &[]
        }
    }

    /// Whether the engine runs this effect of the voice. With the voice off, its place may be
    /// taken by one of `quick`.
    fn runs(&self, effect: usize) -> bool {
        effect < self.active_chain().len()
    }

    /// Moves the controls. Effects that are there already only change their settings, which is
    /// smooth; building them anew would cut off echoes with every step of a slider.
    fn turn(&mut self, quick: Quick) -> Vec<Change> {
        let before = std::mem::replace(&mut self.quick, quick);
        if before == quick {
            return Vec::new();
        }
        if !self.quick_ready || (quick.is_neutral() && !self.is_active()) {
            return vec![Change::Everything];
        }
        let first = self.active_chain().len();
        let mut changes = Vec::new();
        for (at, (old, new)) in before.effects().iter().zip(quick.effects()).enumerate() {
            for (id, value) in new.params {
                if old.params.get(&id) != Some(&value) {
                    changes.push(Change::Param(first + at, id, value));
                }
            }
            if old.enabled != new.enabled {
                changes.push(Change::Enabled(first + at, new.enabled));
            }
        }
        changes
    }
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
        if live.runs(effect) {
            self.engine.set_voice_param(effect, param, value);
        }
    }

    pub fn set_effect_enabled(&self, effect: usize, on: bool) {
        let mut live = lock(&self.live_voice);
        if let Some(effect) = live.chain.get_mut(effect) {
            effect.enabled = on;
        }
        if live.runs(effect) {
            self.engine.set_effect_enabled(effect, on);
        }
    }

    pub fn set_quick(&self, quick: Quick) {
        {
            // Held until the engine knows, so that quick steps arrive in order.
            let mut live = lock(&self.live_voice);
            for change in live.turn(quick) {
                match change {
                    Change::Everything => self.engine.set_voice(live.effects()),
                    Change::Param(effect, param, value) => {
                        self.engine.set_voice_param(effect, &param, value);
                    }
                    Change::Enabled(effect, on) => self.engine.set_effect_enabled(effect, on),
                }
            }
        }
        lock(&self.voices).file.quick = quick;
        self.saver.mark(Document::Voices);
    }

    /// Saves a voice together with what the controls do to it, and uses it from now on.
    pub fn keep_quick(&self, mut voice: Voice) -> Result<Voice> {
        let quick = lock(&self.live_voice).quick;
        voice.id = Id::new();
        voice.chain.extend(quick.active_effects());
        let saved = self.save_voice(voice)?;
        // Both at once: the sound stays what it is.
        lock(&self.live_voice).quick = Quick::default();
        lock(&self.voices).file.quick = Quick::default();
        self.pick_voice(&saved.id)?;
        self.announce_quick();
        Ok(saved)
    }

    pub fn set_chain(&self, chain: Vec<EffectConfig>) {
        lock(&self.live_voice).chain = chain;
        self.apply_voice();
    }

    /// Hands the live voice to the engine.
    pub fn apply_voice(&self) {
        let mut live = lock(&self.live_voice);
        self.engine.set_voice(live.effects());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(live: &mut LiveVoice) -> Option<Vec<String>> {
        let effects = live.effects()?;
        Some(effects.into_iter().map(|effect| effect.kind).collect())
    }

    fn with_voice() -> LiveVoice {
        LiveVoice {
            on: true,
            current: Some("robot".into()),
            chain: serde_json::from_str(r#"[{"kind":"robot"},{"kind":"gain"}]"#).unwrap(),
            ..LiveVoice::default()
        }
    }

    const HIGH: Quick = Quick {
        pitch: 4.0,
        speed: 1.0,
        size: 0.0,
        echo: 0.0,
        reverse: false,
        invert: false,
        stutter: false,
        dizzy: false,
    };

    #[test]
    fn controls_come_after_the_voice_and_work_without_one() {
        let mut live = with_voice();
        assert_eq!(kinds(&mut live).unwrap(), ["robot", "gain"]);
        assert_eq!(live.turn(HIGH), [Change::Everything]);
        assert_eq!(kinds(&mut live).unwrap()[..3], ["robot", "gain", "pitch"]);

        live.on = false;
        assert_eq!(kinds(&mut live).unwrap()[0], "pitch");
        assert!(
            !live.runs(0),
            "the voice is off, so its effects are not there"
        );
        assert_eq!(live.turn(Quick::default()), [Change::Everything]);
        assert_eq!(kinds(&mut live), None);
    }

    #[test]
    fn a_moving_slider_only_changes_settings() {
        let mut live = with_voice();
        live.turn(HIGH);
        live.effects();
        let higher = Quick { pitch: 5.0, ..HIGH };
        let pitch = |value| Change::Param(2, "pitch".into(), value);
        assert_eq!(live.turn(higher), [pitch(5.0)]);
        assert!(live.turn(higher).is_empty());
        // Back at zero the effect rests, and the voice goes on undisturbed.
        assert_eq!(
            live.turn(Quick::default()),
            [pitch(0.0), Change::Enabled(2, false)]
        );
        assert_eq!(live.turn(HIGH), [pitch(4.0), Change::Enabled(2, true)]);
        // Another voice starts without effects that have nothing to do.
        live.turn(Quick::default());
        assert_eq!(kinds(&mut live).unwrap(), ["robot", "gain"]);
    }

    #[test]
    fn effects_of_the_voice_stay_where_they_are() {
        let mut live = with_voice();
        live.turn(HIGH);
        live.effects();
        assert!(live.runs(0) && live.runs(1));
        assert!(!live.runs(2), "that is one of the controls");
    }
}
