use reqwest::Url;

use super::super::{host_is, with_query, Context, Counter, LinkReader, Task};
use super::kind_and_id;
use crate::text::{between, parse_clock, plain};
use crate::{ImportTrack, LinkImport, SourceError};

const NAME: &str = "TIDAL";
const KINDS: [&str; 3] = ["playlist", "album", "track"];
/// The embedded player never lists more.
const EMBED_LIMIT: usize = 100;

pub(in super::super) struct Tidal;

impl LinkReader for Tidal {
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "tidal.com") && kind_and_id(url, &KINDS).is_some()
    }

    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport> {
        Box::pin(async move {
            let (kind, id) = kind_and_id(url, &KINDS).ok_or(SourceError::NotFound)?;
            let page = with_query(&format!("https://embed.tidal.com/{kind}s/{id}"), &[]);
            let import = parse_page(&ctx.http.text(&page).await?, kind == "track")?;
            found(import.tracks.len());
            Ok(import)
        })
    }
}

fn parse_page(html: &str, is_track: bool) -> Result<LinkImport, SourceError> {
    let changed = || SourceError::Changed(NAME.into());
    let heading = html.split("<h1").nth(1).ok_or_else(changed)?;
    let title = plain(between(heading, ">", "</h1>").ok_or_else(changed)?);
    let cover = html
        .find("https://resources.tidal.com/images/")
        .and_then(|start| html[start..].split(['"', ' ', '\'', '>', ')']).next())
        .map(|url| url.replace("/80x80.", "/320x320."));

    // Albums name their artist here once; playlists have no such link before their tracks.
    let top = html.split("<list-item ").next().unwrap_or(html);
    let artist = top.split("https://tidal.com/artist/").nth(1);
    let artist = artist.and_then(|link| between(link, ">", "<")).map(plain);

    if is_track {
        let track = ImportTrack {
            title,
            artist,
            duration: None,
            thumbnail: cover,
            hit: None,
        };
        return Ok(LinkImport::single(NAME, track));
    }
    let tracks: Vec<_> = html
        .split("<list-item ")
        .skip(1)
        .filter_map(|item| {
            let slot = |name: &str| {
                let start = item.find(&format!("slot=\"{name}\""))?;
                let rest = &item[start..];
                let end = rest.find("</span>").or_else(|| rest.find("</time>"))?;
                Some(plain(rest[..end].split_once('>')?.1)).filter(|text| !text.is_empty())
            };
            let duration = between(item, "<time slot=\"duration\">", "<");
            Some(ImportTrack {
                title: slot("title")?,
                artist: slot("artist").or_else(|| artist.clone()),
                duration: duration.and_then(parse_clock),
                thumbnail: None,
                hit: None,
            })
        })
        .collect();
    if tracks.is_empty() {
        return Err(changed());
    }
    Ok(LinkImport {
        truncated: tracks.len() >= EMBED_LIMIT,
        thumbnail: cover,
        ..LinkImport::playlist(NAME, title, tracks)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lists() {
        let html = r#"<h1 class="media-album" title="x"><a href="y">Pop &amp; Hits</a></h1>
            <list-item product-id="1"><span slot="index">1</span>
              <span slot="title">Song</span>
              <span slot="artist"><a href="https://tidal.com/artist/1">A</a>, <a href="z">B</a></span>
              <time slot="duration">3:29</time></list-item>
            <list-item product-id="2"><span slot="title">Other</span></list-item>"#;
        let import = parse_page(html, false).unwrap();
        assert_eq!(import.title, "Pop & Hits");
        assert_eq!(import.tracks.len(), 2);
        assert_eq!(import.tracks[0].artist.as_deref(), Some("A, B"));
        assert_eq!(import.tracks[0].duration, Some(209.0));
        assert_eq!(import.tracks[1].artist, None);
    }

    #[test]
    fn album_tracks_inherit_the_artist() {
        let html = r#"<h1>Album</h1><a href="https://tidal.com/artist/1">Band</a>
            <list-item product-id="1"><span slot="title">Song</span></list-item>"#;
        let import = parse_page(html, false).unwrap();
        assert_eq!(import.tracks[0].artist.as_deref(), Some("Band"));
    }

    #[test]
    fn parses_a_track() {
        let html = r#"<h1 class="media-title">Song</h1>
            <h2><a href="https://tidal.com/artist/1" target="_blank">A</a></h2>"#;
        let import = parse_page(html, true).unwrap();
        assert_eq!(import.title, "Song");
        assert_eq!(import.tracks[0].artist.as_deref(), Some("A"));
    }
}
