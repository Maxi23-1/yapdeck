//! The window exists only while it is needed: closing it to the tray, or leaving it minimised for
//! a while, destroys it together with the whole browser engine behind it.

#[cfg(windows)]
mod idle;
#[cfg(windows)]
mod placeholder;
#[cfg(windows)]
mod webview;

use crate::{
    app::{self, App},
    error::Result,
    model::Theme,
    store, timing,
    util::lock,
};
use serde::{Deserialize, Serialize};
use std::{sync::Mutex, time::Duration};
use tauri::{
    async_runtime::JoinHandle, webview::PageLoadEvent, window::Color, AppHandle, Manager,
    PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

pub const MAIN: &str = "main";
const SIZE: (f64, f64) = (1180.0, 760.0);
const SMALLEST: (f64, f64) = (760.0, 520.0);
const DARK: Color = Color(0x0e, 0x0f, 0x11, 0xff);
const LIGHT: Color = Color(0xf1, 0xf0, 0xed, 0xff);
/// How long the window stays minimised before it is put to sleep.
const NAP_AFTER: Duration = Duration::from_secs(20);
/// A page that never finishes loading must not leave the user without a window.
const SHOW_ANYWAY: Duration = Duration::from_secs(4);
/// By then the browser engine has finished closing.
#[cfg(windows)]
const SETTLED_AFTER: Duration = Duration::from_secs(3);
const LOOK_EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct WindowState {
    /// Held while the window is being made, so that two requests do not make two.
    opening: Mutex<()>,
    placement: Mutex<Placement>,
    /// Waits to put a minimised window to sleep.
    nap: Mutex<Option<JoinHandle<()>>>,
    /// Notices what the system does not report by itself.
    lookout: Mutex<Option<JoinHandle<()>>>,
    #[cfg(windows)]
    placeholder: placeholder::Placeholder,
    #[cfg(windows)]
    idle: Mutex<idle::Idle>,
}

/// Where the window was, in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Placement {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

pub fn is_open(handle: &AppHandle) -> bool {
    handle.get_webview_window(MAIN).is_some()
}

/// Brings the window to the front, making it first if necessary.
pub fn show(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window(MAIN) {
        bring_forward(&window);
        return;
    }
    let handle = handle.clone();
    // Making a window waits for the main thread, which may be the one we are on.
    std::thread::spawn(move || {
        app::with(&handle, |app| {
            let _opening = lock(&app.window.opening);
            if let Some(window) = handle.get_webview_window(MAIN) {
                bring_forward(&window);
            } else if let Err(error) = open(app) {
                eprintln!("could not open the window: {error:?}");
            }
        })
    });
}

fn bring_forward(window: &WebviewWindow) {
    // A window that is closing right now refuses, which is fine.
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

fn open(app: &App) -> Result<()> {
    timing::mark("window requested");
    let handle = &app.handle;
    let theme = app.settings().theme;
    // The page knows its colours only once it has read the settings.
    let first_look = match theme {
        Theme::Light => "document.documentElement.dataset.theme = 'light'",
        Theme::Dark => "",
        Theme::System => {
            "if (matchMedia('(prefers-color-scheme: light)').matches) document.documentElement.dataset.theme = 'light'"
        }
    };
    let mut builder = WebviewWindowBuilder::new(handle, MAIN, WebviewUrl::default())
        .title("Yapdeck")
        .decorations(false)
        .shadow(true)
        .inner_size(SIZE.0, SIZE.1)
        .min_inner_size(SMALLEST.0, SMALLEST.1)
        .center()
        .visible(false)
        .background_color(if theme == Theme::Light { LIGHT } else { DARK })
        .initialization_script(first_look)
        .general_autofill_enabled(false)
        .browser_extensions_enabled(false)
        .zoom_hotkeys_enabled(false)
        .on_page_load(|window, page| match page.event() {
            PageLoadEvent::Started => {
                timing::mark("page requested");
                app::with(window.app_handle(), App::forget_page);
            }
            PageLoadEvent::Finished => {
                timing::mark("page loaded");
                reveal(&window);
                #[cfg(windows)]
                app::with(window.app_handle(), |app| {
                    lock(&app.window.idle).page_loaded()
                });
            }
        });
    if !cfg!(debug_assertions) {
        builder = builder.browser_accelerator_keys(false);
    }
    if let Some(folder) = &app.paths.browser {
        builder = builder.data_directory(folder.clone());
    }
    #[cfg(windows)]
    {
        builder = builder.additional_browser_args(webview::ARGUMENTS);
    }
    let window = builder.build()?;
    timing::mark("window made");
    #[cfg(windows)]
    webview::configure(&window);
    restore(app, &window);

    let events = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { .. } => {
            let handle = events.app_handle();
            if !app::with(handle, |app| app.settings().close_to_tray) {
                handle.exit(0);
            }
        }
        WindowEvent::Moved(_) => note_placement(&events),
        WindowEvent::Resized(_) => {
            note_placement(&events);
            minimised_or_not(&events);
        }
        #[cfg(windows)]
        WindowEvent::Focused(on) => idle::focus(&events, *on),
        WindowEvent::Destroyed => app::with(events.app_handle(), App::window_closed),
        _ => {}
    });
    *lock(&app.window.lookout) = Some(look_out(handle.clone()));

    let waiting = window.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SHOW_ANYWAY).await;
        reveal(&waiting);
    });
    Ok(())
}

/// Shows a new window once, when its page is ready.
fn reveal(window: &WebviewWindow) {
    if window.is_visible().unwrap_or(true) || window.is_minimized().unwrap_or(false) {
        return;
    }
    bring_forward(window);
    #[cfg(windows)]
    app::with(window.app_handle(), |app| app.window.placeholder.remove());
}

fn restore(app: &App, window: &WebviewWindow) {
    let placement: Placement = store::load(&app.paths.window());
    let on_a_screen = window.available_monitors().is_ok_and(|monitors| {
        monitors.iter().any(|monitor| {
            let (at, size) = (monitor.position(), monitor.size());
            // The middle of the title bar, so that it can be dragged back.
            let x = placement.x + placement.width as i32 / 2;
            let y = placement.y + 10;
            (at.x..at.x + size.width as i32).contains(&x)
                && (at.y..at.y + size.height as i32).contains(&y)
        })
    });
    if placement.width == 0 || !on_a_screen {
        return;
    }
    *lock(&app.window.placement) = placement;
    let _ = window.set_position(PhysicalPosition::new(placement.x, placement.y));
    let _ = window.set_size(PhysicalSize::new(placement.width, placement.height));
    if placement.maximized {
        let _ = window.maximize();
    }
}

/// Notes where the window is. While it is maximised or minimised, the place it would go back to is
/// still the one from before.
fn note_placement(window: &WebviewWindow) {
    let is = |state: tauri::Result<bool>| state.unwrap_or(false);
    if is(window.is_minimized()) || !is(window.is_visible()) {
        return;
    }
    let maximized = is(window.is_maximized());
    let bounds = (window.outer_position(), window.inner_size());
    app::with(window.app_handle(), |app| {
        let mut placement = lock(&app.window.placement);
        placement.maximized = maximized;
        if let (false, (Ok(at), Ok(size))) = (maximized, bounds) {
            (placement.x, placement.y) = (at.x, at.y);
            (placement.width, placement.height) = (size.width, size.height);
        }
    });
}

/// Saves where the window was last seen.
pub fn remember(app: &App) {
    let path = app.paths.window();
    let placement = *lock(&app.window.placement);
    if placement != Placement::default() && placement != store::load(&path) {
        // Losing this only means that the window opens somewhere else.
        let _ = store::save(&path, &placement);
    }
}

fn minimised_or_not(window: &WebviewWindow) {
    let handle = window.app_handle();
    let minimised = window.is_minimized().unwrap_or(false);
    app::with(handle, |app| {
        let mut nap = lock(&app.window.nap);
        if minimised == nap.is_some() {
            return;
        }
        #[cfg(windows)]
        webview::save_memory(window, minimised);
        if let Some(nap) = nap.take() {
            nap.abort();
        }
        if minimised {
            let handle = handle.clone();
            *nap = Some(tauri::async_runtime::spawn(async move {
                tokio::time::sleep(NAP_AFTER).await;
                let inner = handle.clone();
                let _ = handle.run_on_main_thread(move || fall_asleep(&inner));
            }));
        }
    });
}

/// Destroys a window that is still minimised. On Windows its taskbar button is taken over by an
/// empty window; elsewhere the app is reopened from the tray, the Dock or by starting it again.
fn fall_asleep(handle: &AppHandle) {
    let Some(window) = handle.get_webview_window(MAIN) else {
        return;
    };
    let allowed = app::with(handle, |app| {
        app.settings().sleep_when_minimized && lock(&app.recording).is_none()
    });
    if !allowed || !window.is_minimized().unwrap_or(false) {
        return;
    }
    #[cfg(windows)]
    app::with(handle, |app| app.window.placeholder.create(handle));
    let _ = window.destroy();
}

/// Watches, while the window is open, whether some program records.
fn look_out(handle: AppHandle) -> JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let mut seen = None;
        let mut looks = 0u32;
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            app::with(&handle, |app| {
                let live = app.is_live(|| seen.unwrap_or(false));
                if seen.replace(live) != Some(live) {
                    app.announce_mic();
                }
            });
            looks += 1;
            #[cfg(windows)]
            idle::look(&handle);
            if cfg!(not(windows)) && looks.is_multiple_of(3) {
                let handle = handle.clone();
                let look = move || app::with(&handle, App::refresh_devices);
                let _ = tauri::async_runtime::spawn_blocking(look).await;
            }
        }
    })
}

impl App {
    pub fn show_window(&self) {
        show(&self.handle);
    }

    /// Undoes what a page asked for, for when it is gone or loaded again.
    fn forget_page(&self) {
        self.suspend_hotkeys(false);
        self.engine.watch_mic(false);
        let drafts: Vec<_> = lock(&self.drafts).keys().cloned().collect();
        drafts.iter().for_each(|id| self.drop_draft(id));
    }

    /// Ends what only makes sense with a window.
    fn window_closed(&self) {
        remember(self);
        for task in [&self.window.nap, &self.window.lookout] {
            if let Some(task) = lock(task).take() {
                task.abort();
            }
        }
        self.forget_page();
        if lock(&self.recording).take().is_some() {
            self.engine.stop_recording();
        }
        self.close_project();
        #[cfg(windows)]
        {
            *lock(&self.window.idle) = idle::Idle::default();
        }
        #[cfg(windows)]
        tauri::async_runtime::spawn(async {
            tokio::time::sleep(SETTLED_AFTER).await;
            webview::trim_memory();
        });
    }
}
