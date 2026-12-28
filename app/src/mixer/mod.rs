//! The mixer: how loud every program is, where it plays, and which ones others hear too.
//!
//! Volumes and outputs belong to the system, which remembers them. What others hear is never
//! remembered: it always starts with nothing but your microphone and your sounds.

#[cfg_attr(windows, path = "windows/mod.rs")]
#[cfg_attr(not(windows), path = "none.rs")]
mod system;

use crate::{
    app::App,
    error::{AppError, Result},
    model::Quick,
    util::lock,
};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering::Relaxed},
    Mutex,
};
use system::Desk;
#[cfg(windows)]
pub use system::{listeners, processes, stand_guard};
use yapdeck_dsp::EffectConfig;

/// The loudest a program can be, for you and for others.
const LOUDEST: f32 = 5.0;

/// Every running copy of one program that can make sound.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub id: String,
    pub name: String,
    /// Up to 1.0 the system does it, and beyond that Yapdeck.
    pub volume: f32,
    pub muted: bool,
    /// Peak right now, 0 to 1, after the volume.
    pub level: f32,
    /// Has a sound stream open, even if it is silent.
    pub active: bool,
    /// The output chosen for it, or none for the system's default.
    pub output: Option<String>,
    /// How loud others hear it, or none if they do not.
    pub shared: Option<f32>,
    /// What it goes through, for you and for others.
    pub effect: Option<ProgramEffect>,
}

/// What a program goes through.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProgramEffect {
    /// The voice that it began with, whose face it keeps.
    pub voice: Option<String>,
    pub chain: Vec<EffectConfig>,
    pub quick: Quick,
}

impl ProgramEffect {
    fn is_noop(&self) -> bool {
        self.quick.is_neutral() && !self.chain.iter().any(|effect| effect.enabled)
    }

    /// Speed and semitones. Programs keep talking and playing music, so this is not left to the
    /// effects, which wait for the pauses of a voice.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn pace(&self) -> (f32, f32) {
        let speeds = self.chain.iter().filter(|effect| is_tempo(effect));
        let speeds = speeds.filter_map(|effect| effect.params.get("speed"));
        let speed = self.quick.speed * speeds.product::<f32>();
        (speed.clamp(0.5, 2.0), self.quick.pitch.clamp(-12.0, 12.0))
    }

    /// The rest, always with the same effects in the same places while only settings change.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn effects(&self) -> Vec<EffectConfig> {
        let quick = Quick {
            speed: 1.0,
            pitch: 0.0,
            ..self.quick
        };
        let mut effects = self.chain.clone();
        for effect in effects.iter_mut().filter(|effect| is_tempo(effect)) {
            effect.enabled = false;
        }
        effects.extend(quick.effects());
        effects
    }
}

fn is_tempo(effect: &EffectConfig) -> bool {
    effect.kind == "tempo" && effect.enabled
}

/// A program that is recording from a microphone.
#[cfg(windows)]
#[derive(Clone, Debug, PartialEq)]
pub struct Listener {
    pub program: String,
    /// In lower case.
    pub path: String,
    /// The microphone, as Windows calls it.
    pub device: String,
}

/// The system's own volume.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Master {
    pub volume: f32,
    pub muted: bool,
    pub level: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MixerView {
    /// Whether this system lets one program change the volume of others.
    pub supported: bool,
    pub master: Option<Master>,
    pub programs: Vec<Program>,
}

/// What is out of the ordinary, shown wherever the user is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MixerState {
    pub mic_muted: bool,
    pub sounds_muted: bool,
    /// Names of the programs that others hear.
    pub sharing: Vec<String>,
}

#[derive(Default)]
pub struct Mixer {
    desk: Desk,
    mic_muted: AtomicBool,
    sharing: Mutex<Vec<(String, String)>>,
}

impl App {
    /// Slow the first time: call it off the main thread.
    pub fn mixer_view(&self) -> MixerView {
        let mut view = self.mixer.desk.view(&self.handle);
        let devices = self.mic.devices();
        for program in &mut view.programs {
            // The window knows devices by the engine's ids, which end in the system's own.
            program.output = program.output.take().and_then(|output| {
                let known = devices.outputs.iter().find(|it| it.id.ends_with(&output));
                known.map(|device| device.id.clone())
            });
        }
        view
    }

    pub fn mixer_state(&self) -> MixerState {
        MixerState {
            mic_muted: self.is_mic_muted(),
            sounds_muted: self.is_muted(),
            sharing: lock(&self.mixer.sharing)
                .iter()
                .map(|(_, name)| name.clone())
                .collect(),
        }
    }

    pub fn is_mic_muted(&self) -> bool {
        self.mixer.mic_muted.load(Relaxed)
    }

    /// Others stop hearing your voice, but not your sounds. `None` switches.
    pub fn mute_mic(&self, on: Option<bool>) {
        let on = on.unwrap_or(!self.is_mic_muted());
        if self.mixer.mic_muted.swap(on, Relaxed) != on {
            self.apply_audio_settings();
            self.announce_mixer();
        }
    }

    pub fn set_program_volume(&self, id: &str, volume: f32) {
        // The system's own beeps are not a program that could be recorded.
        let loudest = if id == "system" { 1.0 } else { LOUDEST };
        let volume = volume.clamp(0.0, loudest);
        self.mixer.desk.set_volume(&self.handle, id, volume);
    }

    pub fn set_program_muted(&self, id: &str, muted: bool) {
        self.mixer.desk.set_muted(&self.handle, id, muted);
    }

    /// Puts a program through effects, for you and for others.
    pub fn set_program_effect(&self, id: &str, effect: Option<ProgramEffect>) -> Result<()> {
        let effect = effect.filter(|effect| !effect.is_noop());
        self.mixer.desk.set_effect(&self.handle, id, effect)
    }

    /// Gives back the volume of programs that an earlier run left turned down.
    pub fn wake_mixer(&self) {
        self.mixer.desk.wake(&self.handle);
    }

    pub fn close_mixer(&self) {
        self.mixer.desk.close();
    }

    /// `output` is one of the engine's device ids, or none for the system's default.
    pub fn set_program_output(&self, id: &str, output: Option<&str>) -> Result<()> {
        let output = match output {
            None => None,
            Some(output) => Some(
                yapdeck_engine::raw_id(Some(output), yapdeck_engine::Direction::Output)
                    .ok_or_else(AppError::not_found)?,
            ),
        };
        self.mixer.desk.set_output(&self.handle, id, output)
    }

    /// Lets others hear a program at this level, or stops it.
    pub fn share_program(&self, id: &str, name: &str, level: Option<f32>) -> Result<()> {
        let level = level.map(|level| level.clamp(0.0, LOUDEST));
        self.mixer.desk.share(&self.handle, id, level)?;
        let changed = {
            let mut sharing = lock(&self.mixer.sharing);
            let known = sharing.iter().any(|(known, _)| known == id);
            match level {
                Some(_) if !known => sharing.push((id.to_owned(), name.to_owned())),
                None => sharing.retain(|(known, _)| known != id),
                _ => {}
            }
            known != level.is_some()
        };
        if changed {
            self.announce_mixer();
        }
        Ok(())
    }

    pub fn set_master(&self, volume: Option<f32>, muted: Option<bool>) {
        let volume = volume.map(|volume| volume.clamp(0.0, 1.0));
        self.mixer.desk.set_master(&self.handle, volume, muted);
    }

    /// The program's icon as a PNG file.
    pub fn program_icon(&self, id: &str) -> Option<Vec<u8>> {
        system::icon(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(json: &str) -> ProgramEffect {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn speed_and_pitch_are_not_left_to_the_effects() {
        let effect = effect(
            r#"{"voice":"x","chain":[{"kind":"tempo","enabled":true,"params":{"speed":0.8}},
                {"kind":"echo","enabled":true,"params":{}}],
                "quick":{"pitch":3,"speed":0.75,"echo":20}}"#,
        );
        let (speed, pitch) = effect.pace();
        assert!((speed - 0.6).abs() < 1e-6 && pitch == 3.0);
        let effects = effect.effects();
        assert!(!effects.iter().any(is_tempo));
        assert!(!effects.iter().any(|it| it.kind == "pitch" && it.enabled));
        assert_eq!(
            effects
                .iter()
                .filter(|it| it.kind == "echo" && it.enabled)
                .count(),
            2
        );
    }

    #[test]
    fn a_slider_finds_its_effect_in_the_same_place() {
        let kinds = |json: &str| -> Vec<String> {
            let effects = effect(json).effects().into_iter();
            effects.map(|effect| effect.kind).collect()
        };
        let before = kinds(r#"{"voice":null,"chain":[],"quick":{}}"#);
        assert_eq!(
            before,
            kinds(r#"{"voice":null,"chain":[],"quick":{"size":50,"dizzy":true}}"#)
        );
        assert!(effect(r#"{"voice":"x","chain":[],"quick":{}}"#).is_noop());
    }
}
