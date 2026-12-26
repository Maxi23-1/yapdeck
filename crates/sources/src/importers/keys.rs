//! Names for Windows virtual key codes, which both Soundpad and Soundux store.

/// `Ctrl+Num1` from separate modifiers and key. `None` for keys without a steady name.
pub(super) fn combination(modifiers: &[&str], key: u32) -> Option<String> {
    let mut parts = modifiers.to_vec();
    let name = key_name(key)?;
    parts.push(&name);
    Some(parts.join("+"))
}

/// `Ctrl`, `Alt`, `Shift` or `Win` if the key is one of them, left or right.
pub(super) fn modifier_name(key: u32) -> Option<&'static str> {
    Some(match key {
        0x11 | 0xA2 | 0xA3 => "Ctrl",
        0x12 | 0xA4 | 0xA5 => "Alt",
        0x10 | 0xA0 | 0xA1 => "Shift",
        0x5B | 0x5C => "Win",
        _ => return None,
    })
}

/// Punctuation keys are left out: which character they type depends on the keyboard layout.
fn key_name(key: u32) -> Option<String> {
    let name = match key {
        0x30..=0x39 | 0x41..=0x5A => return char::from_u32(key).map(String::from),
        0x60..=0x69 => return Some(format!("Num{}", key - 0x60)),
        0x70..=0x87 => return Some(format!("F{}", key - 0x6F)),
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x13 => "Pause",
        0x14 => "CapsLock",
        0x1B => "Escape",
        0x20 => "Space",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2C => "PrintScreen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x6A => "NumMultiply",
        0x6B => "NumAdd",
        0x6D => "NumSubtract",
        0x6E => "NumDecimal",
        0x6F => "NumDivide",
        0x90 => "NumLock",
        0x91 => "ScrollLock",
        _ => return None,
    };
    Some(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keys() {
        assert_eq!(combination(&["Ctrl"], 0x61).as_deref(), Some("Ctrl+Num1"));
        assert_eq!(combination(&[], 0x41).as_deref(), Some("A"));
        assert_eq!(
            combination(&["Ctrl", "Shift"], 0x87).as_deref(),
            Some("Ctrl+Shift+F24")
        );
        assert_eq!(combination(&["Alt"], 0xBA), None);
        assert_eq!(modifier_name(0xA3), Some("Ctrl"));
    }
}
