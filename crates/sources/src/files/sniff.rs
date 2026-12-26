//! Tells containers apart by content. Servers and yt-dlp both mislabel files now and then, and
//! the player relies on the extension.

/// Extension for the start of an audio file, or `None` if the player could not open it.
pub(crate) fn extension_for(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"ID3") {
        // The tag may sit in front of formats other than MP3.
        let after_tag = id3_len(head).and_then(|len| head.get(len..));
        return Some(match after_tag.and_then(untagged) {
            Some(extension @ ("aac" | "flac")) => extension,
            _ => "mp3",
        });
    }
    untagged(head).or_else(|| late_mp3(head).then_some("mp3"))
}

fn untagged(head: &[u8]) -> Option<&'static str> {
    let at = |offset: usize, magic: &[u8]| {
        head.get(offset..offset + magic.len())
            .is_some_and(|bytes| bytes == magic)
    };
    if at(0, b"OggS") {
        // The first page holds only the codec header.
        return Some(if at(28, b"OpusHead") { "opus" } else { "ogg" });
    }
    if at(0, b"RIFF") && at(8, b"WAVE") {
        return Some("wav");
    }
    if at(0, b"fLaC") {
        return Some("flac");
    }
    if at(4, b"ftyp") {
        return Some("m4a");
    }
    if at(0, &[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some("webm");
    }
    match head {
        [0xFF, second, ..] if second & 0xF6 == 0xF0 => Some("aac"),
        _ if is_mp3_frame(head) => Some("mp3"),
        _ => None,
    }
}

fn id3_len(head: &[u8]) -> Option<usize> {
    let size = head.get(6..10)?;
    Some(
        10 + size
            .iter()
            .fold(0, |len, byte| len << 7 | usize::from(byte & 0x7F)),
    )
}

fn is_mp3_frame(bytes: &[u8]) -> bool {
    let [0xFF, b, c, ..] = *bytes else {
        return false;
    };
    let sync = b & 0xE0 == 0xE0;
    let version = b >> 3 & 3;
    let layer = b >> 1 & 3;
    let (bitrate, rate) = (c >> 4, c >> 2 & 3);
    sync && version != 1 && layer != 0 && !matches!(bitrate, 0 | 15) && rate != 3
}

/// User-uploaded MP3s sometimes start with padding or a broken tag.
fn late_mp3(head: &[u8]) -> bool {
    let is_text = head
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| matches!(byte, b'<' | b'{' | b'['));
    !is_text && (0..head.len()).any(|start| is_mp3_frame(&head[start..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_every_playable_container() {
        let mut opus = b"OggS".to_vec();
        opus.resize(28, 0);
        opus.extend_from_slice(b"OpusHead");
        let cases: [(&[u8], &str); 10] = [
            (b"\xFF\xFB\x90\x00", "mp3"),
            (
                b"ID3\x04\x00\x00\x00\x00\x00\x02\x00\x00\xFF\xFB\x90\x00",
                "mp3",
            ),
            (b"ID3\x04\x00\x00\x00\x00\x00\x00\xFF\xF1\x50\x80", "aac"),
            (b"\xFF\xF1\x50\x80", "aac"),
            (b"\x00\x00\x00\x1Cftypiso5", "m4a"),
            (b"RIFF\x24\x00\x00\x00WAVEfmt ", "wav"),
            (b"fLaC\x00\x00\x00\x22", "flac"),
            (b"OggS\x00\x02", "ogg"),
            (&opus, "opus"),
            (b"\x1A\x45\xDF\xA3\x01", "webm"),
        ];
        for (head, extension) in cases {
            assert_eq!(extension_for(head), Some(extension), "{head:?}");
        }
    }

    #[test]
    fn finds_an_mp3_behind_padding() {
        let mut head = vec![0; 300];
        head.extend_from_slice(b"\xFF\xFB\x90\x00");
        assert_eq!(extension_for(&head), Some("mp3"));
    }

    #[test]
    fn refuses_pages_and_unknown_data() {
        assert_eq!(extension_for(b"<!DOCTYPE html>\xFF\xFB\x90\x00"), None);
        assert_eq!(extension_for(b"{\"error\":1}"), None);
        assert_eq!(extension_for(b"MThd\x00\x00\x00\x06"), None);
        assert_eq!(extension_for(b""), None);
    }
}
