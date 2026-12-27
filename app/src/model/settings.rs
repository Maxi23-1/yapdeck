use super::PlayMode;
use crate::util::Id;
use serde::{Deserialize, Serialize};

const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    Direct,
    Virtual,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PadSize {
    Small,
    Medium,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PadStyle {
    Tile,
    Wave,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoiseFilter {
    Off,
    Light,
    Balanced,
    Strong,
}

/// Changes made while one program is in front.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: Id,
    pub name: String,
    pub program: String,
    /// `None` leaves the current voice, an empty id switches effects off.
    pub voice: Option<Id>,
    pub hotkeys: bool,
    pub talk_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub onboarded: bool,
    pub language: Option<String>,
    pub input: Option<String>,
    pub output: Option<String>,
    pub route: Route,
    pub virtual_output: Option<String>,
    pub monitor_volume: f32,
    pub mic_volume: f32,
    pub voice_volume: f32,
    pub match_loudness: bool,
    pub target_loudness: f32,
    pub mute_voice_while_playing: bool,
    pub duck_sounds: f32,
    pub noise_filter: NoiseFilter,
    pub noise_strength: f32,
    pub noise_silence: bool,
    pub stop_fade: f32,
    pub default_mode: PlayMode,
    pub solo_by_default: bool,
    pub auto_talk: bool,
    pub talk_key: Option<String>,
    pub hotkeys_enabled: bool,
    pub stop_key: Option<String>,
    pub voice_key: Option<String>,
    pub hear_self_key: Option<String>,
    pub random_key: Option<String>,
    pub next_voice_key: Option<String>,
    pub previous_voice_key: Option<String>,
    pub mute_sounds_key: Option<String>,
    pub mute_mic_key: Option<String>,
    pub show_key: Option<String>,
    /// Pages whose explanation was shown already.
    pub seen: Vec<String>,
    pub queue_next_key: Option<String>,
    pub queue_previous_key: Option<String>,
    pub queue_pause_key: Option<String>,
    pub theme: Theme,
    pub accent: u8,
    pub pad_size: PadSize,
    pub pad_style: PadStyle,
    pub show_hotkeys: bool,
    pub reduce_motion: bool,
    pub autostart: bool,
    pub start_hidden: bool,
    pub close_to_tray: bool,
    pub sleep_when_minimized: bool,
    pub check_updates: bool,
    pub remote: bool,
    pub remote_port: u16,
    pub profiles: Vec<Profile>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarded: false,
            language: None,
            input: None,
            output: None,
            route: if cfg!(windows) {
                Route::Direct
            } else {
                Route::Virtual
            },
            virtual_output: None,
            monitor_volume: 0.7,
            mic_volume: 0.8,
            voice_volume: 1.0,
            match_loudness: true,
            target_loudness: -16.0,
            mute_voice_while_playing: false,
            duck_sounds: 0.0,
            noise_filter: NoiseFilter::Off,
            noise_strength: 1.0,
            noise_silence: false,
            stop_fade: 120.0,
            default_mode: PlayMode::Restart,
            solo_by_default: false,
            auto_talk: false,
            talk_key: None,
            hotkeys_enabled: true,
            stop_key: None,
            voice_key: None,
            hear_self_key: None,
            random_key: None,
            next_voice_key: None,
            previous_voice_key: None,
            mute_sounds_key: None,
            mute_mic_key: None,
            show_key: None,
            seen: Vec::new(),
            queue_next_key: None,
            queue_previous_key: None,
            queue_pause_key: None,
            theme: Theme::Dark,
            accent: 0,
            pad_size: PadSize::Medium,
            pad_style: PadStyle::Tile,
            show_hotkeys: true,
            reduce_motion: false,
            autostart: false,
            start_hidden: true,
            close_to_tray: true,
            sleep_when_minimized: true,
            check_updates: true,
            remote: false,
            remote_port: 5252,
            profiles: Vec::new(),
        }
    }
}

impl Settings {
    /// Keeps values that came from a file or the window within what the app can work with.
    pub fn limited(mut self) -> Self {
        let limit = |value: &mut f32, low: f32, high: f32, default: f32| {
            *value = if value.is_finite() {
                value.clamp(low, high)
            } else {
                default
            };
        };
        limit(&mut self.monitor_volume, 0.0, 5.0, 0.7);
        limit(&mut self.mic_volume, 0.0, 5.0, 0.8);
        // The component in the microphone goes no further.
        limit(&mut self.voice_volume, 0.0, 4.0, 1.0);
        limit(&mut self.target_loudness, -40.0, -6.0, -16.0);
        limit(&mut self.duck_sounds, 0.0, 30.0, 0.0);
        limit(&mut self.noise_strength, 0.0, 1.0, 1.0);
        limit(&mut self.stop_fade, 0.0, 5000.0, 120.0);
        self.remote_port = self.remote_port.max(1024);
        self
    }

    /// Seconds.
    pub fn fade(&self) -> f32 {
        self.stop_fade / 1000.0
    }

    /// Level sounds are brought to, in LUFS.
    pub fn loudness_target(&self) -> Option<f32> {
        self.match_loudness.then_some(self.target_loudness)
    }
}

/// `settings.json`: the settings plus what the window has no business seeing.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingsFile {
    version: u32,
    pub remote_key: String,
    #[serde(flatten)]
    pub settings: Settings,
}

impl SettingsFile {
    /// Fills in what a new or an old file lacks.
    pub fn ready(mut self) -> Self {
        self.version = VERSION;
        if self.remote_key.is_empty() {
            self.remote_key = crate::remote::new_key();
        }
        self.settings = self.settings.limited();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_unknown_fields_are_fine() {
        let text = r#"{ "remoteKey": "abc", "micVolume": 9, "someday": {}, "route": "off" }"#;
        let file: SettingsFile = serde_json::from_str(text).unwrap();
        let file = file.ready();
        assert_eq!(file.remote_key, "abc");
        assert_eq!(file.settings.mic_volume, 5.0);
        assert_eq!(file.settings.route, Route::Off);
        assert!(file.settings.close_to_tray);
    }

    #[test]
    fn round_trips() {
        let file = SettingsFile::default().ready();
        let text = serde_json::to_string(&file).unwrap();
        let again: SettingsFile = serde_json::from_str(&text).unwrap();
        assert_eq!(again.settings, file.settings);
        assert_eq!(again.remote_key, file.remote_key);
    }
}
