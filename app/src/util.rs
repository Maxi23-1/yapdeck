use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

pub type Id = String;

/// A panic in one command must not take the rest of the app down with it.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system provides random numbers");
    bytes
}

/// A number from 0 up to, but not including, `limit`.
pub fn random_below(limit: usize) -> usize {
    (u64::from_le_bytes(random_bytes()) % limit.max(1) as u64) as usize
}

/// Short enough to type on a command line, long enough to never repeat in one library.
pub fn new_id() -> Id {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    random_bytes::<10>()
        .iter()
        .map(|byte| LETTERS[*byte as usize % LETTERS.len()] as char)
        .collect()
}

/// Ids become file names, so one read from a file or a request is checked first.
pub fn is_safe_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Fails if the computer is nearly out of memory. A program that gets none anymore is over at once,
/// so whatever needs a lot of it asks first.
pub fn check_memory(needed: u64) -> crate::error::Result<()> {
    match free_memory() {
        Some(free) if free < needed => {
            let free = format!("{} MB left", free >> 20);
            Err(crate::error::AppError::new("lowMemory", free))
        }
        _ => Ok(()),
    }
}

/// Bytes that can still be handed out, or none if nobody knows.
#[cfg(windows)]
fn free_memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullAvailPageFile)
}

/// The others give out more than there is, and make room when it is used.
#[cfg(not(windows))]
fn free_memory() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_safe_and_differ() {
        let (a, b) = (new_id(), new_id());
        assert!(is_safe_id(&a) && a != b);
        assert!(!is_safe_id("../x") && !is_safe_id("") && !is_safe_id("a.b"));
    }

    #[test]
    fn random_numbers_stay_in_range() {
        assert!((0..200).all(|_| random_below(3) < 3));
        assert_eq!(random_below(0), 0);
    }

    #[test]
    fn asking_for_too_much_memory_fails() {
        assert!(check_memory(0).is_ok());
        assert_eq!(check_memory(u64::MAX).is_err(), cfg!(windows));
    }
}
