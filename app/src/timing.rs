//! `YAPDECK_TIMING=1` prints how long after the start of the program each step of opening was reached.

use crate::util::now_ms;
use std::sync::OnceLock;

/// When the program was started, in milliseconds since 1970. None unless somebody measures.
static STARTED: OnceLock<Option<u64>> = OnceLock::new();

/// Call it first thing.
pub fn begin() {
    let wanted = std::env::var_os("YAPDECK_TIMING").is_some_and(|value| value != "0");
    let _ = STARTED.set(wanted.then(|| process_start().unwrap_or_else(now_ms)));
    mark("main");
}

pub fn is_on() -> bool {
    STARTED.get().is_some_and(Option::is_some)
}

pub fn mark(step: &str) {
    if is_on() {
        mark_at(step, now_ms());
    }
}

/// For steps of the page, which looks at the same clock.
pub fn mark_at(step: &str, at: u64) {
    if let Some(Some(started)) = STARTED.get() {
        eprintln!("{:>6} ms  {step}", at.saturating_sub(*started));
    }
}

/// Includes the time that the system took to load the program.
#[cfg(windows)]
fn process_start() -> Option<u64> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    /// From 1601, where Windows starts counting, to 1970.
    const EPOCHS: u64 = 11_644_473_600_000;
    unsafe {
        let mut times: [FILETIME; 4] = std::mem::zeroed();
        let [created, exited, kernel, user] = &mut times;
        if GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) == 0 {
            return None;
        }
        let steps = u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime);
        (steps / 10_000).checked_sub(EPOCHS)
    }
}

#[cfg(not(windows))]
fn process_start() -> Option<u64> {
    None
}
