//! macOS offers no way to change another program's volume, and Linux is still to be done.

use super::MixerView;
use crate::error::{AppError, Result};
use tauri::AppHandle;
use yapdeck_dsp::EffectConfig;

#[allow(dead_code)]
pub struct Effect {
    pub voice: String,
    pub chain: Vec<EffectConfig>,
}

#[derive(Default)]
pub struct Desk;

impl Desk {
    pub fn view(&self, _: &AppHandle) -> MixerView {
        MixerView::default()
    }
    pub fn wake(&self, _: &AppHandle) {}
    pub fn close(&self) {}
    pub fn set_effect(&self, _: &AppHandle, _: &str, _: Option<Effect>) -> Result<()> {
        Err(AppError::unsupported("this system"))
    }
    pub fn set_volume(&self, _: &AppHandle, _: &str, _: f32) {}
    pub fn set_muted(&self, _: &AppHandle, _: &str, _: bool) {}
    pub fn set_output(&self, _: &AppHandle, _: &str, _: Option<String>) -> Result<()> {
        Err(AppError::unsupported("this system"))
    }
    pub fn share(&self, _: &AppHandle, _: &str, _: Option<f32>) -> Result<()> {
        Err(AppError::unsupported("this system"))
    }
    pub fn set_master(&self, _: &AppHandle, _: Option<f32>, _: Option<bool>) {}
}

pub fn icon(_: &str) -> Option<Vec<u8>> {
    None
}
