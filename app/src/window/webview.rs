//! WebView2 settings that Tauri has no option for.

use tauri::WebviewWindow;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows_core::Interface;

/// The first group is what Tauri passes by default. The rest switches off background services of
/// the browser that a local page has no use for.
pub const ARGUMENTS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,\
    Translate,OptimizationHints,MediaRouter,BackForwardCache,SpareRendererForSitePerProcess,\
    AutofillServerCommunication,msEdgeUpdateLaunchServicesPreferredVersion \
    --autoplay-policy=no-user-gesture-required \
    --renderer-process-limit=1 \
    --disable-background-networking \
    --disable-component-update \
    --disable-domain-reliability \
    --disable-sync \
    --disk-cache-size=1048576";

/// Right-click menus and the status bar belong to a browser, not to an app.
pub fn configure(window: &WebviewWindow) {
    let _ = window.with_webview(|webview| unsafe {
        let _ = webview
            .controller()
            .CoreWebView2()
            .and_then(|core| core.Settings())
            .and_then(|settings| {
                settings.SetAreDefaultContextMenusEnabled(cfg!(debug_assertions))?;
                settings.SetIsStatusBarEnabled(false)
            });
    });
}

/// The browser's first process, which started all of its others.
pub fn browser_process(window: &WebviewWindow, found: impl FnOnce(u32) + Send + 'static) {
    let _ = window.with_webview(move |webview| unsafe {
        let mut id = 0;
        let asked = webview
            .controller()
            .CoreWebView2()
            .and_then(|core| core.BrowserProcessId(&mut id));
        if asked.is_ok() {
            found(id);
        }
    });
}

/// Asks the browser to give back what it can while nobody looks.
pub fn save_memory(window: &WebviewWindow, on: bool) {
    let level = if on {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    // Old versions of WebView2 cannot do this.
    let _ = window.with_webview(move |webview| unsafe {
        let _ = webview
            .controller()
            .CoreWebView2()
            .and_then(|core| core.cast::<ICoreWebView2_19>())
            .and_then(|core| core.SetMemoryUsageTargetLevel(level));
    });
}

/// Gives back the pages of the libraries that only the window needed. The next window loads them
/// again.
pub fn trim_memory() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}
