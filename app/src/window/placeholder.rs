//! A bare minimised window that keeps the taskbar button while the real one sleeps.

use crate::app;
use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicIsize, Ordering::SeqCst},
};
use tauri::AppHandle;
use windows_sys::{
    core::PCWSTR,
    w,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, LoadIconW,
            PostMessageW, RegisterClassW, SetWindowLongPtrW, ShowWindow, CW_USEDEFAULT,
            GWLP_USERDATA, SC_MAXIMIZE, SC_RESTORE, SW_SHOWMINNOACTIVE, WM_APP, WM_CLOSE,
            WM_NCDESTROY, WM_QUERYOPEN, WM_SYSCOMMAND, WNDCLASSW, WS_EX_APPWINDOW,
            WS_OVERLAPPEDWINDOW,
        },
    },
};

const CLASS: PCWSTR = w!("YapdeckAsleep");
const WM_REMOVE: u32 = WM_APP;
/// The number Tauri gives the icon in the executable.
const ICON: usize = 32512;

#[derive(Default)]
pub struct Placeholder(AtomicIsize);

impl Placeholder {
    /// Only on the main thread, which will also serve the window's messages.
    pub fn create(&self, handle: &AppHandle) {
        unsafe {
            let module = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(respond),
                hInstance: module,
                hIcon: LoadIconW(module, ICON as PCWSTR),
                lpszClassName: CLASS,
                ..std::mem::zeroed()
            };
            // Fails from the second time on, because the class exists.
            RegisterClassW(&class);
            let window = CreateWindowExW(
                WS_EX_APPWINDOW,
                CLASS,
                w!("Yapdeck"),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if window.is_null() {
                return;
            }
            let handle = Box::into_raw(Box::new(handle.clone()));
            SetWindowLongPtrW(window, GWLP_USERDATA, handle as isize);
            ShowWindow(window, SW_SHOWMINNOACTIVE);
            self.0.store(window as isize, SeqCst);
        }
    }

    pub fn remove(&self) {
        let window = self.0.swap(0, SeqCst) as HWND;
        if !window.is_null() {
            // A window can only be destroyed by its own thread.
            unsafe { PostMessageW(window, WM_REMOVE, 0, 0) };
        }
    }
}

fn asks_to_open(command: WPARAM) -> bool {
    // The lowest four bits are the system's own.
    matches!(command as u32 & 0xFFF0, SC_RESTORE | SC_MAXIMIZE)
}

unsafe extern "system" fn respond(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handle = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut AppHandle;
    match message {
        // Never restored itself: the real window opens instead. Which of these messages comes
        // depends on how the user asked.
        WM_SYSCOMMAND if !handle.is_null() && asks_to_open(wparam) => {
            super::show(&*handle);
            0
        }
        WM_QUERYOPEN if !handle.is_null() => {
            super::show(&*handle);
            0
        }
        WM_CLOSE if !handle.is_null() => {
            app::with(&*handle, |app| {
                app.window.placeholder.remove();
                if !app.settings().close_to_tray {
                    app.handle.exit(0);
                }
            });
            0
        }
        WM_REMOVE => {
            DestroyWindow(window);
            0
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            if !handle.is_null() {
                drop(Box::from_raw(handle));
            }
            DefWindowProcW(window, message, wparam, lparam)
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}
