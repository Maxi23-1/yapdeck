//! Streaming services that only publish what their songs are called. The audio comes from YouTube:
//! that of a search result through `song_elsewhere`, that of a pasted list through
//! `Sources::match_track`.

mod apple;
mod deezer;
mod spotify;
mod tidal;

pub(super) use apple::AppleMusic;
pub(super) use deezer::Deezer;
pub(super) use spotify::{Session as SpotifySession, Spotify};
pub(super) use tidal::Tidal;

use reqwest::Url;
use serde_json::Value;

use super::{find_song, locate, path_parts, text_at, Audio, Context};
use crate::{ImportTrack, SoundHit, SourceError, SourceId};

/// The audio of the song that a hit names.
async fn song_elsewhere(ctx: &Context, hit: &SoundHit) -> Result<Audio, SourceError> {
    let track = ImportTrack {
        hit: None,
        ..hit.clone().into()
    };
    let found = find_song(ctx, &track).await?.into_iter().next();
    let found = found.ok_or(SourceError::NotFound)?;
    locate(ctx, &found.hit).await
}

/// A search result for a song without audio of its own.
fn as_hit(source: SourceId, id: String, page_url: String, track: ImportTrack) -> SoundHit {
    SoundHit {
        source,
        id,
        title: track.title,
        author: track.artist,
        duration: track.duration,
        page_url,
        audio_url: None,
        thumbnail: track.thumbnail,
        license: None,
    }
}

/// "A, B" from a list of artists whose names are at `pointer`.
fn join_names(artists: &[Value], pointer: &str) -> Option<String> {
    let names = artists.iter().filter_map(|artist| text_at(artist, pointer));
    let names: Vec<_> = names.collect();
    (!names.is_empty()).then(|| names.join(", "))
}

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
