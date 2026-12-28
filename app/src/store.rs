//! JSON files that survive crashes and power cuts.

use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        mpsc::{channel, RecvTimeoutError, Sender},
        Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Changes arriving within this time are written together.
const DELAY: Duration = Duration::from_millis(400);

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Reads `path`, or its backup if it is damaged, or starts empty. A damaged file is kept aside.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let read = |path: &Path| -> Option<T> { serde_json::from_slice(&fs::read(path).ok()?).ok() };
    if let Some(value) = read(path) {
        return value;
    }
    if path.exists() {
        // Must not become the backup on the next save.
        let _ = fs::rename(path, beside(path, ".damaged"));
    }
    read(&beside(path, ".bak")).unwrap_or_default()
}

/// Replaces `path` in one step, keeping the previous version as a backup.
pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let fresh = beside(path, ".new");
    let mut file = fs::File::create(&fresh)?;
    file.write_all(&serde_json::to_vec(value)?)?;
    file.sync_all()?;
    drop(file);
    if path.exists() {
        fs::copy(path, beside(path, ".bak"))?;
    }
    fs::rename(fresh, path)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Document {
    Library,
    Settings,
    Voices,
    /// The project in the sound editor.
    Studio,
    /// The songs of the decks.
    Dj,
    Queue,
}

/// Writes changed documents a moment later on its own thread, which sleeps in between.
pub struct Saver {
    changed: Mutex<Option<Sender<Document>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Saver {
    pub fn new(write: impl Fn(Document) + Send + 'static) -> Self {
        let (changed, inbox) = channel::<Document>();
        let thread = std::thread::spawn(move || {
            while let Ok(first) = inbox.recv() {
                let mut pending = vec![first];
                let due = Instant::now() + DELAY;
                let mut closing = false;
                loop {
                    match inbox.recv_timeout(due.saturating_duration_since(Instant::now())) {
                        Ok(document) if pending.contains(&document) => {}
                        Ok(document) => pending.push(document),
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => {
                            closing = true;
                            break;
                        }
                    }
                }
                pending.into_iter().for_each(&write);
                if closing {
                    return;
                }
            }
        });
        Self {
            changed: Mutex::new(Some(changed)),
            thread: Mutex::new(Some(thread)),
        }
    }

    pub fn mark(&self, document: Document) {
        if let Some(changed) = &*crate::util::lock(&self.changed) {
            let _ = changed.send(document);
        }
    }

    /// Writes what is pending and ends the thread.
    pub fn finish(&self) {
        crate::util::lock(&self.changed).take();
        if let Some(thread) = crate::util::lock(&self.thread).take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::new_id;
    use std::sync::Arc;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!("yapdeck-test-{}", new_id()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_damaged_file_falls_back_to_the_backup() {
        let folder = Folder::new();
        let path = folder.0.join("library.json");
        save(&path, &vec![1]).unwrap();
        save(&path, &vec![1, 2]).unwrap();
        assert_eq!(load::<Vec<u32>>(&path), [1, 2]);

        fs::write(&path, b"[1, 2, 3").unwrap();
        assert_eq!(load::<Vec<u32>>(&path), [1]);
        assert!(folder.0.join("library.json.damaged").exists());

        // The damaged version must not replace the good backup.
        save(&path, &vec![4]).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(load::<Vec<u32>>(&path), [1]);
    }

    #[test]
    fn nothing_to_read_starts_empty() {
        let folder = Folder::new();
        assert!(load::<Vec<u32>>(&folder.0.join("none.json")).is_empty());
    }

    #[test]
    fn saver_groups_changes_and_flushes_on_exit() {
        let written = Arc::new(Mutex::new(Vec::new()));
        let log = written.clone();
        let saver = Saver::new(move |document| log.lock().unwrap().push(document));
        for _ in 0..50 {
            saver.mark(Document::Library);
        }
        saver.mark(Document::Voices);
        assert!(written.lock().unwrap().is_empty());
        saver.finish();
        assert_eq!(
            *written.lock().unwrap(),
            [Document::Library, Document::Voices]
        );
    }
}
