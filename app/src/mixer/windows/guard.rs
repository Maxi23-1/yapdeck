//! Makes sure that a program Yapdeck has turned down gets its volume back.
//!
//! Windows remembers volumes, so a Yapdeck that crashes would leave the program silent. The volumes
//! are therefore written down before they change, and a second, tiny process waits for this one to
//! end and puts back what is left. If even that fails, the next start does it.

use super::set_volume_once;
use crate::{app, store};
use std::{
    collections::BTreeMap,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Once,
};
use tauri::AppHandle;
use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        Com::{CoInitializeEx, COINIT_MULTITHREADED},
        Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE},
    },
};

const FLAG: &str = "--guard-volumes";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Programs that Yapdeck has turned down, and the volume they had.
pub struct Ledger {
    path: PathBuf,
    volumes: BTreeMap<String, f32>,
}

impl Ledger {
    pub fn open(handle: &AppHandle) -> Self {
        Self::read(app::with(handle, |app| app.paths.root.join("volumes.json")))
    }

    fn read(path: PathBuf) -> Self {
        Self {
            volumes: store::load(&path),
            path,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_empty(&self) -> bool {
        self.volumes.is_empty()
    }

    pub fn all(&self) -> Vec<(String, f32)> {
        let volumes = self.volumes.iter();
        volumes.map(|(id, volume)| (id.clone(), *volume)).collect()
    }

    pub fn note(&mut self, id: &str, volume: f32) {
        // An older note is the truth: by now the program may already be turned down.
        self.volumes
            .entry(id.to_owned())
            .or_insert(volume.clamp(0.0, 1.0));
        self.save();
    }

    pub fn clear(&mut self, id: &str) {
        if self.volumes.remove(id).is_some() {
            self.save();
        }
    }

    fn save(&self) {
        if let Err(error) = store::save(&self.path, &self.volumes) {
            eprintln!("could not note the volumes: {error}");
        }
    }
}

/// Starts the process that waits for this one, once.
pub fn keep_watch(ledger: &Path) {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let started = std::env::current_exe().and_then(|program| {
            Command::new(program)
                .args([FLAG, &std::process::id().to_string()])
                .arg(ledger)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
        });
        if let Err(error) = started {
            eprintln!("nobody guards the volumes: {error}");
        }
    });
}

/// The other side of [`keep_watch`]. True if this process was started for it, and is now done.
pub fn stand_guard(arguments: &[String]) -> bool {
    let [_, flag, process, path] = arguments else {
        return false;
    };
    if flag != FLAG {
        return false;
    }
    unsafe {
        if let Some(process) = process.parse().ok().filter(|process| *process != 0) {
            if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) {
                WaitForSingleObject(process, INFINITE);
                let _ = CloseHandle(process);
            }
        }
        let mut ledger = Ledger::read(path.into());
        if !ledger.is_empty() {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        for (id, volume) in ledger.all() {
            if set_volume_once(&id, volume).is_ok_and(|found| found) {
                ledger.clear(&id);
            }
        }
    }
    true
}
