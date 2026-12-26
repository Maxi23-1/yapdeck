//! Runs this same executable as administrator and waits for it.

use crate::FLAG;
use std::{ffi::OsStr, io, mem::size_of, os::windows::ffi::OsStrExt, ptr::null_mut};
use windows_sys::{
    w,
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED},
        System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
        UI::{
            Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
};

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The user said no to the Windows permission prompt.
    Declined,
    Failed(i32),
}

/// Blocks until the helper exits, so call it from a worker thread.
pub fn run_elevated(arguments: &[&str]) -> io::Result<Outcome> {
    let program = wide(std::env::current_exe()?.as_os_str());
    let line: String = std::iter::once(&FLAG)
        .chain(arguments)
        .map(|argument| format!("\"{argument}\" "))
        .collect();
    let line = wide(OsStr::new(&line));
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS;
        info.hwnd = null_mut();
        info.lpVerb = w!("runas");
        info.lpFile = program.as_ptr();
        info.lpParameters = line.as_ptr();
        info.nShow = SW_HIDE;
        if ShellExecuteExW(&mut info) == 0 {
            let error = io::Error::last_os_error();
            return match error.raw_os_error() {
                Some(code) if code == ERROR_CANCELLED as i32 => Ok(Outcome::Declined),
                _ => Err(error),
            };
        }
        let mut code = 1u32;
        WaitForSingleObject(info.hProcess, INFINITE);
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Ok(match code {
            0 => Outcome::Done,
            code => Outcome::Failed(code as i32),
        })
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}
