//! Neither macOS nor Linux tells a program without special permissions what is in front.

use super::Program;
use tauri::AppHandle;

pub struct Watcher;

impl Watcher {
    pub fn start(_: AppHandle) -> Option<Self> {
        None
    }
}

pub fn running_programs() -> Vec<Program> {
    Vec::new()
}
