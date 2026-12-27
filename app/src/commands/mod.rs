//! What the window can call. Names, arguments and results are fixed by `ui/src/lib/api.ts`.

mod finding;
mod library;
mod mixer;
mod playing;
mod system;
mod voice;

use crate::{
    app::{self, App},
    error::Result,
};
use tauri::{AppHandle, Builder, State, Wry};

type Yapdeck<'a> = State<'a, App>;

/// Runs slow work where it holds up neither the window nor the network.
async fn slowly<T: Send + 'static>(
    handle: AppHandle,
    work: impl FnOnce(&App) -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(move || app::with(&handle, work)).await?
}

pub fn register(builder: Builder<Wry>) -> Builder<Wry> {
    builder.invoke_handler(tauri::generate_handler![
        system::boot,
        playing::tick,
        playing::play,
        playing::release,
        playing::play_random,
        playing::stop,
        playing::stop_all,
        playing::pause,
        playing::seek,
        playing::set_loop,
        library::update_sound,
        library::update_sounds,
        library::assign,
        library::duplicate_sounds,
        library::delete_sounds,
        library::restore_sounds,
        library::reorder_sounds,
        library::create_collection,
        library::update_collection,
        library::delete_collection,
        library::reorder_collections,
        library::waveform,
        library::preview_edit,
        library::apply_edit,
        library::export_sounds,
        library::reveal_sound,
        library::share_sounds,
        library::read_pack,
        library::add_pack,
        library::add_starter_sounds,
        finding::sources,
        finding::search,
        finding::trending,
        finding::draft_from_hit,
        finding::draft_from_file,
        finding::play_draft,
        finding::drop_draft,
        finding::add_draft,
        finding::resolve_link,
        finding::scan_paths,
        finding::detect_apps,
        finding::read_list,
        finding::start_import,
        finding::cancel_import,
        finding::tools_status,
        finding::install_tools,
        finding::start_recording,
        finding::stop_recording,
        voice::set_voice,
        voice::set_voice_on,
        voice::set_hear_self,
        voice::set_param,
        voice::set_effect_enabled,
        voice::set_chain,
        voice::save_voice,
        voice::reset_voice,
        voice::delete_voice,
        voice::update_voice,
        voice::export_voice,
        voice::import_voice,
        system::update_settings,
        system::devices,
        system::watch_mic,
        system::mic_status,
        system::attach_mic,
        system::detach_mic,
        system::check_mic,
        mixer::mixer,
        mixer::mute_mic,
        mixer::mute_sounds,
        mixer::set_program_volume,
        mixer::set_program_muted,
        mixer::set_program_output,
        mixer::set_program_effect,
        mixer::share_program,
        mixer::set_master,
        mixer::program_icon,
        system::take_opened,
        system::suspend_hotkeys,
        system::running_programs,
        system::remote_info,
        system::reset_remote_key,
        system::storage,
        system::clear_cache,
        system::open_folder,
        system::export_backup,
        system::import_backup,
        system::check_update,
        system::install_update,
        system::open_url,
    ])
}
