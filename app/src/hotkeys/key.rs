//! Keys and combinations, named after `KeyboardEvent.code` so they do not depend on the layout.

use std::fmt;

/// A physical key or mouse button: an index into [`KEYS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(u8);

/// Not scan codes: the mouse has none.
const MOUSE: u16 = 0xFF00;

/// Name and PC scan code (set 1). Extended keys carry the prefix 0xE0, Pause the prefix 0xE1.
#[rustfmt::skip]
const KEYS: &[(&str, u16)] = &[
    ("Escape", 0x01), ("Digit1", 0x02), ("Digit2", 0x03), ("Digit3", 0x04), ("Digit4", 0x05),
    ("Digit5", 0x06), ("Digit6", 0x07), ("Digit7", 0x08), ("Digit8", 0x09), ("Digit9", 0x0A),
    ("Digit0", 0x0B), ("Minus", 0x0C), ("Equal", 0x0D), ("Backspace", 0x0E), ("Tab", 0x0F),
    ("KeyQ", 0x10), ("KeyW", 0x11), ("KeyE", 0x12), ("KeyR", 0x13), ("KeyT", 0x14),
    ("KeyY", 0x15), ("KeyU", 0x16), ("KeyI", 0x17), ("KeyO", 0x18), ("KeyP", 0x19),
    ("BracketLeft", 0x1A), ("BracketRight", 0x1B), ("Enter", 0x1C), ("ControlLeft", 0x1D),
    ("KeyA", 0x1E), ("KeyS", 0x1F), ("KeyD", 0x20), ("KeyF", 0x21), ("KeyG", 0x22),
    ("KeyH", 0x23), ("KeyJ", 0x24), ("KeyK", 0x25), ("KeyL", 0x26), ("Semicolon", 0x27),
    ("Quote", 0x28), ("Backquote", 0x29), ("ShiftLeft", 0x2A), ("Backslash", 0x2B),
    ("KeyZ", 0x2C), ("KeyX", 0x2D), ("KeyC", 0x2E), ("KeyV", 0x2F), ("KeyB", 0x30),
    ("KeyN", 0x31), ("KeyM", 0x32), ("Comma", 0x33), ("Period", 0x34), ("Slash", 0x35),
    ("ShiftRight", 0x36), ("NumpadMultiply", 0x37), ("AltLeft", 0x38), ("Space", 0x39),
    ("CapsLock", 0x3A), ("F1", 0x3B), ("F2", 0x3C), ("F3", 0x3D), ("F4", 0x3E), ("F5", 0x3F),
    ("F6", 0x40), ("F7", 0x41), ("F8", 0x42), ("F9", 0x43), ("F10", 0x44), ("NumLock", 0x45),
    ("ScrollLock", 0x46), ("Numpad7", 0x47), ("Numpad8", 0x48), ("Numpad9", 0x49),
    ("NumpadSubtract", 0x4A), ("Numpad4", 0x4B), ("Numpad5", 0x4C), ("Numpad6", 0x4D),
    ("NumpadAdd", 0x4E), ("Numpad1", 0x4F), ("Numpad2", 0x50), ("Numpad3", 0x51),
    ("Numpad0", 0x52), ("NumpadDecimal", 0x53), ("IntlBackslash", 0x56), ("F11", 0x57),
    ("F12", 0x58), ("NumpadEqual", 0x59), ("F13", 0x64), ("F14", 0x65), ("F15", 0x66),
    ("F16", 0x67), ("F17", 0x68), ("F18", 0x69), ("F19", 0x6A), ("F20", 0x6B), ("F21", 0x6C),
    ("F22", 0x6D), ("F23", 0x6E), ("KanaMode", 0x70), ("IntlRo", 0x73), ("F24", 0x76),
    ("Convert", 0x79), ("NonConvert", 0x7B), ("IntlYen", 0x7D), ("NumpadComma", 0x7E),
    ("MediaTrackPrevious", 0xE010), ("MediaTrackNext", 0xE019), ("NumpadEnter", 0xE01C),
    ("ControlRight", 0xE01D), ("AudioVolumeMute", 0xE020), ("LaunchApp2", 0xE021),
    ("MediaPlayPause", 0xE022), ("MediaStop", 0xE024), ("AudioVolumeDown", 0xE02E),
    ("AudioVolumeUp", 0xE030), ("BrowserHome", 0xE032), ("NumpadDivide", 0xE035),
    ("PrintScreen", 0xE037), ("AltRight", 0xE038), ("Home", 0xE047), ("ArrowUp", 0xE048),
    ("PageUp", 0xE049), ("ArrowLeft", 0xE04B), ("ArrowRight", 0xE04D), ("End", 0xE04F),
    ("ArrowDown", 0xE050), ("PageDown", 0xE051), ("Insert", 0xE052), ("Delete", 0xE053),
    ("MetaLeft", 0xE05B), ("MetaRight", 0xE05C), ("ContextMenu", 0xE05D),
    ("BrowserSearch", 0xE065), ("BrowserFavorites", 0xE066), ("BrowserRefresh", 0xE067),
    ("BrowserStop", 0xE068), ("BrowserForward", 0xE069), ("BrowserBack", 0xE06A),
    ("LaunchApp1", 0xE06B), ("LaunchMail", 0xE06C), ("MediaSelect", 0xE06D),
    ("Pause", 0xE11D),
    ("MouseMiddle", MOUSE), ("Mouse4", MOUSE + 1), ("Mouse5", MOUSE + 2),
];

impl Key {
    pub fn named(name: &str) -> Option<Self> {
        let at = KEYS.iter().position(|(known, _)| *known == name)?;
        Some(Self(at as u8))
    }

    #[cfg(any(windows, test))]
    pub fn from_scan(scan: u16) -> Option<Self> {
        let at = KEYS.iter().position(|(_, known)| *known == scan)?;
        Some(Self(at as u8))
    }

    #[cfg(any(windows, test))]
    pub fn from_index(index: u8) -> Option<Self> {
        ((index as usize) < KEYS.len()).then_some(Self(index))
    }

    #[cfg(any(windows, test))]
    pub fn index(self) -> u8 {
        self.0
    }

    pub fn name(self) -> &'static str {
        KEYS[self.0 as usize].0
    }

    pub fn scan(self) -> u16 {
        KEYS[self.0 as usize].1
    }

    pub fn is_mouse(self) -> bool {
        self.scan() >= MOUSE
    }

    /// The modifier this key acts as while it is held.
    #[cfg(any(windows, test))]
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn modifier(self) -> Mods {
        match self.name() {
            "ControlLeft" | "ControlRight" => Mods::CTRL,
            "AltLeft" | "AltRight" => Mods::ALT,
            "ShiftLeft" | "ShiftRight" => Mods::SHIFT,
            "MetaLeft" | "MetaRight" => Mods::META,
            _ => Mods::default(),
        }
    }
}

/// A set of modifier keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods(u8);

impl Mods {
    pub const CTRL: Self = Self(1);
    pub const ALT: Self = Self(2);
    pub const SHIFT: Self = Self(4);
    pub const META: Self = Self(8);
    const NAMES: [(&str, Self); 4] = [
        ("Ctrl", Self::CTRL),
        ("Alt", Self::ALT),
        ("Shift", Self::SHIFT),
        ("Meta", Self::META),
    ];

    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[cfg(any(windows, test))]
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn both(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    fn named(name: &str) -> Option<Self> {
        let known = Self::NAMES.iter().find(|(known, _)| *known == name);
        known.map(|(_, mods)| *mods).or(match name {
            "Win" | "Super" | "Cmd" => Some(Self::META),
            _ => None,
        })
    }
}

/// Something that can be bound, such as `Ctrl+Shift+KeyA`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Combo {
    pub mods: Mods,
    pub key: Key,
}

impl Combo {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('+').rev();
        let key = Key::named(parts.next()?)?;
        let mods = parts.try_fold(Mods::default(), |all, name| {
            Some(all.with(Mods::named(name)?))
        })?;
        Some(Self { mods, key })
    }

    /// Reads the names other soundboards' libraries are imported with, such as `Ctrl+Num1`.
    pub fn from_import(text: &str) -> Option<Self> {
        let (mods, key) = text.rsplit_once('+').unwrap_or(("", text));
        let key = match key {
            "Left" | "Up" | "Right" | "Down" => format!("Arrow{key}"),
            letter if letter.len() == 1 && letter.as_bytes()[0].is_ascii_uppercase() => {
                format!("Key{letter}")
            }
            digit if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => {
                format!("Digit{digit}")
            }
            "NumLock" => key.to_owned(),
            other => match other.strip_prefix("Num") {
                Some(rest) => format!("Numpad{rest}"),
                None => other.to_owned(),
            },
        };
        if mods.is_empty() {
            Self::parse(&key)
        } else {
            Self::parse(&format!("{mods}+{key}"))
        }
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, mods) in Mods::NAMES {
            if self.mods.contains(mods) {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(self.key.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_round_trip() {
        for text in [
            "Ctrl+Shift+KeyA",
            "Numpad1",
            "F13",
            "MouseMiddle",
            "Mouse4",
            "Alt+Mouse5",
            "Ctrl+Alt+Shift+Meta+Backquote",
        ] {
            assert_eq!(Combo::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(
            Combo::parse("Shift+Ctrl+KeyA").unwrap().to_string(),
            "Ctrl+Shift+KeyA"
        );
    }

    #[test]
    fn nonsense_is_refused() {
        for text in ["", "+", "Ctrl", "Ctrl+", "Hyper+KeyA", "KeyA+Ctrl", "keya"] {
            assert_eq!(Combo::parse(text), None, "{text}");
        }
    }

    #[test]
    fn names_and_scan_codes_are_unique() {
        for (at, (name, scan)) in KEYS.iter().enumerate() {
            assert_eq!(Key::named(name).unwrap().index() as usize, at);
            assert_eq!(Key::from_scan(*scan).unwrap().index() as usize, at);
        }
        assert_eq!(Key::from_scan(0xE01C).unwrap().name(), "NumpadEnter");
        assert_eq!(Key::from_index(KEYS.len() as u8), None);
    }

    #[test]
    fn reads_imported_names() {
        let read = |text| Combo::from_import(text).map(|combo| combo.to_string());
        assert_eq!(read("Ctrl+Num1").as_deref(), Some("Ctrl+Numpad1"));
        assert_eq!(read("A").as_deref(), Some("KeyA"));
        assert_eq!(read("Shift+7").as_deref(), Some("Shift+Digit7"));
        assert_eq!(read("Win+Left").as_deref(), Some("Meta+ArrowLeft"));
        assert_eq!(read("F24").as_deref(), Some("F24"));
        assert_eq!(read("NumLock").as_deref(), Some("NumLock"));
        assert_eq!(read("NumAdd").as_deref(), Some("NumpadAdd"));
        assert_eq!(read("Wat"), None);
    }
}
