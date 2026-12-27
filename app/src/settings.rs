//! Changing settings, and carrying each change out.

use crate::{
    app::App,
    error::{AppError, Result},
    gain,
    model::{NoiseFilter, Route, Settings},
    patch::{patched, Patch},
    paths::is_portable,
    playback::sound_gain,
    remote::Topic,
    store::Document,
    talk,
    util::lock,
};
use tauri_plugin_autostart::ManagerExt;
use yapdeck_engine::{NoiseMode, NoiseSettings};

fn hotkeys(settings: &Settings) -> (bool, [&Option<String>; 12]) {
    (
        settings.hotkeys_enabled,
        [
            &settings.stop_key,
            &settings.voice_key,
            &settings.hear_self_key,
            &settings.random_key,
            &settings.next_voice_key,
            &settings.previous_voice_key,
            &settings.mute_sounds_key,
            &settings.mute_mic_key,
            &settings.show_key,
            &settings.queue_next_key,
            &settings.queue_previous_key,
            &settings.queue_pause_key,
        ],
    )
}

impl App {
    pub fn settings(&self) -> Settings {
        lock(&self.settings).settings.clone()
    }

    /// A change made in the window, which already shows it.
    pub fn patch_settings(&self, patch: &Patch) -> Result<Settings> {
        let names = serde_json::to_value(self.settings())?;
        let names: Vec<&str> = names
            .as_object()
            .map(|fields| fields.keys().map(String::as_str).collect())
            .unwrap_or_default();
        let new = patched(&self.settings(), patch, &names)?;
        Ok(self.replace_settings(new))
    }

    /// A change made anywhere else.
    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
        let mut new = self.settings();
        change(&mut new);
        self.replace_settings(new);
        self.announce_settings();
    }

    fn replace_settings(&self, new: Settings) -> Settings {
        let new = new.limited();
        let old = std::mem::replace(&mut lock(&self.settings).settings, new.clone());
        if old == new {
            return new;
        }
        self.saver.mark(Document::Settings);

        if (old.route, &old.input, &old.virtual_output)
            != (new.route, &new.input, &new.virtual_output)
        {
            // Asks the system about devices, which is too slow for the main thread.
            let handle = self.handle.clone();
            tauri::async_runtime::spawn_blocking(move || {
                crate::app::with(&handle, |app| app.refresh_devices())
            });
        }
        self.apply_audio_settings();
        if old.loudness_target() != new.loudness_target() {
            self.apply_gains(&new);
        }
        if hotkeys(&old) != hotkeys(&new) {
            self.refresh_hotkeys();
        }
        if (old.auto_talk, &old.talk_key) != (new.auto_talk, &new.talk_key) {
            if new.auto_talk && !talk::SUPPORTED {
                self.problem("unsupported", "push-to-talk");
            }
            self.refresh_talk();
        }
        if old.profiles != new.profiles {
            self.refresh_profiles();
        }
        if old.autostart != new.autostart {
            self.set_autostart(new.autostart);
        }
        if (old.remote, old.remote_port) != (new.remote, new.remote_port) {
            self.restart_remote();
        }
        if (old.monitor_volume, old.mic_volume) != (new.monitor_volume, new.mic_volume) {
            self.remote.mark(Topic::Volume);
        }
        if (old.theme, old.accent) != (new.theme, new.accent) {
            self.remote.mark(Topic::Look);
        }
        if old.default_mode != new.default_mode {
            self.remote.mark(Topic::Library);
        }
        if (&old.language, old.hotkeys_enabled) != (&new.language, new.hotkeys_enabled) {
            self.refresh_tray();
        }
        new
    }

    /// A portable version may have been moved since it was told to start with the computer. Leaves
    /// alone what was switched off in the settings of the system.
    pub fn follow_portable_program(&self) {
        let entry = self.handle.autolaunch();
        if is_portable() && self.settings().autostart && entry.is_enabled().unwrap_or(false) {
            self.set_autostart(true);
        }
    }

    fn set_autostart(&self, on: bool) {
        let entry = self.handle.autolaunch();
        let result = if on { entry.enable() } else { entry.disable() };
        self.report(result.map_err(AppError::other));
    }

    pub fn apply_audio_settings(&self) {
        self.engine.apply(self.engine_settings());
        self.refresh_dj_level();
    }

    fn engine_settings(&self) -> yapdeck_engine::Settings {
        let settings = self.settings();
        let sounds = if self.is_muted() { 0.0 } else { 1.0 };
        yapdeck_engine::Settings {
            route: match settings.route {
                Route::Direct => yapdeck_engine::Route::Direct,
                Route::Virtual => self
                    .cable(&settings)
                    .map_or(yapdeck_engine::Route::Off, yapdeck_engine::Route::Virtual),
                Route::Off => yapdeck_engine::Route::Off,
            },
            output: settings.output,
            input: settings.input,
            monitor_volume: settings.monitor_volume * sounds,
            mic_volume: settings.mic_volume * sounds,
            voice_volume: if self.is_mic_muted() {
                0.0
            } else {
                settings.voice_volume
            },
            mute_voice_while_playing: settings.mute_voice_while_playing,
            duck: gain::from_db(-settings.duck_sounds),
            noise: NoiseSettings {
                mode: match settings.noise_filter {
                    NoiseFilter::Off => None,
                    NoiseFilter::Light => Some(NoiseMode::Light),
                    NoiseFilter::Balanced => Some(NoiseMode::Balanced),
                    NoiseFilter::Strong => Some(NoiseMode::Strong),
                },
                strength: settings.noise_strength,
                quiet_pauses: settings.noise_silence,
            },
        }
    }

    fn apply_gains(&self, settings: &Settings) {
        for now in self.now_playing() {
            if let Some(sound) = lock(&self.library).sound(&now.sound) {
                self.engine
                    .set_sound_gain(&sound.id, sound_gain(sound, settings));
            }
        }
    }
}
