//! What keeps the app from starting at all. There is no window yet to say it in.

use crate::{error::AppError, paths, tray::system_word};

#[cfg(windows)]
const WEBVIEW: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// Tells the user why there is nothing to see. Waits until they have read it.
pub fn explain(error: &AppError) {
    let detail = error.detail.as_deref().unwrap_or(error.kind);
    let mut text = format!("{}\n{detail}", system_word("unwritable"));
    if paths::is_portable() {
        text = format!("{text}\n\n{}", system_word("moveIt"));
    }
    #[cfg(windows)]
    show(&text, false);
    #[cfg(not(windows))]
    eprintln!("{text}");
}

/// The installer brings the browser engine along, but the portable version has to do without. False
/// if it is missing.
#[cfg(windows)]
pub fn has_browser_engine() -> bool {
    if !paths::is_portable() || tauri::webview_version().is_ok() {
        return true;
    }
    if show(&system_word("needsWebview"), true) {
        let _ = tauri_plugin_opener::open_url(WEBVIEW, None::<&str>);
    }
    false
}

/// True if the user pressed OK. A `question` can be answered with no.
#[cfg(windows)]
fn show(text: &str, question: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDOK, MB_ICONWARNING, MB_OK, MB_OKCANCEL, MB_SETFOREGROUND,
    };
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (text, title) = (wide(text), wide("Yapdeck"));
    let buttons = if question { MB_OKCANCEL } else { MB_OK };
    let style = buttons | MB_ICONWARNING | MB_SETFOREGROUND;
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), style) == IDOK }
}
