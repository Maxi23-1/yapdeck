use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::{ClipEdit, EffectConfig};

/// How the app draws the little creature that stands for a voice.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Look {
    pub body: String,
    pub eyes: String,
    pub mouth: String,
    pub top: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct VoicePreset {
    pub id: String,
    pub name: String,
    pub category: String,
    pub about: String,
    /// `#rrggbb`, light enough for dark text.
    pub color: String,
    pub look: Look,
    pub chain: Vec<EffectConfig>,
}

/// A ready-made edit for sound files. `start` and `end` of the edit are ignored.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ClipPreset {
    pub id: String,
    pub name: String,
    pub about: String,
    pub edit: ClipEdit,
}

/// All built-in voices; the first one is "clean", with an empty chain.
pub fn voice_presets() -> &'static [VoicePreset] {
    static PRESETS: OnceLock<Vec<VoicePreset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        serde_json::from_str(include_str!("../presets/voices.json"))
            .expect("voices.json is checked by the tests")
    })
}

pub fn clip_presets() -> &'static [ClipPreset] {
    static PRESETS: OnceLock<Vec<ClipPreset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        serde_json::from_str(include_str!("../presets/clips.json"))
            .expect("clips.json is checked by the tests")
    })
}
