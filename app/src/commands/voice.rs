use super::{slowly, Yapdeck};
use crate::{
    error::{AppError, Result},
    model::{Quick, Voice},
    util::{lock, Id},
};
use serde::Deserialize;
use std::{fs, path::PathBuf};
use tauri::{command, AppHandle};
use yapdeck_dsp::EffectConfig;

#[command]
pub fn set_voice(app: Yapdeck, id: Option<Id>) -> Result<()> {
    app.set_voice(id.as_deref())
}

#[command]
pub fn set_voice_on(app: Yapdeck, on: bool) -> Result<()> {
    app.switch_voice(Some(on))
}

#[command]
pub fn set_hear_self(app: Yapdeck, on: bool) {
    app.hear_self(Some(on));
}

#[command]
pub fn set_param(app: Yapdeck, effect: usize, param: String, value: f32) {
    app.set_param(effect, &param, value);
}

#[command]
pub fn set_effect_enabled(app: Yapdeck, effect: usize, on: bool) {
    app.set_effect_enabled(effect, on);
}

#[command]
pub fn set_chain(app: Yapdeck, chain: Vec<EffectConfig>) {
    app.set_chain(chain);
}

/// The controls above the gallery. Called for every step of a slider.
#[command]
pub fn set_quick(app: Yapdeck, quick: Quick) {
    app.set_quick(quick);
}

/// Makes a new voice out of this one and the controls, which go back to doing nothing.
#[command]
pub fn keep_quick(app: Yapdeck, voice: Voice) -> Result<Voice> {
    app.keep_quick(voice)
}

#[command]
pub fn save_voice(app: Yapdeck, voice: Voice) -> Result<Voice> {
    app.save_voice(voice)
}

#[command]
pub fn reset_voice(app: Yapdeck, id: Id) -> Result<Voice> {
    let is_preset = yapdeck_dsp::voice_presets().iter().any(|v| v.id == id);
    if !is_preset {
        return Err(AppError::unsupported("only presets can be reset"));
    }
    app.discard_voice(&id)?.ok_or_else(AppError::not_found)
}

#[command]
pub fn delete_voice(app: Yapdeck, id: Id) -> Result<()> {
    app.discard_voice(&id).map(drop)
}

/// Tells `null` apart from a field that was left out.
fn given<'de, D, T>(value: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(value).map(Some)
}

#[derive(Deserialize)]
pub struct VoicePatch {
    favorite: Option<bool>,
    #[serde(default, deserialize_with = "given")]
    hotkey: Option<Option<String>>,
}

#[command]
pub fn update_voice(app: Yapdeck, id: Id, patch: VoicePatch) -> Result<()> {
    {
        let mut voices = lock(&app.voices);
        voices.get(&id).ok_or_else(AppError::not_found)?;
        voices.mark(&id, patch.favorite, patch.hotkey);
    }
    app.voices_changed();
    Ok(())
}

#[command]
pub async fn export_voice(handle: AppHandle, id: Id, path: PathBuf) -> Result<()> {
    slowly(handle, move |app| {
        let voice = lock(&app.voices).get(&id);
        let voice = Voice {
            hotkey: None,
            favorite: false,
            ..voice.ok_or_else(AppError::not_found)?
        };
        fs::write(path, serde_json::to_vec_pretty(&voice)?)?;
        Ok(())
    })
    .await
}

#[command]
pub async fn import_voice(handle: AppHandle, path: PathBuf) -> Result<Voice> {
    slowly(handle, move |app| {
        let voice: Voice = serde_json::from_slice(&fs::read(path)?)?;
        // Always a new voice, so that a shared one never replaces something.
        app.save_voice(Voice {
            id: Id::new(),
            hotkey: None,
            favorite: false,
            ..voice
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_hotkey_is_not_a_removed_one() {
        let read = |text| serde_json::from_str::<VoicePatch>(text).unwrap();
        assert_eq!(read(r#"{"favorite":true}"#).hotkey, None);
        assert_eq!(read(r#"{"hotkey":null}"#).hotkey, Some(None));
        assert_eq!(read(r#"{"hotkey":"F1"}"#).hotkey, Some(Some("F1".into())));
    }
}
