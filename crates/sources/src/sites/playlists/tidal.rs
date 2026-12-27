//! Links, Tidal's top songs and search. Tidal describes its songs to anyone but only lets members
//! search. So Deezer, whose search is open, says which recordings fit, and Tidal is asked for each
//! of them by its ISRC, the code that a recording has everywhere. What Tidal lacks is left out.

use std::collections::HashSet;

use futures_util::{stream, StreamExt, TryStreamExt};
use reqwest::Url;
use serde_json::Value;

use super::super::{
    host_is, list_at, number_at, text_at, with_query, Audio, Context, Counter, LinkReader, Site,
    Task,
};
use super::{as_hit, deezer, join_names, kind_and_id, song_elsewhere};
use crate::text::{between, parse_clock, plain};
use crate::{ImportTrack, LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "TIDAL";
const KINDS: [&str; 3] = ["playlist", "album", "track"];
/// The embedded player never lists more.
const EMBED_LIMIT: usize = 100;
const API: &str = "https://api.tidal.com/v1";
/// Names Tidal's web player to its service when nobody is signed in. Not a secret.
const PLAYER_ID: &str = "txNoH4kkV41MfH25";
/// The service wants to know which country's catalogue to look in.
const COUNTRY: &str = "US";
/// Small, because each result is a request of its own.
const RESULTS: usize = 20;
const LOOKUPS_AT_ONCE: usize = 6;
const ISRC_CHARS: usize = 12;

pub(in super::super) struct Tidal;

impl Site for Tidal {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::Tidal,
            name: "Tidal",
            has_trending: true,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(search_songs(ctx, query, page))
    }

    fn trending<'a>(&'a self, ctx: &'a Context, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            // There are only a few, so they fit on one page.
            if page > 1 {
                return Ok(SearchPage::default());
            }
            let top = ask(ctx, "featured/top/tracks", &[("limit", "50")]).await?;
            let hits = list_at(&top, "/items").iter().filter_map(parse_hit);
            let hits: Vec<_> = hits.collect();
            if hits.is_empty() {
                return Err(SourceError::Changed(NAME.into()));
            }
            Ok(SearchPage { hits, next: None })
        })
    }

    fn locate<'a>(&'a self, ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(song_elsewhere(ctx, hit))
    }
}

async fn search_songs(ctx: &Context, query: &str, page: u32) -> Result<SearchPage, SourceError> {
    let (songs, next) = deezer::load_songs(ctx, "search", Some(query), page, RESULTS).await?;
    let codes = codes_of(&songs);
    if codes.is_empty() && !songs.is_empty() {
        return Err(SourceError::Changed(NAME.into()));
    }
    let lookups: Vec<_> = codes.iter().map(|code| recording(ctx, code)).collect();
    let found: Vec<Option<SoundHit>> = stream::iter(lookups)
        .buffered(LOOKUPS_AT_ONCE)
        .try_collect()
        .await?;
    let hits = found.into_iter().flatten().collect();
    Ok(SearchPage { hits, next })
}

/// The ISRC of each song, once.
fn codes_of(songs: &[Value]) -> Vec<&str> {
    let mut seen = HashSet::new();
    let codes = songs.iter().filter_map(|song| song["isrc"].as_str());
    codes
        .filter(|code| {
            code.len() == ISRC_CHARS && code.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
        .filter(|code| seen.insert(*code))
        .collect()
}

/// `None` when Tidal does not have it.
async fn recording(ctx: &Context, code: &str) -> Result<Option<SoundHit>, SourceError> {
    let found = ask(ctx, "tracks", &[("isrc", code), ("limit", "1")]).await?;
    Ok(list_at(&found, "/items").first().and_then(parse_hit))
}

async fn ask(ctx: &Context, path: &str, query: &[(&str, &str)]) -> Result<Value, SourceError> {
    let mut url = with_query(&format!("{API}/{path}"), query);
    url.query_pairs_mut().append_pair("countryCode", COUNTRY);
    ctx.http.json_as(&url, ("x-tidal-token", PLAYER_ID)).await
}

fn parse_hit(song: &Value) -> Option<SoundHit> {
    let id = song["id"].as_u64()?.to_string();
    let title = text_at(song, "/title")?;
    let cover = text_at(song, "/album/cover").map(|cover| cover.replace('-', "/"));
    let track = ImportTrack {
        // "Remastered", "Live"
        title: match text_at(song, "/version") {
            Some(version) if !title.contains(&version) => format!("{title} ({version})"),
            _ => title,
        },
        artist: join_names(list_at(song, "/artists"), "/name"),
        duration: number_at(song, "/duration").map(|seconds| seconds as f32),
        thumbnail: cover
            .map(|cover| format!("https://resources.tidal.com/images/{cover}/320x320.jpg")),
        hit: None,
    };
    let page = format!("https://tidal.com/track/{id}");
    Some(as_hit(SourceId::Tidal, id, page, track))
}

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
    use serde_json::json;

    #[test]
    fn parses_songs() {
        let song = json!({
            "id": 41010, "title": "The Way It Is", "version": "Remastered", "duration": 298,
            "url": "http://www.tidal.com/track/41010", "isrc": "USRC10301338",
            "artists": [{ "id": 4306, "name": "Bruce Hornsby" }, { "name": "The Range" }],
            "album": { "id": 41009, "cover": "8442f93d-8184-41ff-be6e-c137449ab6b3" }
        });
        let hit = parse_hit(&song).unwrap();
        assert_eq!((hit.source, hit.id.as_str()), (SourceId::Tidal, "41010"));
        assert_eq!(hit.title, "The Way It Is (Remastered)");
        assert_eq!(hit.author.as_deref(), Some("Bruce Hornsby, The Range"));
        assert_eq!(hit.duration, Some(298.0));
        assert_eq!(hit.page_url, "https://tidal.com/track/41010");
        let cover = "https://resources.tidal.com/images\
                     /8442f93d/8184/41ff/be6e/c137449ab6b3/320x320.jpg";
        assert_eq!(hit.thumbnail.as_deref(), Some(cover));

        let plain = json!({ "id": 7, "title": "Song", "version": null });
        assert_eq!(parse_hit(&plain).unwrap().title, "Song");
        assert_eq!(parse_hit(&json!({ "id": 7 })), None);
    }

    #[test]
    fn asks_for_each_recording_once() {
        let songs = [
            json!({ "isrc": "GBDUW0000053" }),
            json!({ "isrc": "USRC10301338" }),
            json!({ "isrc": "GBDUW0000053" }),
            json!({ "isrc": "not a code" }),
            json!({ "title": "none" }),
        ];
        assert_eq!(codes_of(&songs), ["GBDUW0000053", "USRC10301338"]);
    }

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
