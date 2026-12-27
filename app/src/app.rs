use crate::{
    cli::{Request, AUTOSTART},
    commands,
    drafts::Draft,
    hotkeys::Hotkeys,
    imports::Running,
    mic::{self, Mic},
    mixer::Mixer,
    model::{Library, SettingsFile, Sound, VoiceBook},
    paths::{instance_name, Paths},
    playback::Playback,
    profiles::Profiles,
    queue::Queue,
    recording::Recording,
    remote::Remote,
    store::{self, Document, Saver},
    studio::Studio,
    talk,
    tray::Tray,
    updates::{self, Updates},
    util::{lock, Id},
    voices::LiveVoice,
    window::{self, WindowState},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};
use tauri::{AppHandle, Manager, RunEvent};
use tauri_plugin_autostart::MacosLauncher;
use tokio::sync::Semaphore;
use yapdeck_engine::Engine;
use yapdeck_sources::Sources;

/// Everything that outlives the window.
///
/// Locks are held briefly and, where two are needed, taken in the order of the fields.
pub struct App {
    pub handle: AppHandle,
    pub paths: Paths,
    pub engine: Engine,
    pub saver: Saver,
    pub playback: Mutex<Playback>,
    pub settings: Mutex<SettingsFile>,
    pub library: Mutex<Library>,
    pub voices: Mutex<VoiceBook>,
    pub live_voice: Mutex<LiveVoice>,
    pub drafts: Mutex<HashMap<Id, Draft>>,
    /// Deleted sounds with the place they had, until the app closes.
    pub bin: Mutex<Vec<(usize, Sound)>>,
    pub last_preview: Mutex<Option<PathBuf>>,
    pub jobs: Mutex<HashMap<Id, Running>>,
    pub recording: Mutex<Option<Recording>>,
    pub decoding: Arc<Semaphore>,
    pub studio: Studio,
    pub hotkeys: Hotkeys,
    pub profiles: Profiles,
    pub mic: Mic,
    pub mixer: Mixer,
    pub remote: Remote,
    pub tray: Tray,
    pub window: WindowState,
    /// Files that were double-clicked, until the window asks for them.
    pub opened: Mutex<Vec<PathBuf>>,
    pub updates: Updates,
    sources: OnceLock<Sources>,
}

/// Runs `action` with the app's state.
pub fn with<T>(handle: &AppHandle, action: impl FnOnce(&App) -> T) -> T {
    action(&handle.state::<App>())
}

impl App {
    fn new(handle: AppHandle) -> crate::error::Result<Self> {
        let paths = Paths::new(&handle)?;
        let settings = store::load::<SettingsFile>(&paths.settings()).ready();
        let voices = VoiceBook::new(store::load(&paths.voices()));
        let mut library: Library = store::load(&paths.library());
        library.tidy_playlists();
        let playback = Playback {
            queue: store::load::<Queue>(&paths.queue()).ready(&library.known()),
            ..Playback::default()
        };
        let live_voice = LiveVoice {
            on: voices.file.on,
            current: voices.file.current.clone(),
            chain: voices
                .file
                .current
                .as_ref()
                .and_then(|id| voices.get(id))
                .map(|voice| voice.chain)
                .unwrap_or_default(),
            ..LiveVoice::default()
        };
        let (events, writes) = (handle.clone(), handle.clone());
        Ok(Self {
            engine: Engine::new(yapdeck_engine::Settings::default(), move |event| {
                with(&events, |app| app.follow_engine(event))
            }),
            saver: Saver::new(move |document| with(&writes, |app| app.write(document))),
            handle,
            paths,
            playback: Mutex::new(playback),
            settings: Mutex::new(settings),
            library: Mutex::new(library),
            voices: Mutex::new(voices),
            live_voice: Mutex::new(live_voice),
            drafts: Mutex::default(),
            bin: Mutex::default(),
            last_preview: Mutex::default(),
            jobs: Mutex::default(),
            recording: Mutex::default(),
            decoding: Arc::new(Semaphore::new(1)),
            studio: Studio::default(),
            hotkeys: Hotkeys::default(),
            profiles: Profiles::default(),
            mic: Mic::default(),
            mixer: Mixer::default(),
            remote: Remote::default(),
            tray: Tray::default(),
            window: WindowState::default(),
            opened: Mutex::default(),
            updates: Updates::default(),
            sources: OnceLock::new(),
        })
    }

    fn write(&self, document: Document) {
        let result = match document {
            Document::Library => {
                let library = lock(&self.library).clone();
                store::save(&self.paths.library(), &library)
            }
            Document::Settings => {
                let settings = lock(&self.settings).clone();
                store::save(&self.paths.settings(), &settings)
            }
            Document::Voices => {
                let voices = lock(&self.voices).file.clone();
                store::save(&self.paths.voices(), &voices)
            }
            Document::Studio => self.save_project(),
            Document::Queue => {
                let queue = lock(&self.playback).queue.clone();
                store::save(&self.paths.queue(), &queue)
            }
        };
        if let Err(error) = result {
            self.problem("storage", error.to_string());
        }
    }

    /// Set up on first use: its secure connections take memory most sessions do not need.
    pub fn sources(&self) -> &Sources {
        self.sources
            .get_or_init(|| Sources::new(self.paths.root.clone()))
    }

    /// Starts everything that was on when the app was last closed.
    fn begin(&self) {
        // Keeps a freshly made key and marks the version of an old file.
        self.saver.mark(Document::Settings);
        if let Err(error) = self.create_tray() {
            // Some Linux desktops have no tray. The window and a second launch still work.
            self.problem("tray", error.to_string());
        }
        self.prepare_strong_filter();
        self.apply_audio_settings();
        self.apply_voice();
        mic::watch_devices(self.handle.clone());
        self.refresh_hotkeys();
        self.refresh_profiles();
        self.restart_remote();
        self.wake_mixer();
        updates::watch(self.handle.clone());
    }

    /// The window may not be there yet, so it comes for the files itself.
    fn open_files(&self, files: Vec<PathBuf>) {
        if !files.is_empty() {
            lock(&self.opened).extend(files);
            self.announce_opened();
        }
    }

    /// Leaves nothing behind: no key held down, no unsaved change, no temporary file.
    pub fn shut_down(&self) {
        self.queue_stop();
        self.engine.stop_all(0.0);
        self.close_mixer();
        talk::hold(None);
        self.engine.set_voice(None);
        self.stop_remote();
        window::remember(self);
        self.saver.finish();
        #[cfg(target_os = "linux")]
        if let Err(error) = crate::cable::remove() {
            eprintln!("could not remove the virtual microphone: {error}");
        }
        if let Err(error) = self.paths.empty_temporary() {
            eprintln!("could not empty the cache: {error}");
        }
    }
}

pub fn run(request: Request) {
    talk::release_on_panic();
    // Two threads are plenty for a few requests at a time.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("the system can start threads");
    tauri::async_runtime::set(runtime.handle().clone());

    let mut context = tauri::generate_context!();
    let config = context.config_mut();
    config.identifier = instance_name(&config.identifier);

    let mut builder = tauri::Builder::default()
        // Must be the first plugin, so that a second launch ends before anything else happens.
        .plugin(tauri_plugin_single_instance::init(
            |handle, arguments, folder| {
                let arguments = arguments.get(1..).unwrap_or_default();
                let request = Request::parse(arguments, Path::new(&folder));
                if let Some(app) = handle.try_state::<App>() {
                    app.perform(&request.actions);
                    app.open_files(request.files.clone());
                    if request.wants_window() {
                        app.show_window();
                    }
                }
            },
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART]),
        ))
        .plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(not(windows))]
    {
        builder = builder.plugin(crate::hotkeys::plugin());
    }
    builder = commands::register(builder);

    let app = builder
        .setup(move |tauri| {
            let app = App::new(tauri.handle().clone()).map_err(|error| {
                std::io::Error::other(error.detail.unwrap_or_else(|| error.kind.into()))
            })?;
            tauri.manage(app);
            with(tauri.handle(), |app| {
                app.begin();
                app.perform(&request.actions);
                app.open_files(request.files.clone());
                let stay_hidden = request.autostart && app.settings().start_hidden;
                if request.wants_window() && !stay_hidden {
                    app.show_window();
                }
            });
            Ok(())
        })
        .build(context)
        .expect("the app can start");

    app.run(|handle, event| match event {
        // Only the window closed: the app goes on in the tray.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        RunEvent::Exit => with(handle, App::shut_down),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::show(handle),
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            let files = urls.iter().filter_map(|url| url.to_file_path().ok());
            let files = files.filter(|file| crate::cli::opens(file)).collect();
            with(handle, |app| app.open_files(files));
            window::show(handle);
        }
        _ => {}
    });
}
