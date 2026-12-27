//! Global hotkeys: what is bound, and what happens when a key goes down or up.

mod key;
mod matcher;
#[cfg(not(windows))]
#[path = "portable.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

pub use key::{Combo, Key};
#[cfg(not(windows))]
pub use system::plugin;

use crate::{
    app::App,
    playback::Press,
    util::{lock, Id},
};
use key::Mods;
use matcher::Matcher;
use std::{collections::HashMap, sync::Mutex};
use system::Listener;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Sound(Id),
    Collection(Id),
    Voice(Id),
    Stop,
    ToggleVoice,
    HearSelf,
    Random,
    NextVoice,
    PreviousVoice,
    MuteSounds,
    MuteMic,
    Show,
    QueueNext,
    QueuePrevious,
    QueuePause,
}

#[derive(Default)]
pub struct Hotkeys {
    matcher: Mutex<Matcher<Action>>,
    /// Sounds started by a key that is still down.
    held: Mutex<HashMap<Key, Vec<Id>>>,
    suspended: Mutex<bool>,
    listener: Listener,
}

impl App {
    /// Call after anything that can change a binding.
    pub fn refresh_hotkeys(&self) {
        let matcher = if self.hotkeys_enabled() && !*lock(&self.hotkeys.suspended) {
            self.bindings()
        } else {
            Matcher::default()
        };
        let combos: Vec<Combo> = matcher.combos().collect();
        *lock(&self.hotkeys.matcher) = matcher;
        self.hotkeys.listener.listen(self, combos);
    }

    /// Lets the window record a new hotkey without setting off the existing ones.
    pub fn suspend_hotkeys(&self, on: bool) {
        let changed = std::mem::replace(&mut *lock(&self.hotkeys.suspended), on) != on;
        if changed {
            self.refresh_hotkeys();
        }
    }

    fn bindings(&self) -> Matcher<Action> {
        let mut matcher = Matcher::default();
        let mut bind = |hotkey: &Option<String>, action: Action| {
            if let Some(combo) = hotkey.as_deref().and_then(Combo::parse) {
                matcher.bind(combo, action);
            }
        };
        let settings = self.settings();
        bind(&settings.stop_key, Action::Stop);
        bind(&settings.voice_key, Action::ToggleVoice);
        bind(&settings.hear_self_key, Action::HearSelf);
        bind(&settings.random_key, Action::Random);
        bind(&settings.next_voice_key, Action::NextVoice);
        bind(&settings.previous_voice_key, Action::PreviousVoice);
        bind(&settings.mute_sounds_key, Action::MuteSounds);
        bind(&settings.mute_mic_key, Action::MuteMic);
        bind(&settings.show_key, Action::Show);
        bind(&settings.queue_next_key, Action::QueueNext);
        bind(&settings.queue_previous_key, Action::QueuePrevious);
        bind(&settings.queue_pause_key, Action::QueuePause);
        {
            let library = lock(&self.library);
            for sound in &library.sounds {
                bind(&sound.hotkey, Action::Sound(sound.id.clone()));
            }
            for collection in &library.collections {
                bind(
                    &collection.hotkey,
                    Action::Collection(collection.id.clone()),
                );
            }
        }
        for voice in lock(&self.voices).all() {
            bind(&voice.hotkey, Action::Voice(voice.id));
        }
        matcher
    }

    fn key_down(&self, key: Key, held: Mods) {
        let fired: Vec<(Combo, Vec<Action>)> = lock(&self.hotkeys.matcher)
            .matching(key, held)
            .into_iter()
            .map(|(combo, actions)| (combo, actions.to_vec()))
            .collect();
        for (combo, actions) in fired {
            let (sounds, others): (Vec<_>, Vec<_>) = actions
                .into_iter()
                .partition(|action| matches!(action, Action::Sound(_)));
            let sounds: Vec<Id> = sounds
                .into_iter()
                .filter_map(|action| match action {
                    Action::Sound(id) => Some(id),
                    _ => None,
                })
                .collect();
            if let Some(id) = self.pick_random(&combo.to_string(), &sounds) {
                if self.report(self.press(&id, Press::Button)) {
                    lock(&self.hotkeys.held).entry(key).or_default().push(id);
                }
            }
            others.iter().for_each(|action| self.act(action));
        }
    }

    fn key_up(&self, key: Key) {
        let sounds = lock(&self.hotkeys.held).remove(&key);
        for id in sounds.into_iter().flatten() {
            self.release(&id);
        }
    }

    fn act(&self, action: &Action) {
        let result = match action {
            Action::Sound(id) => self.press(id, Press::Button),
            Action::Collection(id) => self.play_random(Some(id)),
            Action::Random => self.play_random(None),
            Action::Voice(id) => self.toggle_voice(id),
            Action::ToggleVoice => self.switch_voice(None),
            Action::NextVoice => self.step_voice(1),
            Action::PreviousVoice => self.step_voice(-1),
            Action::Stop => {
                self.stop_all();
                Ok(())
            }
            Action::HearSelf => {
                self.hear_self(None);
                Ok(())
            }
            Action::MuteSounds => {
                self.toggle_mute();
                Ok(())
            }
            Action::MuteMic => {
                self.mute_mic(None);
                Ok(())
            }
            Action::Show => {
                self.show_window();
                Ok(())
            }
            Action::QueueNext => {
                self.queue_next();
                Ok(())
            }
            Action::QueuePrevious => {
                self.queue_previous();
                Ok(())
            }
            Action::QueuePause => {
                self.queue_toggle();
                Ok(())
            }
        };
        self.report(result);
    }
}
