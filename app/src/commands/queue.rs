use super::Yapdeck;
use crate::{error::Result, queue::Options, util::Id};
use tauri::command;

#[command]
pub fn queue_add(app: Yapdeck, sounds: Vec<Id>, next: bool) -> Vec<u64> {
    app.queue_add(sounds, next)
}

#[command]
pub fn queue_play(app: Yapdeck, entry: Option<u64>) -> Result<()> {
    app.queue_play(entry)
}

#[command]
pub fn queue_replace(app: Yapdeck, sounds: Vec<Id>, first: Option<usize>, shuffle: Option<bool>) {
    app.queue_replace(sounds, first, shuffle);
}

#[command]
pub fn queue_pause(app: Yapdeck, paused: bool) {
    app.queue_pause(paused);
}

#[command]
pub fn queue_next(app: Yapdeck) {
    app.queue_next();
}

#[command]
pub fn queue_previous(app: Yapdeck) {
    app.queue_previous();
}

#[command]
pub fn queue_move(app: Yapdeck, entries: Vec<u64>, before: Option<u64>) {
    app.queue_move(&entries, before);
}

#[command]
pub fn queue_remove(app: Yapdeck, entries: Vec<u64>) {
    app.queue_remove(&entries);
}

#[command]
pub fn queue_clear(app: Yapdeck) {
    app.queue_clear();
}

#[command]
pub fn queue_undo(app: Yapdeck) {
    app.queue_undo();
}

#[command]
pub fn queue_options(app: Yapdeck, options: Options) {
    app.queue_options(options);
}
