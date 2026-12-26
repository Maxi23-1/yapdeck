use super::Program;
use crate::app;
use std::{path::Path, ptr::null_mut, sync::mpsc};
use tauri::AppHandle;
use windows_sys::{
    core::BOOL,
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        System::Threading::{
            GetCurrentProcessId, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::{
            Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
            WindowsAndMessaging::{
                EnumWindows, GetForegroundWindow, GetMessageW, GetWindowLongW, GetWindowTextW,
                GetWindowThreadProcessId, IsWindowVisible, PostThreadMessageW,
                EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, MSG, WINEVENT_OUTOFCONTEXT, WM_APP, WM_QUIT,
                WS_EX_TOOLWINDOW,
            },
        },
    },
};

const WM_FOREGROUND: u32 = WM_APP;

/// A thread that sleeps until another window comes to the front.
pub struct Watcher {
    thread: u32,
}

impl Watcher {
    pub fn start(handle: AppHandle) -> Option<Self> {
        let (ready, started) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(pass_on),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            let thread = GetCurrentThreadId();
            PostThreadMessageW(thread, WM_FOREGROUND, 0, 0);
            let _ = ready.send(thread);
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                if message.message == WM_FOREGROUND {
                    let program = program_of(GetForegroundWindow()).unwrap_or_default();
                    app::with(&handle, |app| app.program_in_front(&program));
                }
            }
            UnhookWinEvent(hook);
        });
        started.recv().ok().map(|thread| Self { thread })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
    }
}

/// Called on the watching thread, from inside `GetMessageW`.
unsafe extern "system" fn pass_on(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    PostThreadMessageW(GetCurrentThreadId(), WM_FOREGROUND, 0, 0);
}

unsafe fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    GetWindowThreadProcessId(window, &mut process);
    process
}

unsafe fn program_of(window: HWND) -> Option<String> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_of(window));
    if process.is_null() {
        return None;
    }
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    let found = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length) != 0;
    CloseHandle(process);
    let path = String::from_utf16_lossy(&path[..length as usize]);
    let name = Path::new(&path).file_name()?.to_string_lossy();
    found.then(|| name.into_owned())
}

/// Programs with a window the user can see, one entry each.
pub fn running_programs() -> Vec<Program> {
    unsafe extern "system" fn collect(window: HWND, found: LPARAM) -> BOOL {
        let found = &mut *(found as *mut Vec<Program>);
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut _,
            size_of::<u32>() as u32,
        );
        let is_tool = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
        if IsWindowVisible(window) == 0
            || cloaked != 0
            || is_tool
            || process_of(window) == GetCurrentProcessId()
        {
            return 1;
        }
        let mut title = [0u16; 256];
        let length = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
        let title = String::from_utf16_lossy(&title[..length.max(0) as usize]);
        if let Some(program) = program_of(window).filter(|_| !title.is_empty()) {
            if !found.iter().any(|known| known.program == program) {
                found.push(Program { program, title });
            }
        }
        1
    }
    let mut found: Vec<Program> = Vec::new();
    unsafe { EnumWindows(Some(collect), &mut found as *mut _ as LPARAM) };
    found.sort_by_key(|program| program.program.to_lowercase());
    found
}
