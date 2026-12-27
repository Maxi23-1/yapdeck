//! News for the window and for connected phones. Both are skipped when nobody is there.

use crate::{
    app::App,
    dj::{DjSong, Listening},
    imports::ImportProgress,
    mashup::Step,
    model::Sound,
    remote::{Message, Topic},
    studio::MediaNews,
    util::lock,
    window,
};
use serde::Serialize;
use serde_json::json;
use tauri::Emitter;

impl App {
    fn tell_window<T: Serialize + Clone>(&self, event: &str, payload: impl FnOnce() -> T) {
        if window::is_open(&self.handle) {
            // Fails only while the window is closing.
            let _ = self.handle.emit_to(window::MAIN, event, payload());
        }
    }

    /// Something went wrong outside a command, so there is nobody to return the error to.
    pub fn problem(&self, kind: &str, detail: impl Into<String>) {
        let detail = detail.into();
        self.remote.send(|| Message::problem(kind, &detail));
        self.tell_window("problem", || json!({ "kind": kind, "detail": detail }));
    }

    /// Reports a failure nobody is waiting for. True if there was none.
    pub fn report(&self, result: crate::error::Result<()>) -> bool {
        match result {
            Ok(()) => true,
            Err(error) => {
                self.problem(error.kind, error.detail.unwrap_or_default());
                false
            }
        }
    }

    pub fn announce_library(&self) {
        self.tell_window("library", || {
            let library = lock(&self.library);
            json!({ "sounds": library.sounds, "collections": library.collections })
        });
    }

    pub fn announce_playlists(&self) {
        self.tell_window("playlists", || lock(&self.library).playlists.clone());
    }

    pub fn announce_queue(&self) {
        self.tell_window("queue", || self.queue_state());
    }

    pub fn announce_sound(&self, sound: &Sound) {
        self.tell_window("sound", || sound.clone());
    }

    pub fn announce_playing(&self) {
        self.remote.mark(Topic::Playing);
        self.tell_window("playing", || self.now_playing());
    }

    pub fn announce_voices(&self) {
        self.remote.mark(Topic::Voices);
        self.tell_window("voices", || lock(&self.voices).all());
    }

    pub fn announce_voice(&self) {
        self.remote.mark(Topic::Voice);
        self.tell_window("voice", || self.voice_state());
        self.refresh_tray();
    }

    pub fn announce_quick(&self) {
        self.tell_window("quick", || lock(&self.live_voice).quick);
    }

    pub fn announce_settings(&self) {
        self.tell_window("settings", || self.settings());
    }

    pub fn announce_devices(&self) {
        self.tell_window("devices", || self.mic.devices());
    }

    pub fn announce_mic(&self) {
        self.tell_window("mic", || self.mic_status());
    }

    pub fn announce_mixer(&self) {
        self.tell_window("mixer", || self.mixer_state());
    }

    /// Asks the page to load itself again, which it only does if nobody would notice.
    #[cfg(windows)]
    pub fn announce_heavy(&self) {
        self.tell_window("heavy", || ());
    }

    pub fn announce_opened(&self) {
        self.tell_window("opened", || ());
    }

    pub fn announce_import(&self, progress: &ImportProgress) {
        self.tell_window("import", || progress.clone());
    }

    pub fn announce_media(&self, news: MediaNews) {
        self.tell_window("media", || news);
    }

    pub fn announce_dj_song(&self, song: &DjSong) {
        self.tell_window("djSong", || song.clone());
    }

    pub fn announce_dj_listening(&self, listening: &Listening) {
        self.tell_window("djListening", || listening.clone());
    }

    pub fn announce_dj_queue(&self) {
        self.tell_window("djQueue", || self.with_crate(|songs| songs.queue.clone()));
    }

    pub fn announce_dj_playing(&self, playing: bool) {
        self.tell_window("djPlaying", || playing);
    }

    pub fn announce_mashup(&self, step: Step, progress: f32) {
        self.tell_window("djMashup", || json!({ "step": step, "progress": progress }));
    }

    /// How far a song was taken apart, or `None` when that is over.
    pub fn announce_split(&self, id: &str, progress: Option<f32>) {
        self.tell_window("djSplit", || json!({ "id": id, "progress": progress }));
    }

    pub fn announce_stems(&self, progress: f32) {
        self.tell_window("djStems", || progress);
    }

    pub fn announce_tools(&self, progress: f32) {
        self.tell_window("tools", || progress);
    }

    pub fn announce_filter(&self, progress: f32) {
        self.tell_window("filter", || progress);
    }

    pub fn announce_update(&self) {
        self.tell_window("update", || self.updates.found());
    }

    pub fn announce_updating(&self, progress: f32) {
        self.tell_window("updating", || progress);
    }
}
