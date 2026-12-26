//! Holds the push-to-talk key of the game or call down while sounds are playing to others.

use crate::hotkeys::Key;

pub const SUPPORTED: bool = cfg!(windows);

/// Marks the keys we press, so that they are not taken for the user's.
#[cfg(windows)]
pub const OURS: u32 = 0x5941_5044;

/// Holds `key` down, or lets go with `None`. Doing it again changes nothing.
#[cfg(windows)]
pub fn hold(key: Option<Key>) {
    system::hold(key);
}

#[cfg(not(windows))]
pub fn hold(_: Option<Key>) {}

/// Whether we are the one pressing `key`.
#[cfg(windows)]
pub fn is_holding(key: Key) -> bool {
    system::is_holding(key)
}

/// Lets go of the key even if the app is about to crash.
pub fn release_on_panic() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        hold(None);
        report(info);
    }));
}

#[cfg(windows)]
mod system {
    use super::Key;
    use std::{
        mem::size_of,
        sync::atomic::{AtomicU16, Ordering::SeqCst},
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
        KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
    };

    const NONE: u16 = u16::MAX;
    /// A plain number, so that even a panic in the middle of anything can release the key.
    static HELD: AtomicU16 = AtomicU16::new(NONE);

    pub fn hold(key: Option<Key>) {
        let new = key.map_or(NONE, |key| key.index() as u16);
        let old = HELD.swap(new, SeqCst);
        if old == new {
            return;
        }
        let old = u8::try_from(old).ok().and_then(Key::from_index);
        let inputs: Vec<INPUT> = old
            .map(|key| input(key, false))
            .into_iter()
            .chain(key.map(|key| input(key, true)))
            .collect();
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            );
        }
    }

    pub fn is_holding(key: Key) -> bool {
        HELD.load(SeqCst) == key.index() as u16
    }

    fn input(key: Key, down: bool) -> INPUT {
        if key.is_mouse() {
            return mouse(key, down);
        }
        let scan = key.scan();
        let mut flags = KEYEVENTF_SCANCODE;
        if scan & 0xFF00 != 0 {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        let ki = KEYBDINPUT {
            wVk: 0,
            wScan: scan & 0xFF,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: super::OURS as usize,
        };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki },
        }
    }

    fn mouse(key: Key, down: bool) -> INPUT {
        let side = if down {
            MOUSEEVENTF_XDOWN
        } else {
            MOUSEEVENTF_XUP
        };
        let (flags, data) = match key.name() {
            "Mouse4" => (side, 1),
            "Mouse5" => (side, 2),
            _ if down => (MOUSEEVENTF_MIDDLEDOWN, 0),
            _ => (MOUSEEVENTF_MIDDLEUP, 0),
        };
        let mi = MOUSEINPUT {
            dx: 0,
            dy: 0,
            mouseData: data,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: super::OURS as usize,
        };
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 { mi },
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn extended_keys_are_marked() {
            let flags = |name| unsafe {
                let input = input(Key::named(name).unwrap(), true);
                (input.Anonymous.ki.wScan, input.Anonymous.ki.dwFlags)
            };
            assert_eq!(flags("KeyV"), (0x2F, KEYEVENTF_SCANCODE));
            let extended = KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY;
            assert_eq!(flags("ControlRight"), (0x1D, extended));
        }
    }
}
