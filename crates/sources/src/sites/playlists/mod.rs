//! Streaming services that only publish track lists. Their tracks carry no audio; the app finds
//! it with `Sources::match_track`.

mod apple;
mod deezer;
mod spotify;
mod tidal;

pub(super) use apple::AppleMusic;
pub(super) use deezer::Deezer;
pub(super) use spotify::Spotify;
pub(super) use tidal::Tidal;

use reqwest::Url;

use super::path_parts;

/// Finds `/<kind>/<id>` anywhere in the path: services put countries and languages before it.
fn kind_and_id<'a>(url: &'a Url, kinds: &[&'static str]) -> Option<(&'static str, &'a str)> {
    let parts = path_parts(url);
    parts.windows(2).find_map(|pair| {
        let kind = kinds.iter().find(|kind| **kind == pair[0])?;
        let id = pair[1];
        let is_plain = id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
        is_plain.then_some((*kind, id))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_ids_behind_languages() {
        let url = Url::parse("https://open.spotify.com/intl-es/track/4uLU6h?si=1").unwrap();
        assert_eq!(
            kind_and_id(&url, &["album", "track"]),
            Some(("track", "4uLU6h"))
        );
        assert_eq!(kind_and_id(&url, &["album"]), None);
        let odd = Url::parse("https://open.spotify.com/track/a%2F..").unwrap();
        assert_eq!(kind_and_id(&odd, &["track"]), None);
    }
}
