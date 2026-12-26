//! Windows: raw keyboard input on a hidden window. The key still reaches the game, presses and
//! releases both arrive, and nothing runs while no key is touched.
//!
//! Raw mouse input would also report every movement, so mouse buttons are polled instead, and only
//! while one of them is bound.

use super::{
    key::{Key, Mods},
    Combo,
};
use crate::{app::App, talk, util::lock};
use std::{
    collections::HashMap,
    mem::size_of,
    ptr::null_mut,
    sync::{mpsc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use windows_sys::{
    w,
    Win32::{
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::{
                GetRawInputData,
                KeyboardAndMouse::{
                    GetAsyncKeyState, MapVirtualKeyW, MAPVK_VK_TO_VSC_EX, VK_CONTROL, VK_LWIN,
                    VK_MBUTTON, VK_MENU, VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
                },
                RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
                RAWKEYBOARD, RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEKEYBOARD,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DispatchMessageW, GetMessageW, KillTimer, PostThreadMessageW,
                SetTimer, HWND_MESSAGE, MSG, RI_KEY_BREAK, RI_KEY_E0, RI_KEY_E1, WM_APP, WM_INPUT,
                WM_TIMER,
            },
        },
    },
};

/// Tells the thread that [`Listener::wanted`] changed.
const WM_WANTED: u32 = WM_APP;
const MOUSE_TIMER: usize = 1;
const MOUSE_POLL_MS: u32 = 10;
/// Auto-repeat comes much faster than this. A press after a longer pause is a new one, even if the
/// release got lost, as it does when the screen is locked with the key down.
const REPEAT: Duration = Duration::from_millis(1200);

#[derive(Default)]
pub struct Listener {
    wanted: Mutex<Vec<Key>>,
    thread: OnceLock<u32>,
}

impl Listener {
    /// The thread starts with the first binding.
    pub fn listen(&self, app: &App, combos: Vec<Combo>) {
        let mut keys: Vec<Key> = Vec::new();
        for combo in combos {
            if !keys.contains(&combo.key) {
                keys.push(combo.key);
            }
        }
        if keys.is_empty() && self.thread.get().is_none() {
            return;
        }
        *lock(&self.wanted) = keys;
        let thread = *self.thread.get_or_init(|| {
            let handle = app.handle.clone();
            let (ready, started) = mpsc::channel();
            std::thread::spawn(move || run(handle, ready));
            started.recv().unwrap_or(0)
        });
        // Safe with any id: a thread that is gone only makes the call fail.
        let sent = unsafe { PostThreadMessageW(thread, WM_WANTED, 0, 0) } != 0;
        if !sent {
            app.problem("hotkey", std::io::Error::last_os_error().to_string());
        }
    }
}

fn run(handle: AppHandle, ready: mpsc::Sender<u32>) {
    unsafe {
        // Any window will do: messages are handled in the loop below, not by the window.
        let window = CreateWindowExW(
            0,
            w!("STATIC"),
            w!("Yapdeck hotkeys"),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null_mut(),
        );
        // Creating the window also created the message queue, so nothing sent from now on is lost.
        let _ = ready.send(GetCurrentThreadId());
        drop(ready);
        let app = handle.state::<App>();
        let mut keyboard = Keyboard::default();
        let mut mouse: Vec<(Key, bool)> = Vec::new();
        let mut listening = false;

        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            match message.message {
                WM_INPUT => {
                    if let Some(change) = read(message.lParam as HRAWINPUT)
                        .and_then(|raw| keyboard.update(raw.0, raw.1, Instant::now()))
                    {
                        match change {
                            Change::Down(key) => {
                                app.key_down(key, keyboard.modifiers(key, system_modifiers()))
                            }
                            Change::Up(key) => app.key_up(key),
                        }
                    }
                }
                WM_TIMER if message.wParam == MOUSE_TIMER => {
                    for (key, was_down) in &mut mouse {
                        if talk::is_holding(*key) {
                            continue;
                        }
                        let down = is_down(mouse_code(*key));
                        if down != std::mem::replace(was_down, down) {
                            if down {
                                app.key_down(*key, system_modifiers());
                            } else {
                                app.key_up(*key);
                            }
                        }
                    }
                }
                WM_WANTED => {
                    let wanted = lock(&app.hotkeys.listener.wanted).clone();
                    let (buttons, keys): (Vec<Key>, Vec<Key>) =
                        wanted.into_iter().partition(|key| key.is_mouse());
                    mouse = buttons
                        .into_iter()
                        .map(|key| (key, is_down(mouse_code(key))))
                        .collect();
                    if mouse.is_empty() {
                        KillTimer(window, MOUSE_TIMER);
                    } else {
                        SetTimer(window, MOUSE_TIMER, MOUSE_POLL_MS, None);
                    }
                    if listening != !keys.is_empty() {
                        listening = !listening;
                        keyboard = Keyboard::default();
                        if !watch_keyboard(window, listening) {
                            let error = std::io::Error::last_os_error();
                            app.problem("hotkey", error.to_string());
                        }
                    }
                }
                _ => {
                    DispatchMessageW(&message);
                }
            }
        }
    }
}

unsafe fn watch_keyboard(window: windows_sys::Win32::Foundation::HWND, on: bool) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
        hwndTarget: if on { window } else { null_mut() },
    };
    RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0
}

/// The key and whether it went down. `None` for the keys we press ourselves. Those of other
/// programs count, because macro keyboards and Stream Decks work that way.
unsafe fn read(handle: HRAWINPUT) -> Option<(Key, bool)> {
    let mut input: RAWINPUT = std::mem::zeroed();
    let mut size = size_of::<RAWINPUT>() as u32;
    let read = GetRawInputData(
        handle,
        RID_INPUT,
        &mut input as *mut _ as *mut _,
        &mut size,
        size_of::<RAWINPUTHEADER>() as u32,
    );
    if read == u32::MAX || input.header.dwType != RIM_TYPEKEYBOARD {
        return None;
    }
    let keyboard = &input.data.keyboard;
    let ours = keyboard.ExtraInformation == crate::talk::OURS;
    (!ours).then(|| decode(keyboard)).flatten()
}

fn decode(keyboard: &RAWKEYBOARD) -> Option<(Key, bool)> {
    // Part of a longer sequence, such as the second half of Pause.
    const FAKE: u16 = 0xFF;
    if keyboard.VKey == FAKE {
        return None;
    }
    let flags = keyboard.Flags as u32;
    let prefix = match flags {
        f if f & RI_KEY_E0 != 0 => 0xE000,
        f if f & RI_KEY_E1 != 0 => 0xE100,
        _ => 0,
    };
    let scan = match keyboard.MakeCode {
        // Programs may press a key by its meaning only.
        0 => unsafe { MapVirtualKeyW(keyboard.VKey as u32, MAPVK_VK_TO_VSC_EX) as u16 },
        code => prefix | code & 0x7F,
    };
    let key = Key::from_scan(scan)?;
    Some((key, flags & RI_KEY_BREAK == 0))
}

fn is_down(virtual_key: u16) -> bool {
    unsafe { GetAsyncKeyState(virtual_key as i32) < 0 }
}

fn mouse_code(key: Key) -> u16 {
    match key.name() {
        "MouseMiddle" => VK_MBUTTON,
        "Mouse4" => VK_XBUTTON1,
        _ => VK_XBUTTON2,
    }
}

fn system_modifiers() -> Mods {
    [
        (VK_CONTROL, Mods::CTRL),
        (VK_MENU, Mods::ALT),
        (VK_SHIFT, Mods::SHIFT),
        (VK_LWIN, Mods::META),
        (VK_RWIN, Mods::META),
    ]
    .into_iter()
    .filter(|(code, _)| is_down(*code))
    .fold(Mods::default(), |all, (_, mods)| all.with(mods))
}

#[derive(Debug, PartialEq)]
enum Change {
    Down(Key),
    Up(Key),
}

/// Which keys are down, according to the hardware.
#[derive(Default)]
struct Keyboard {
    down: HashMap<Key, Instant>,
}

impl Keyboard {
    /// `None` for auto-repeat.
    fn update(&mut self, key: Key, down: bool, now: Instant) -> Option<Change> {
        if !down {
            self.down.remove(&key);
            return Some(Change::Up(key));
        }
        let before = self.down.insert(key, now);
        let repeated = before.is_some_and(|before| now.duration_since(before) < REPEAT);
        (!repeated).then_some(Change::Down(key))
    }

    /// Modifiers held together with `key`. The system must agree, because a release can get lost;
    /// the hardware must too, because we may be holding a modifier down for push-to-talk.
    fn modifiers(&self, key: Key, system: Mods) -> Mods {
        // With Num Lock on, Windows pretends Shift is released around the keys of the number pad.
        let unreliable = if key.name().starts_with("Numpad") {
            Mods::SHIFT
        } else {
            Mods::default()
        };
        self.down
            .keys()
            .fold(Mods::default(), |all, key| all.with(key.modifier()))
            .both(system.with(unreliable))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(make: u16, flags: u32, vkey: u16) -> RAWKEYBOARD {
        RAWKEYBOARD {
            MakeCode: make,
            Flags: flags as u16,
            Reserved: 0,
            VKey: vkey,
            Message: 0,
            ExtraInformation: 0,
        }
    }

    fn key(name: &str) -> Key {
        Key::named(name).unwrap()
    }

    #[test]
    fn decodes_scan_codes() {
        assert_eq!(decode(&raw(0x1E, 0, 0x41)), Some((key("KeyA"), true)));
        let released = raw(0x1C, RI_KEY_E0 | RI_KEY_BREAK, 0x0D);
        assert_eq!(decode(&released), Some((key("NumpadEnter"), false)));
        assert_eq!(
            decode(&raw(0x1D, RI_KEY_E1, 0x13)),
            Some((key("Pause"), true))
        );
        assert_eq!(decode(&raw(0x45, 0, 0xFF)), None);
        assert_eq!(decode(&raw(0x45, 0, 0x90)), Some((key("NumLock"), true)));
    }

    #[test]
    fn repeats_are_ignored_but_lost_releases_forgiven() {
        let mut keyboard = Keyboard::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let a = key("KeyA");
        assert_eq!(keyboard.update(a, true, at(0)), Some(Change::Down(a)));
        assert_eq!(keyboard.update(a, true, at(500)), None);
        assert_eq!(keyboard.update(a, true, at(530)), None);
        assert_eq!(keyboard.update(a, true, at(5000)), Some(Change::Down(a)));
        assert_eq!(keyboard.update(a, false, at(5010)), Some(Change::Up(a)));
        assert_eq!(keyboard.update(a, true, at(5020)), Some(Change::Down(a)));
    }

    #[test]
    fn modifiers_need_hardware_and_system_to_agree() {
        let mut keyboard = Keyboard::default();
        let now = Instant::now();
        keyboard.update(key("ShiftLeft"), true, now);
        let (a, one) = (key("KeyA"), key("Numpad1"));
        assert_eq!(keyboard.modifiers(a, Mods::SHIFT), Mods::SHIFT);
        assert_eq!(keyboard.modifiers(a, Mods::default()), Mods::default());
        assert_eq!(keyboard.modifiers(one, Mods::default()), Mods::SHIFT);
        assert_eq!(
            keyboard.modifiers(a, Mods::SHIFT.with(Mods::CTRL)),
            Mods::SHIFT
        );
    }
}
