const MAX_CHARS: usize = 80;
/// Linux limits names to 255 bytes, and some letters take four.
const MAX_BYTES: usize = 200;

/// Turns a title into a file name, without extension, that Windows, macOS and Linux all accept.
pub(crate) fn safe_stem(title: &str) -> String {
    let mut stem = String::new();
    for c in title.chars().filter(|c| !is_invisible(*c)) {
        let c = match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() || c.is_whitespace() => ' ',
            c => c,
        };
        if c == ' ' && (stem.is_empty() || stem.ends_with(' ')) {
            continue;
        }
        if stem.chars().count() >= MAX_CHARS || stem.len() + c.len_utf8() > MAX_BYTES {
            break;
        }
        stem.push(c);
    }
    // Windows drops trailing dots and spaces; a leading dot hides the file elsewhere.
    let stem = stem.trim_matches([' ', '.']);
    if stem.is_empty() {
        "sound".to_owned()
    } else if is_reserved(stem) {
        format!("{stem}_")
    } else {
        stem.to_owned()
    }
}

/// Zero-width and text-direction characters, which can disguise a name.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// Device names are special on Windows even with an extension.
fn is_reserved(stem: &str) -> bool {
    let base = stem.split('.').next().unwrap_or_default().trim_end();
    let base = base.to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let digit = base.strip_prefix("COM").or(base.strip_prefix("LPT"));
    digit.is_some_and(|digit| {
        let mut chars = digit.chars();
        matches!(chars.next(), Some('0'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_what_file_systems_refuse() {
        assert_eq!(safe_stem("../../etc/passwd"), "etc passwd");
        assert_eq!(safe_stem("..\\..\\x"), "x");
        assert_eq!(safe_stem("a: b? <c>|\"d\"*"), "a b c d");
        assert_eq!(safe_stem("line\nbreak\ttab\0"), "line break tab");
        assert_eq!(safe_stem("dots... "), "dots");
        assert_eq!(safe_stem(".hidden"), "hidden");
        assert_eq!(safe_stem("abc\u{202E}3pm.exe"), "abc3pm.exe");
    }

    #[test]
    fn never_empty_or_reserved() {
        assert_eq!(safe_stem(""), "sound");
        assert_eq!(safe_stem("???"), "sound");
        assert_eq!(safe_stem(".."), "sound");
        assert_eq!(safe_stem("con"), "con_");
        assert_eq!(safe_stem("NUL.txt"), "NUL.txt_");
        assert_eq!(safe_stem("com1"), "com1_");
        assert_eq!(safe_stem("COM¹"), "COM¹_");
        assert_eq!(safe_stem("concert"), "concert");
        assert_eq!(safe_stem("com12"), "com12");
    }

    #[test]
    fn keeps_other_alphabets_within_the_limit() {
        assert_eq!(safe_stem("Año nuevo — ¡olé!"), "Año nuevo — ¡olé!");
        assert_eq!(safe_stem("笑い声"), "笑い声");
        let long = safe_stem(&"😂".repeat(300));
        assert!(long.len() <= MAX_BYTES && long.chars().count() <= MAX_CHARS);
    }
}
