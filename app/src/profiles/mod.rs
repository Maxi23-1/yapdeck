//! Voice, hotkeys and push-to-talk key that apply while a certain program is in front.

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(windows), path = "none.rs")]
mod system;

pub use system::running_programs;

use crate::{app::App, model::Profile, util::lock, voices::VoiceState};
use serde::Serialize;
use std::sync::Mutex;
use system::Watcher;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Program {
    pub program: String,
    pub title: String,
}

/// A voice switched by a profile: what was there before, and what the profile made of it.
#[derive(Clone)]
struct Swap {
    before: VoiceState,
    after: VoiceState,
}

struct Active {
    profile: Profile,
    voice: Option<Swap>,
}

#[derive(Default)]
pub struct Profiles {
    active: Mutex<Option<Active>>,
    watcher: Mutex<Option<Watcher>>,
}

impl App {
    /// Watches the foreground program only if there is a profile for it to match.
    pub fn refresh_profiles(&self) {
        let wanted = !self.settings().profiles.is_empty();
        let mut watcher = lock(&self.profiles.watcher);
        // Starting over also applies the new profiles to the program in front right now.
        *watcher = None;
        self.leave_profile();
        if wanted {
            *watcher = Watcher::start(self.handle.clone());
        }
    }

    /// `program` is an executable name such as `game.exe`.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn program_in_front(&self, program: &str) {
        let profiles = self.settings().profiles;
        let found = profiles
            .into_iter()
            .find(|profile| profile.program.eq_ignore_ascii_case(program));
        let current = lock(&self.profiles.active)
            .as_ref()
            .map(|active| active.profile.id.clone());
        if current == found.as_ref().map(|profile| profile.id.clone()) {
            return;
        }
        self.leave_profile();
        if let Some(profile) = found {
            self.enter_profile(profile);
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn enter_profile(&self, profile: Profile) {
        let before = self.voice_state();
        let voice = profile.voice.clone();
        let swap = voice.is_some().then(|| Swap {
            before: before.clone(),
            after: before,
        });
        *lock(&self.profiles.active) = Some(Active {
            profile,
            voice: swap,
        });
        if let Some(voice) = voice {
            let result = if voice.is_empty() {
                self.switch_voice(Some(false))
            } else {
                self.pick_voice(&voice)
            };
            self.report(result);
            let after = self.voice_state();
            if let Some(Active {
                voice: Some(swap), ..
            }) = &mut *lock(&self.profiles.active)
            {
                swap.after = after;
            }
        }
        self.refresh_hotkeys();
        self.refresh_talk();
    }

    fn leave_profile(&self) {
        let Some(active) = lock(&self.profiles.active).take() else {
            return;
        };
        if let Some(Swap { before, after }) = active.voice {
            let now = self.voice_state();
            let untouched = (now.on, &now.current) == (after.on, &after.current);
            // A voice picked during the game is a choice worth keeping.
            let keep = if untouched { before } else { now };
            let result =
                self.set_voice(keep.current.as_deref())
                    .and_then(|()| match keep.current {
                        Some(_) => self.switch_voice(Some(keep.on)),
                        None => Ok(()),
                    });
            self.report(result);
        }
        self.refresh_hotkeys();
        self.refresh_talk();
    }

    pub fn profile_owns_voice(&self) -> bool {
        lock(&self.profiles.active)
            .as_ref()
            .is_some_and(|active| active.voice.is_some())
    }

    pub fn profile_talk_key(&self) -> Option<String> {
        lock(&self.profiles.active)
            .as_ref()
            .and_then(|active| active.profile.talk_key.clone())
    }

    pub fn hotkeys_enabled(&self) -> bool {
        let by_profile = lock(&self.profiles.active)
            .as_ref()
            .map(|active| active.profile.hotkeys);
        by_profile.unwrap_or_else(|| self.settings().hotkeys_enabled)
    }
}
