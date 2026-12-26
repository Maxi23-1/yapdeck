use super::Yapdeck;
use crate::{error::Result, playback::Press, util::Id};
use serde::Serialize;
use tauri::command;
use yapdeck_engine::{Levels, NowPlaying};

#[derive(Serialize)]
pub struct Tick {
    levels: Levels,
    playing: Vec<NowPlaying>,
    live: bool,
}

#[command]
pub fn tick(app: Yapdeck) -> Tick {
    let levels = app.engine.levels();
    Tick {
        live: app.is_live(|| levels.capturing),
        playing: app.now_playing(),
        levels,
    }
}

#[command]
pub fn play(app: Yapdeck, sound: Id) -> Result<()> {
    app.press(&sound, Press::Button)
}

#[command]
pub fn release(app: Yapdeck, sound: Id) {
    app.release(&sound);
}

#[command]
pub fn play_random(app: Yapdeck, collection: Option<Id>) -> Result<()> {
    app.play_random(collection.as_deref())
}

#[command]
pub fn stop(app: Yapdeck, id: u64) {
    app.stop(id);
}

#[command]
pub fn stop_all(app: Yapdeck) {
    app.stop_all();
}

#[command]
pub fn pause(app: Yapdeck, id: u64, paused: bool) {
    app.pause(id, paused);
}

#[command]
pub fn seek(app: Yapdeck, id: u64, seconds: f32) {
    app.engine.seek(id, seconds);
}

#[command]
pub fn set_loop(app: Yapdeck, id: u64, looping: bool) {
    app.set_loop(id, looping);
}
