//! Charts, search and playlists. Its audio is encrypted, so songs are taken from elsewhere.

use reqwest::Url;
use serde_json::Value;

use super::super::{
    find_song, host_is, list_at, locate, number_at, text_at, with_query, Audio, Context, Counter,
    LinkReader, Site, Task,
};
use super::kind_and_id;
use crate::{ImportTrack, LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "Deezer";
const API: &str = "https://api.deezer.com";
const KINDS: [&str; 3] = ["playlist", "album", "track"];
const PAGE_SIZE: usize = 100;
const MAX_TRACKS: usize = 2000;
const RESULTS: usize = 40;

pub(in super::super) struct Deezer;

impl Site for Deezer {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::Deezer,
            name: NAME,
            has_trending: true,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(songs(ctx, "search", Some(query), page))
    }

    fn trending<'a>(&'a self, ctx: &'a Context, page: u32) -> Task<'a, SearchPage> {
        Box::pin(songs(ctx, "chart/0/tracks", None, page))
    }

    fn locate<'a>(&'a self, ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(async move {
            let track = ImportTrack {
                hit: None,
                ..hit.clone().into()
            };
            let found = find_song(ctx, &track).await?.into_iter().next();
            let found = found.ok_or(SourceError::NotFound)?;
            locate(ctx, &found.hit).await
        })
    }
}

async fn songs(
    ctx: &Context,
    path: &str,
    search: Option<&str>,
    page: u32,
) -> Result<SearchPage, SourceError> {
    let index = ((page as usize - 1) * RESULTS).to_string();
    let limit = RESULTS.to_string();
    let mut query = vec![("index", index.as_str()), ("limit", limit.as_str())];
    query.extend(search.map(|text| ("q", text)));
    let answer = call(ctx, path, &query).await?;
    let hits: Vec<_> = list_at(&answer, "/data")
        .iter()
        .filter_map(parse_hit)
        .collect();
    let next = (!hits.is_empty() && answer["next"].is_string()).then_some(page + 1);
    Ok(SearchPage { hits, next })
}

fn parse_hit(song: &Value) -> Option<SoundHit> {
    let track = parse_track(song, None)?;
    Some(SoundHit {
        source: SourceId::Deezer,
        id: song["id"].as_u64()?.to_string(),
        title: track.title,
        author: track.artist,
        duration: track.duration,
        page_url: text_at(song, "/link")?,
        audio_url: None,
        thumbnail: track.thumbnail,
        license: None,
    })
}

impl LinkReader for Deezer {
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "deezer.com") || host_is(url, "deezer.page.link")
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
                .ok_or_else(|| SourceError::Unsupported("this Deezer page".into()))?;
            let info = call(ctx, &format!("{kind}/{id}"), &[]).await?;
            let title = text_at(&info, "/title").ok_or(SourceError::NotFound)?;
            if kind == "track" {
                let track = parse_track(&info, None).ok_or(SourceError::NotFound)?;
                return Ok(LinkImport::single(NAME, track));
            }
            let cover = text_at(&info, "/picture_medium").or(text_at(&info, "/cover_medium"));
            let (tracks, complete) = load_tracks(ctx, kind, id, cover.as_deref(), found).await?;
            Ok(LinkImport {
                truncated: !complete,
                thumbnail: cover,
                ..LinkImport::playlist(NAME, title, tracks)
            })
        })
    }
}

async fn load_tracks(
    ctx: &Context,
    kind: &str,
    id: &str,
    cover: Option<&str>,
    found: Counter<'_>,
) -> Result<(Vec<ImportTrack>, bool), SourceError> {
    // Tracks of an album do not repeat its cover.
    let cover = cover.filter(|_| kind == "album");
    let mut tracks = Vec::new();
    for index in (0..MAX_TRACKS).step_by(PAGE_SIZE) {
        let (index, limit) = (index.to_string(), PAGE_SIZE.to_string());
        let query = [("index", index.as_str()), ("limit", &limit)];
        let page = call(ctx, &format!("{kind}/{id}/tracks"), &query).await?;
        tracks.extend(
            list_at(&page, "/data")
                .iter()
                .filter_map(|t| parse_track(t, cover)),
        );
        found(tracks.len());
        if page["next"].is_null() {
            return Ok((tracks, true));
        }
    }
    Ok((tracks, false))
}

async fn call(ctx: &Context, path: &str, query: &[(&str, &str)]) -> Result<Value, SourceError> {
    let answer = ctx
        .http
        .json(&with_query(&format!("{API}/{path}"), query))
        .await?;
    check(answer)
}

/// Errors arrive with status 200.
fn check(answer: Value) -> Result<Value, SourceError> {
    match answer.pointer("/error/code").and_then(Value::as_u64) {
        Some(4) => Err(SourceError::Blocked),
        Some(_) => Err(SourceError::NotFound),
        None => Ok(answer),
    }
}

fn parse_track(track: &Value, cover: Option<&str>) -> Option<ImportTrack> {
    Some(ImportTrack {
        title: text_at(track, "/title")?,
        artist: text_at(track, "/artist/name"),
        duration: number_at(track, "/duration").map(|seconds| seconds as f32),
        thumbnail: text_at(track, "/album/cover_medium").or(cover.map(str::to_owned)),
        hit: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_tracks_and_errors() {
        let track = json!({ "title": "Song", "artist": { "name": "A" }, "duration": 180 });
        let track = parse_track(&track, Some("cover")).unwrap();
        assert_eq!(track.duration, Some(180.0));
        let song = json!({ "id": 7, "title": "Song", "artist": { "name": "A" }, "duration": 180,
                           "link": "https://www.deezer.com/track/7" });
        let hit = parse_hit(&song).unwrap();
        assert_eq!((hit.id.as_str(), hit.author.as_deref()), ("7", Some("A")));
        assert_eq!(track.thumbnail.as_deref(), Some("cover"));
        assert_eq!(
            check(json!({ "error": { "code": 4 } })),
            Err(SourceError::Blocked)
        );
        assert_eq!(
            check(json!({ "error": { "code": 800 } })),
            Err(SourceError::NotFound)
        );
    }
}
