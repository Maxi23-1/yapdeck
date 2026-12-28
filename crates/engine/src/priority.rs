//! How much the system cares about the thread that asks.

/// For threads that audio waits for. The system then runs them before any window, game or browser.
pub fn raise() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::{w, Win32::System::Threading::AvSetMmThreadCharacteristicsW};
        let mut task = 0;
        AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task);
    }
}

/// For long work that nobody should notice, such as decoding a song while another one plays.
pub fn lower() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST,
        };
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
}
