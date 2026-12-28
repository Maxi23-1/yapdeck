#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod backup;
#[cfg(any(target_os = "linux", test))]
mod cable;
mod cli;
mod commands;
mod dj;
mod drafts;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod driver;
mod error;
mod events;
mod files;
mod filter;
mod gain;
mod hotkeys;
mod imports;
mod mashup;
mod mic;
mod mixer;
mod model;
mod packs;
mod patch;
mod paths;
mod playback;
mod playlists;
mod profiles;
mod queue;
mod recording;
mod remote;
mod settings;
mod share;
mod stems;
mod store;
mod studio;
mod studio_dj;
mod talk;
mod timing;
mod tray;
mod trouble;
mod updates;
mod util;
mod voices;
mod window;

fn main() {
    timing::begin();
    let arguments: Vec<String> = std::env::args().collect();
    #[cfg(windows)]
    if let Some(code) = yapdeck_mic_setup::run_from_args(&arguments) {
        std::process::exit(code);
    }
    #[cfg(windows)]
    if mixer::stand_guard(&arguments) || yapdeck_stems::help(&arguments) {
        return;
    }
    let folder = std::env::current_dir().unwrap_or_default();
    let arguments = arguments.get(1..).unwrap_or_default();
    app::run(cli::Request::parse(arguments, &folder));
}
