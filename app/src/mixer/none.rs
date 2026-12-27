//! macOS offers no way to change another program's volume, and Linux is still to be done.

use super::MixerView;
use crate::error::{AppError, Result};
use tauri::AppHandle;

#[derive(Default)]
pub struct Desk;

impl Desk {
    pub fn view(&self, _: &AppHandle) -> MixerView {
        MixerView::default()
    }
    pub fn set_volume(&self, _: &str, _: f32) {}
    pub fn set_muted(&self, _: &str, _: bool) {}
    pub fn set_output(&self, _: &str, _: Option<String>) -> Result<()> {
        Err(AppError::unsupported("this system"))
    }
    pub fn share(&self, _: &AppHandle, _: &str, _: Option<f32>) -> Result<()> {
        Err(AppError::unsupported("this system"))
    }
    pub fn set_master(&self, _: Option<f32>, _: Option<bool>) {}
}

pub fn icon(_: &str) -> Option<Vec<u8>> {
    None
}
