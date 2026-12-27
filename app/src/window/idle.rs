//! What the browser engine keeps while the window is open but nobody uses it. Its memory grows with
//! use and hardly ever shrinks by itself.
//!
//! All of this happens in the look that the window takes once a second anyway.

use super::{webview, MAIN};
use crate::{
    app::{self, App},
    mixer::processes,
    util::lock,
};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewWindow};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
};

/// Another window has been in front for this long.
const UNFOCUSED: Duration = Duration::from_secs(60);
/// Nobody has touched the computer for this long.
const UNTOUCHED: Duration = Duration::from_secs(5 * 60);
/// When a page has settled in and takes what it usually does.
const SETTLED: Duration = Duration::from_secs(40);
/// How often the size is looked at while nobody is there.
const WEIGH_EVERY: Duration = Duration::from_secs(5 * 60);
/// Growth in bytes that is worth loading the page again.
const TOO_MUCH: u64 = 250 << 20;

#[derive(Default)]
pub struct Idle {
    unfocused: Option<Instant>,
    /// The browser was asked to make do with little.
    resting: bool,
    loaded: Option<Instant>,
    /// What the browser takes with a fresh page, in bytes.
    usual: Option<u64>,
    weighed: Option<Instant>,
}

/// What a look leads to.
#[derive(Debug, Default, PartialEq)]
struct Next {
    /// Whether the browser has to save memory from now on.
    rest: Option<bool>,
    weigh: bool,
}

impl Idle {
    pub fn page_loaded(&mut self) {
        self.loaded = Some(Instant::now());
        self.usual = None;
    }

    fn look(&mut self, now: Instant, untouched: Duration) -> Next {
        let unfocused = self
            .unfocused
            .is_some_and(|since| now.duration_since(since) >= UNFOCUSED);
        let away = unfocused || untouched >= UNTOUCHED;
        let rest = (away != self.resting).then_some(away);
        self.resting = away;
        let settled = self
            .loaded
            .is_some_and(|since| now.duration_since(since) >= SETTLED);
        let due = match self.weighed {
            _ if !settled => false,
            _ if self.usual.is_none() => true,
            Some(before) => away && now.duration_since(before) >= WEIGH_EVERY,
            None => away,
        };
        if due {
            self.weighed = Some(now);
        }
        Next { rest, weigh: due }
    }

    /// True if the browser has grown far beyond what it usually takes.
    fn is_heavy(&mut self, bytes: u64) -> bool {
        match self.usual {
            None => {
                self.usual = Some(bytes);
                false
            }
            Some(usual) => bytes > usual + TOO_MUCH,
        }
    }
}

pub fn focus(window: &WebviewWindow, on: bool) {
    let was_resting = app::with(window.app_handle(), |app| {
        let mut idle = lock(&app.window.idle);
        idle.unfocused = (!on).then(Instant::now);
        on && std::mem::take(&mut idle.resting)
    });
    if was_resting {
        webview::save_memory(window, false);
    }
}

pub fn look(handle: &AppHandle) {
    let Some(window) = handle.get_webview_window(MAIN) else {
        return;
    };
    let next = app::with(handle, |app| {
        lock(&app.window.idle).look(Instant::now(), untouched())
    });
    if let Some(on) = next.rest {
        webview::save_memory(&window, on);
    }
    if next.weigh {
        let handle = handle.clone();
        webview::browser_process(&window, move |browser| {
            // Looking at every process of the system takes a while.
            tauri::async_runtime::spawn_blocking(move || {
                app::with(&handle, |app| weigh(app, browser));
            });
        });
    }
}

fn weigh(app: &App, browser: u32) {
    let bytes = processes()
        .iter()
        .filter(|(id, parent, _)| *id == browser || *parent == browser)
        .map(|(id, ..)| memory_of(*id))
        .sum();
    if bytes > 0 && lock(&app.window.idle).is_heavy(bytes) {
        app.announce_heavy();
    }
}

/// Since the last key press or movement of the mouse, in any program.
fn untouched() -> Duration {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut last) } == 0 {
        return Duration::ZERO;
    }
    // Both count milliseconds since the computer was started, this one in 32 bits.
    let now = yapdeck_bus::now_ms() as u32;
    Duration::from_millis(now.wrapping_sub(last.dwTime).into())
}

/// What a process asked for and nobody else shares, in bytes, whether it is in memory right now or
/// not.
fn memory_of(process: u32) -> u64 {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return 0;
        }
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let known = K32GetProcessMemoryInfo(handle, &mut counters, size) != 0;
        CloseHandle(handle);
        if known {
            counters.PagefileUsage as u64
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USED: Duration = Duration::ZERO;

    #[test]
    fn rests_while_nobody_is_there() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut idle = Idle {
            unfocused: Some(start),
            ..Idle::default()
        };
        assert_eq!(idle.look(after(30), USED).rest, None);
        assert_eq!(idle.look(after(61), USED).rest, Some(true));
        assert_eq!(idle.look(after(62), USED).rest, None);
        idle.unfocused = None;
        assert_eq!(idle.look(after(70), USED).rest, Some(false));
        // Focused, but nobody at the computer.
        assert_eq!(idle.look(after(400), UNTOUCHED).rest, Some(true));
        assert_eq!(idle.look(after(401), USED).rest, Some(false));
    }

    #[test]
    fn weighs_a_fresh_page_once_and_then_only_while_away() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut idle = Idle {
            loaded: Some(start),
            ..Idle::default()
        };
        assert!(!idle.look(after(10), USED).weigh);
        assert!(idle.look(after(41), USED).weigh);
        assert!(!idle.is_heavy(200 << 20));
        assert!(!idle.look(after(2000), USED).weigh);
        idle.unfocused = Some(after(2000));
        assert!(idle.look(after(2061), USED).weigh);
        assert!(!idle.is_heavy(400 << 20));
        assert!(!idle.look(after(2100), USED).weigh);
        assert!(idle.look(after(2400), USED).weigh);
        assert!(idle.is_heavy(500 << 20));
        // The page that takes its place is measured anew.
        idle.page_loaded();
        assert_eq!(idle.usual, None);
    }

    #[test]
    fn knows_its_own_size() {
        assert!(memory_of(std::process::id()) > 1 << 20);
        assert_eq!(memory_of(u32::MAX), 0);
    }
}
