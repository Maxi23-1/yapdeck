//! Small text helpers for pages and APIs.

/// Text between two markers, starting at the first `start`.
pub(crate) fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)? + start.len()..];
    Some(&rest[..rest.find(end)?])
}

/// Decodes the HTML entities that appear in titles.
pub(crate) fn decode_entities(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        rest = &rest[start..];
        let entity = rest.find(';').filter(|end| *end <= 10);
        match entity.and_then(|end| Some((entity_char(&rest[1..end])?, end))) {
            Some((c, end)) => {
                decoded.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                decoded.push('&');
                rest = &rest[1..];
            }
        }
    }
    decoded.push_str(rest);
    decoded
}

fn entity_char(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        return char::from_u32(code.ok()?);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => return None,
    })
}

/// Text of an HTML fragment, without tags and with single spaces.
pub(crate) fn plain(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = decode_entities(&text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Seconds in `1:02:03`, `3:29` or `61.5`.
pub(crate) fn parse_clock(text: &str) -> Option<f32> {
    let mut seconds = 0.0;
    for part in text.trim().split(':') {
        let part: f32 = part.parse().ok()?;
        seconds = seconds * 60.0 + part;
    }
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
}

/// Drops a short file extension and leaves other dots alone.
pub(crate) fn without_extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && (1..=4).contains(&extension.len())
                && extension.bytes().all(|byte| byte.is_ascii_alphanumeric()) =>
        {
            stem
        }
        _ => name,
    }
}

pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes.get(index + 1..index + 3);
        let hex = hex.and_then(|hex| std::str::from_utf8(hex).ok());
        let byte = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match byte {
            Some(byte) if bytes[index] == b'%' => {
                decoded.push(byte);
                index += 3;
            }
            _ => {
                decoded.push(bytes[index]);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Lower-case words without accents or punctuation, for comparing titles.
pub(crate) fn words(text: &str) -> Vec<String> {
    let folded: String = text
        .chars()
        .filter(|c| !matches!(c, '\'' | '’' | '\u{300}'..='\u{36f}'))
        .flat_map(char::to_lowercase)
        .map(fold_accent)
        .collect();
    let words = folded.split(|c: char| !c.is_alphanumeric());
    words
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn fold_accent(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => 'i',
        'ĺ' | 'ļ' | 'ľ' | 'ł' => 'l',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ț' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_entities() {
        assert_eq!(
            decode_entities("a &amp; b&#39;s &#x41; &quot;"),
            "a & b's A \""
        );
        assert_eq!(decode_entities("R&B; & &unknown; &"), "R&B; & &unknown; &");
        assert_eq!(decode_entities("&ñandú;"), "&ñandú;");
    }

    #[test]
    fn strips_tags() {
        assert_eq!(plain("<b>One</b>\n  <i>two</i> &lt;3"), "One two <3");
    }

    #[test]
    fn reads_clocks() {
        assert_eq!(parse_clock("1:02:03"), Some(3723.0));
        assert_eq!(parse_clock("0:08"), Some(8.0));
        assert_eq!(parse_clock("61.5"), Some(61.5));
        assert_eq!(parse_clock("LIVE"), None);
        assert_eq!(parse_clock(""), None);
        assert_eq!(parse_clock("nan"), None);
    }

    #[test]
    fn drops_only_real_extensions() {
        assert_eq!(without_extension("a.b.mp3"), "a.b");
        assert_eq!(without_extension("Mr. Smith"), "Mr. Smith");
        assert_eq!(without_extension(".mp3"), ".mp3");
    }

    #[test]
    fn decodes_percent() {
        assert_eq!(percent_decode("a%20b%C3%B1%zz%"), "a bñ%zz%");
    }

    #[test]
    fn folds_words() {
        assert_eq!(
            words("Beyoncé — Don’t (Señor)"),
            ["beyonce", "dont", "senor"]
        );
        assert_eq!(words("夜に駆ける!"), ["夜に駆ける"]);
    }
}
