//! Runs this same executable as administrator and waits for it.

use crate::FLAG;
use std::{ffi::OsStr, io, mem::size_of, os::windows::ffi::OsStrExt, ptr::null_mut};
use windows_sys::{
    w,
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, LUID},
        Security::{
            AdjustTokenPrivileges, LookupPrivilegeValueW, SE_BACKUP_NAME, SE_PRIVILEGE_ENABLED,
            SE_RESTORE_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
        },
        System::Threading::{
            GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject, INFINITE,
        },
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

/// Switches on two rights every administrator has but no program starts with. They open registry
/// keys whatever the keys' own permissions say.
pub(crate) fn allow_backup_access() -> io::Result<()> {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut result = Ok(());
        for name in [SE_BACKUP_NAME, SE_RESTORE_NAME] {
            let mut change: TOKEN_PRIVILEGES = std::mem::zeroed();
            let mut id: LUID = std::mem::zeroed();
            LookupPrivilegeValueW(null_mut(), name, &mut id);
            change.PrivilegeCount = 1;
            change.Privileges[0].Luid = id;
            change.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            // Succeeds even when it changed nothing; the last error tells.
            AdjustTokenPrivileges(token, 0, &change, 0, null_mut(), null_mut());
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(0) {
                result = Err(error);
            }
        }
        CloseHandle(token);
        result
    }
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}
