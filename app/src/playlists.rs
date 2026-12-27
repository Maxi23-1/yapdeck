//! Lists of sounds that go into the queue together. They are saved with the library.

use crate::{
    app::App,
    error::{AppError, Result},
    model::Playlist,
    patch::{patched, Patch},
    store::Document,
    util::{lock, new_id, Id},
};

impl App {
    fn playlists_changed(&self) {
        self.saver.mark(Document::Library);
        self.announce_playlists();
    }

    pub fn find_playlist(&self, name: &str) -> Result<Id> {
        let library = lock(&self.library);
        let wanted = name.to_lowercase();
        let by_id = library.playlists.iter().find(|p| p.id == name);
        let by_name = || {
            let mut playlists = library.playlists.iter();
            playlists.find(|p| p.name.to_lowercase() == wanted)
        };
        let found = by_id.or_else(by_name).ok_or_else(AppError::not_found)?;
        Ok(found.id.clone())
    }

    pub fn create_playlist(&self, playlist: Playlist) -> Playlist {
        let playlist = Playlist {
            id: new_id(),
            ..playlist
        };
        lock(&self.library).playlists.push(playlist.clone());
        self.playlists_changed();
        playlist
    }

    pub fn update_playlist(&self, id: &str, patch: &Patch) -> Result<()> {
        {
            let mut library = lock(&self.library);
            let playlist = library.playlist_mut(id).ok_or_else(AppError::not_found)?;
            *playlist = patched(playlist, patch, Playlist::EDITABLE)?;
        }
        self.playlists_changed();
        Ok(())
    }

    pub fn delete_playlist(&self, id: &str) {
        lock(&self.library).playlists.retain(|p| p.id != id);
        self.playlists_changed();
    }

    /// Brings a deleted one back to its place.
    pub fn restore_playlist(&self, playlist: Playlist, at: usize) {
        {
            let mut library = lock(&self.library);
            if library.playlist_mut(&playlist.id).is_some() {
                return;
            }
            let at = at.min(library.playlists.len());
            library.playlists.insert(at, playlist);
        }
        self.playlists_changed();
    }

    pub fn reorder_playlists(&self, ids: &[Id]) {
        lock(&self.library).order_playlists(ids);
        self.playlists_changed();
    }

    /// Takes the place of what is in the queue. Shuffle stays as it is unless something is asked for.
    pub fn play_playlist(
        &self,
        id: &str,
        first: Option<usize>,
        shuffle: Option<bool>,
    ) -> Result<()> {
        let sounds = {
            let mut library = lock(&self.library);
            let playlist = library.playlist_mut(id).ok_or_else(AppError::not_found)?;
            playlist.sounds.clone()
        };
        self.queue_replace(sounds, first, shuffle);
        Ok(())
    }
}
