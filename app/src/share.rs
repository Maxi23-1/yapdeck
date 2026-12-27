//! Handing sounds to other programs as files: by dragging them out of the window, or through the
//! clipboard.

use crate::{
    app::{self, App},
    error::{AppError, Result},
    files::{export_names, extension},
    model::Sound,
    util::{lock, Id},
    window::MAIN,
};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

/// Chats refuse large files, so anything over this goes out as an MP3. Bytes.
const LARGE: u64 = 7_000_000;

impl App {
    pub fn share_folder(&self) -> PathBuf {
        self.paths.cache().join("share")
    }

    /// Copies of the sounds under their own names, ready for other programs.
    pub fn shared_files(&self, ids: &[Id]) -> Result<Vec<PathBuf>> {
        let sounds: Vec<Sound> = {
            let library = lock(&self.library);
            let known = ids.iter().filter_map(|id| library.sound(id));
            known.cloned().collect()
        };
        if sounds.is_empty() {
            return Err(AppError::not_found());
        }
        let names = export_names(&sounds);
        let files = sounds.iter().zip(names);
        files
            .map(|(sound, name)| self.shared_file(&self.sound_file(sound), &name))
            .collect()
    }

    fn shared_file(&self, file: &Path, name: &str) -> Result<PathBuf> {
        let about = fs::metadata(file)?;
        // Changes with the contents, so that an old copy is never handed out.
        let mut hasher = DefaultHasher::new();
        (file, about.len(), about.modified().ok()).hash(&mut hasher);
        let folder = self
            .share_folder()
            .join(format!("{:016x}", hasher.finish()));
        fs::create_dir_all(&folder)?;
        let is_large = about.len() > LARGE && extension(file) == "wav";
        let shared = folder.join(name);
        let shared = if is_large {
            shared.with_extension("mp3")
        } else {
            shared
        };
        if shared.exists() {
            return Ok(shared);
        }
        if is_large {
            let unfinished = folder.join("unfinished.mp3");
            yapdeck_studio::convert(file, &unfinished)?;
            fs::rename(unfinished, &shared)?;
        } else {
            yapdeck_studio::link_or_copy(file, &shared)?;
        }
        Ok(shared)
    }

    /// Only files that were made to be handed out.
    fn check_shared(&self, files: &[PathBuf]) -> Result<()> {
        let folder = self.share_folder();
        let is_ours = |file: &PathBuf| {
            file.starts_with(&folder) && !file.components().any(|part| part.as_os_str() == "..")
        };
        if !files.is_empty() && files.iter().all(is_ours) {
            Ok(())
        } else {
            Err(AppError::not_found())
        }
    }
}

/// Lets the system carry on a drag that left the window. Ends when the files are dropped. True if
/// some program took them.
pub async fn drag(handle: &AppHandle, files: Vec<PathBuf>) -> Result<bool> {
    app::with(handle, |app| app.check_shared(&files))?;
    let (done, dropped) = tokio::sync::oneshot::channel();
    let window = handle
        .get_webview_window(MAIN)
        .ok_or_else(AppError::not_found)?;
    handle.run_on_main_thread(move || {
        let done = std::sync::Mutex::new(Some(done));
        let finish = move |result: drag::DragResult, _| {
            if let Some(done) = lock(&done).take() {
                let _ = done.send(matches!(result, drag::DragResult::Dropped));
            }
        };
        let picture = drag::Image::Raw(include_bytes!("../icons/32x32.png").to_vec());
        #[cfg(target_os = "linux")]
        let Ok(window) = window.gtk_window() else {
            return;
        };
        // If it cannot start, `finish` is dropped, which ends the waiting below.
        let _ = drag::start_drag(
            &window,
            drag::DragItem::Files(files),
            picture,
            finish,
            drag::Options::default(),
        );
    })?;
    Ok(dropped.await.unwrap_or(false))
}

/// Puts files on the clipboard, to be pasted into a chat or a folder.
pub fn copy(files: &[PathBuf]) -> Result<()> {
    let mut clipboard = arboard::Clipboard::new().map_err(AppError::other)?;
    let copied = clipboard.set().file_list(files).map_err(AppError::other);
    // On Linux the program that copied has to stay around to hand it over.
    #[cfg(target_os = "linux")]
    std::mem::forget(clipboard);
    copied
}

/// Files that were copied here or in any other program.
pub fn copied() -> Vec<PathBuf> {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.get().file_list())
        .unwrap_or_default()
}
