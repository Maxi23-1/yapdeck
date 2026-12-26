use reqwest::Url;
use serde_json::Value;

use super::super::{
    host_is, list_at, number_at, path_parts, seconds_from_ms, text_at, Context, Counter,
    LinkReader, Task,
};
use crate::text::between;
use crate::{ImportTrack, LinkImport, SourceError};

const NAME: &str = "Apple Music";

pub(in super::super) struct AppleMusic;

impl LinkReader for AppleMusic {
    fn accepts(&self, url: &Url) -> bool {
        let known = ["playlist", "album", "song"];
        let parts = path_parts(url);
        host_is(url, "music.apple.com") && parts.iter().any(|part| known.contains(part))
    }

    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport> {
        Box::pin(async move {
            // An album link with ?i= points at one of its songs.
            let song = url.query_pairs().find(|(key, _)| key == "i");
            let song = song.map(|(_, id)| id.into_owned());
            let import = parse_page(&ctx.http.text(url).await?, song.as_deref())?;
            found(import.tracks.len());
            Ok(import)
        })
    }
}

fn parse_page(html: &str, song: Option<&str>) -> Result<LinkImport, SourceError> {
    let changed = || SourceError::Changed(NAME.into());
    let script = html.split("id=\"serialized-server-data\"").nth(1);
    let data = script.and_then(|script| between(script, ">", "</script>"));
    let data: Value = serde_json::from_str(data.ok_or_else(changed)?).map_err(|_| changed())?;
    // The page used to be the first element of a list; now that list has a name.
    let page = data
        .pointer("/data/0/data")
        .or_else(|| data.pointer("/0/data"));
    let sections = list_at(page.ok_or_else(changed)?, "/sections");
    let header = sections
        .first()
        .and_then(|section| section.pointer("/items/0"));
    let header = header.ok_or_else(changed)?;
    let title = text_at(header, "/title").ok_or_else(changed)?;
    let cover = artwork(header);
    let owner = text_at(header, "/artists").or_else(|| text_at(header, "/subtitleLinks/0/title"));

    let list = sections
        .iter()
        .find(|section| section["itemKind"] == "trackLockup");
    let Some(list) = list else {
        let track = ImportTrack {
            title,
            artist: owner,
            duration: None,
            thumbnail: cover,
            hit: None,
        };
        return Ok(LinkImport::single(NAME, track));
    };
    let parse = |track: &Value| {
        let artist = text_at(track, "/artistName")
            .or_else(|| text_at(track, "/subtitleLinks/0/title"))
            .or_else(|| owner.clone());
        Some(ImportTrack {
            title: text_at(track, "/title")?,
            artist,
            duration: number_at(track, "/duration").map(seconds_from_ms),
            thumbnail: artwork(track).or_else(|| cover.clone()),
            hit: None,
        })
    };
    let items = list_at(list, "/items");
    if let Some(song) = song {
        let id = "/contentDescriptor/identifiers/storeAdamID";
        let track = items
            .iter()
            .find(|track| text_at(track, id).as_deref() == Some(song));
        let track = track.and_then(parse).ok_or(SourceError::NotFound)?;
        return Ok(LinkImport::single(NAME, track));
    }
    let tracks: Vec<_> = items.iter().filter_map(parse).collect();
    let total = number_at(header, "/trackCount").unwrap_or(0.0) as usize;
    Ok(LinkImport {
        truncated: total > items.len(),
        thumbnail: cover.clone(),
        ..LinkImport::playlist(NAME, title, tracks)
    })
}

/// Artwork addresses are templates.
fn artwork(item: &Value) -> Option<String> {
    let template = text_at(item, "/artwork/dictionary/url")?;
    Some(
        template
            .replace("{w}x{h}", "300x300")
            .replace("{f}", "jpg")
            .replace("{c}", "bb"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(sections: Value) -> String {
        let data = json!({ "data": [{ "data": { "sections": sections } }] });
        format!(r#"<script type="application/json" id="serialized-server-data">{data}</script>"#)
    }

    fn album() -> String {
        page(json!([
            { "itemKind": "containerDetailHeaderLockup", "items": [{
                "title": "Album", "subtitleLinks": [{ "title": "Band" }], "trackCount": 3,
                "artwork": { "dictionary": { "url": "https://img.example/{w}x{h}bb.{f}" } }
            }] },
            { "itemKind": "trackLockup", "items": [
                { "title": "One", "duration": 1500,
                  "contentDescriptor": { "identifiers": { "storeAdamID": "11" } } },
                { "title": "Two", "artistName": "Guest",
                  "contentDescriptor": { "identifiers": { "storeAdamID": "12" } } }
            ] }
        ]))
    }

    #[test]
    fn parses_albums() {
        let import = parse_page(&album(), None).unwrap();
        assert_eq!(import.title, "Album");
        assert!(import.truncated);
        assert_eq!(import.tracks[0].artist.as_deref(), Some("Band"));
        assert_eq!(import.tracks[0].duration, Some(1.5));
        assert_eq!(import.tracks[1].artist.as_deref(), Some("Guest"));
        assert_eq!(
            import.thumbnail.as_deref(),
            Some("https://img.example/300x300bb.jpg")
        );
    }

    #[test]
    fn picks_the_linked_song() {
        let import = parse_page(&album(), Some("12")).unwrap();
        assert_eq!(import.tracks.len(), 1);
        assert_eq!(import.title, "Two");
        assert_eq!(parse_page(&album(), Some("99")), Err(SourceError::NotFound));
    }

    #[test]
    fn parses_song_pages() {
        let song = page(json!([{ "itemKind": "songDetailHeader", "items": [
            { "title": "One", "artists": "Band" }] }]));
        let import = parse_page(&song, None).unwrap();
        assert_eq!(import.tracks[0].artist.as_deref(), Some("Band"));
    }
}
