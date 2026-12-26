use reqwest::Url;
use serde_json::Value;

use super::super::{
    host_is, list_at, number_at, seconds_from_ms, text_at, with_query, Context, Counter,
    LinkReader, Task,
};
use super::kind_and_id;
use crate::text::between;
use crate::{ImportTrack, LinkImport, SourceError};

const NAME: &str = "Spotify";
const KINDS: [&str; 4] = ["playlist", "album", "track", "artist"];
/// The embedded player never lists more.
const EMBED_LIMIT: usize = 100;

pub(in super::super) struct Spotify;

impl LinkReader for Spotify {
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "spotify.com") || host_is(url, "spotify.link")
    }

    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport> {
        Box::pin(async move {
            let url = match kind_and_id(url, &KINDS) {
                Some(_) => url.clone(),
                None => ctx.http.open(url).await?.url().clone(),
            };
            let (kind, id) = kind_and_id(&url, &KINDS)
                .ok_or_else(|| SourceError::Unsupported("this Spotify page".into()))?;
            let page = with_query(&format!("https://open.spotify.com/embed/{kind}/{id}"), &[]);
            let import = parse_page(&ctx.http.text(&page).await?)?;
            found(import.tracks.len());
            Ok(import)
        })
    }
}

fn parse_page(html: &str) -> Result<LinkImport, SourceError> {
    let changed = || SourceError::Changed(NAME.into());
    let data = between(
        html,
        "<script id=\"__NEXT_DATA__\" type=\"application/json\">",
        "</script>",
    );
    let data: Value = serde_json::from_str(data.ok_or_else(changed)?).map_err(|_| changed())?;
    let props = &data["props"]["pageProps"];
    if props["status"].as_u64() == Some(404) {
        return Err(SourceError::NotFound);
    }
    let entity = &props["state"]["data"]["entity"];
    let title = text_at(entity, "/title").ok_or_else(changed)?;
    let cover = text_at(entity, "/coverArt/sources/0/url")
        .or_else(|| text_at(entity, "/visualIdentity/image/0/url"));

    if entity["type"] == "track" {
        let artists = list_at(entity, "/artists").iter();
        let artists: Vec<_> = artists
            .filter_map(|artist| artist["name"].as_str())
            .collect();
        let track = ImportTrack {
            title,
            artist: (!artists.is_empty()).then(|| artists.join(", ")),
            duration: number_at(entity, "/duration").map(seconds_from_ms),
            thumbnail: cover,
            hit: None,
        };
        return Ok(LinkImport::single(NAME, track));
    }
    let is_album = entity["type"] == "album";
    let tracks = list_at(entity, "/trackList").iter().filter_map(|track| {
        Some(ImportTrack {
            title: text_at(track, "/title")?,
            // Artists are joined with a comma and a non-breaking space.
            artist: text_at(track, "/subtitle").map(|artists| artists.replace('\u{a0}', " ")),
            duration: number_at(track, "/duration").map(seconds_from_ms),
            thumbnail: cover.clone().filter(|_| is_album),
            hit: None,
        })
    });
    let tracks: Vec<_> = tracks.collect();
    Ok(LinkImport {
        truncated: tracks.len() >= EMBED_LIMIT,
        thumbnail: cover.clone(),
        ..LinkImport::playlist(NAME, title, tracks)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(entity: Value) -> String {
        let data =
            json!({ "props": { "pageProps": { "state": { "data": { "entity": entity } } } } });
        format!("<script id=\"__NEXT_DATA__\" type=\"application/json\">{data}</script>")
    }

    #[test]
    fn parses_playlists_and_tracks() {
        let song = json!({ "title": "Song", "subtitle": "A,\u{a0}B", "duration": 1500 });
        let short = page(json!({ "type": "playlist", "title": "List", "trackList": [song] }));
        let import = parse_page(&short).unwrap();
        assert_eq!(import.tracks[0].artist.as_deref(), Some("A, B"));
        assert_eq!(import.tracks[0].duration, Some(1.5));
        assert!(!import.truncated);

        let full = page(json!({ "type": "playlist", "title": "L", "trackList": vec![song; 100] }));
        assert!(parse_page(&full).unwrap().truncated);

        let track = page(json!({
            "type": "track", "title": "Song", "duration": 2000,
            "artists": [{ "name": "A" }, { "name": "B" }]
        }));
        assert_eq!(
            parse_page(&track).unwrap().tracks[0].artist.as_deref(),
            Some("A, B")
        );
    }

    #[test]
    fn reports_missing_pages_and_new_layouts() {
        let missing = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"status":404}}}</script>"#;
        assert_eq!(parse_page(missing), Err(SourceError::NotFound));
        assert_eq!(parse_page("<html>"), Err(SourceError::Changed(NAME.into())));
    }
}
