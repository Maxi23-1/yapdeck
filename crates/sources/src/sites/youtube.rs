//! Search talks to the same endpoint as the website, which takes well under a second. yt-dlp
//! steps in when that fails, and does the downloads and playlists.

use reqwest::Url;
use serde_json::{json, Value};

use super::{
    host_is, list_at, number_at, path_parts, text_at, Audio, Context, Counter, LinkReader, Site,
    Task,
};
use crate::net::parse_public;
use crate::text::parse_clock;
use crate::{ImportTrack, LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "YouTube";
const SEARCH: &str = "https://www.youtube.com/youtubei/v1/search?prettyPrint=false";
const CLIENT_VERSION: &str = "2.20261222.00.00";
/// Search filter "type: video".
const ONLY_VIDEOS: &str = "EgIQAQ==";
const FALLBACK_PAGE: u32 = 20;
const MAX_PLAYLIST: usize = 500;

pub(super) struct YouTube;

impl Site for YouTube {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::YouTube,
            name: NAME,
            needs_tools: true,
            has_trending: false,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            match search_site(ctx, query, page).await {
                Err(error @ (SourceError::Offline | SourceError::Timeout)) => Err(error),
                Err(error) => match search_ytdlp(ctx, query, page).await {
                    Err(SourceError::NeedsTools) => Err(error),
                    result => result,
                },
                result => result,
            }
        })
    }

    fn locate<'a>(&'a self, _ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(async move {
            if !is_video_id(&hit.id) {
                return Err(SourceError::NotFound);
            }
            Ok(Audio::YtDlp(parse_public(&watch_url(&hit.id))?))
        })
    }
}

async fn search_site(ctx: &Context, query: &str, page: u32) -> Result<SearchPage, SourceError> {
    let mut current = page;
    let mut token = None;
    // Without the token of an earlier search, walk there from the closest known page.
    while current > 1 {
        token = ctx.continuations.get(&(query.to_owned(), current));
        if token.is_some() {
            break;
        }
        current -= 1;
    }
    loop {
        let (hits, next) = request(ctx, query, token.as_deref()).await?;
        if let Some(next) = &next {
            let key = (query.to_owned(), current + 1);
            ctx.continuations.put(key, next.clone());
        }
        if current == page || next.is_none() {
            let hits = if current == page { hits } else { Vec::new() };
            let next = next.map(|_| page + 1);
            return Ok(SearchPage { hits, next });
        }
        token = next;
        current += 1;
    }
}

async fn request(
    ctx: &Context,
    query: &str,
    continuation: Option<&str>,
) -> Result<(Vec<SoundHit>, Option<String>), SourceError> {
    let mut body = json!({
        "context": {
            "client": { "clientName": "WEB", "clientVersion": CLIENT_VERSION, "hl": "en" }
        }
    });
    match continuation {
        Some(token) => body["continuation"] = token.into(),
        None => {
            body["query"] = query.into();
            body["params"] = ONLY_VIDEOS.into();
        }
    }
    let answer = ctx.http.post(&parse_public(SEARCH)?, &body).await?;
    parse_results(&answer).ok_or_else(|| SourceError::Changed(NAME.into()))
}

/// Hits and the token of the next page. `None` when the answer has an unknown shape.
fn parse_results(answer: &Value) -> Option<(Vec<SoundHit>, Option<String>)> {
    let first =
        "/contents/twoColumnSearchResultsRenderer/primaryContents/sectionListRenderer/contents";
    let later = "/onResponseReceivedCommands/0/appendContinuationItemsAction/continuationItems";
    let sections = answer.pointer(first).or_else(|| answer.pointer(later))?;
    let mut hits = Vec::new();
    let mut next = None;
    for section in sections.as_array()? {
        let items = list_at(section, "/itemSectionRenderer/contents");
        hits.extend(
            items
                .iter()
                .filter_map(|item| parse_video(item.get("videoRenderer")?)),
        );
        let token = "/continuationItemRenderer/continuationEndpoint/continuationCommand/token";
        next = next.or_else(|| text_at(section, token));
    }
    Some((hits, next))
}

fn parse_video(video: &Value) -> Option<SoundHit> {
    let id = text_at(video, "/videoId")?;
    // Live streams and premieres have no length, and cannot be downloaded either.
    let duration = parse_clock(&text_at(video, "/lengthText/simpleText")?)?;
    let runs = list_at(video, "/title/runs").iter();
    let title: String = runs.filter_map(|run| run["text"].as_str()).collect();
    let author = text_at(video, "/ownerText/runs/0/text");
    Some(hit(id, title, author, Some(duration)))
}

async fn search_ytdlp(ctx: &Context, query: &str, page: u32) -> Result<SearchPage, SourceError> {
    let last = page.saturating_mul(FALLBACK_PAGE);
    let range = format!("{}:{last}", last - FALLBACK_PAGE + 1);
    let target = format!("ytsearch{last}:{query}");
    let extra = ["--flat-playlist", "--playlist-items", &range];
    let items = ctx.ytdlp.list(&target, &extra, &|_| ()).await?;
    let hits: Vec<_> = items.iter().filter_map(parse_item).collect();
    let next = (items.len() as u32 == FALLBACK_PAGE).then_some(page + 1);
    Ok(SearchPage { hits, next })
}

/// One entry of a yt-dlp listing. Private and deleted videos have no length.
fn parse_item(item: &Value) -> Option<SoundHit> {
    let id = text_at(item, "/id").filter(|id| is_video_id(id))?;
    let author = text_at(item, "/uploader").or_else(|| text_at(item, "/channel"));
    let duration = number_at(item, "/duration")?;
    Some(hit(
        id,
        text_at(item, "/title")?,
        author,
        Some(duration as f32),
    ))
}

fn hit(id: String, title: String, author: Option<String>, duration: Option<f32>) -> SoundHit {
    SoundHit {
        source: SourceId::YouTube,
        title,
        // Channels YouTube creates for artists are called "Name - Topic".
        author: author.map(|author| author.trim_end_matches(" - Topic").to_owned()),
        duration,
        page_url: watch_url(&id),
        audio_url: None,
        thumbnail: Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")),
        license: None,
        id,
    }
}

fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// A link that names a video is that video, even when it was opened from a playlist.
fn video_id(url: &Url) -> Option<String> {
    let parts = path_parts(url);
    let id = if host_is(url, "youtu.be") {
        parts.first()?.to_string()
    } else {
        match parts.as_slice() {
            ["watch"] => url
                .query_pairs()
                .find(|(key, _)| key == "v")?
                .1
                .into_owned(),
            ["shorts" | "live" | "embed" | "v", id, ..] => id.to_string(),
            _ => return None,
        }
    };
    is_video_id(&id).then_some(id)
}

impl LinkReader for YouTube {
    fn accepts(&self, url: &Url) -> bool {
        ["youtube.com", "youtu.be", "youtube-nocookie.com"]
            .iter()
            .any(|domain| host_is(url, domain))
    }

    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport> {
        Box::pin(async move {
            match video_id(url) {
                Some(id) => Ok(LinkImport::single(NAME, video(ctx, &id).await?)),
                None => playlist(ctx, url, found).await,
            }
        })
    }
}

async fn video(ctx: &Context, id: &str) -> Result<SoundHit, SourceError> {
    // Searching for an id finds that video, and unlike oEmbed it includes the length.
    if let Ok((hits, _)) = request(ctx, id, None).await {
        if let Some(hit) = hits.into_iter().find(|hit| hit.id == id) {
            return Ok(hit);
        }
    }
    let query = [("format", "json"), ("url", &watch_url(id))];
    let url = super::with_query("https://www.youtube.com/oembed", &query);
    let answer = ctx.http.json(&url).await.map_err(|error| match error {
        // oEmbed answers 400 for ids that do not exist and 401 for private videos.
        SourceError::Blocked | SourceError::Other(_) => SourceError::NotFound,
        error => error,
    })?;
    let title = text_at(&answer, "/title").ok_or(SourceError::NotFound)?;
    Ok(hit(
        id.to_owned(),
        title,
        text_at(&answer, "/author_name"),
        None,
    ))
}

async fn playlist(ctx: &Context, url: &Url, found: Counter<'_>) -> Result<LinkImport, SourceError> {
    let range = format!("1:{MAX_PLAYLIST}");
    let extra = ["--flat-playlist", "--playlist-items", &range];
    let items = ctx.ytdlp.list(url.as_str(), &extra, found).await?;
    let first = items.first().ok_or(SourceError::NotFound)?;
    let title = text_at(first, "/playlist_title").unwrap_or_else(|| NAME.to_owned());
    let total = number_at(first, "/playlist_count").unwrap_or(0.0) as usize;
    let tracks: Vec<ImportTrack> = items
        .iter()
        .filter_map(|item| Some(parse_item(item)?.into()))
        .collect();
    let truncated = total > items.len() || (total == 0 && items.len() == MAX_PLAYLIST);
    Ok(LinkImport {
        truncated,
        ..LinkImport::playlist(NAME, title, tracks)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video_json(id: &str, length: Option<&str>) -> Value {
        let mut video = json!({
            "videoId": id,
            "title": { "runs": [{ "text": "Air " }, { "text": "horn" }] },
            "ownerText": { "runs": [{ "text": "Someone - Topic" }] }
        });
        if let Some(length) = length {
            video["lengthText"] = json!({ "simpleText": length });
        }
        json!({ "videoRenderer": video })
    }

    #[test]
    fn parses_first_and_later_pages() {
        let sections = json!([
            { "itemSectionRenderer": { "contents": [
                video_json("aaaaaaaaaaa", Some("1:02:03")),
                { "gridShelfViewModel": {} },
                video_json("live_stream", None)
            ] } },
            { "continuationItemRenderer": { "continuationEndpoint": {
                "continuationCommand": { "token": "next" } } } }
        ]);
        let first = json!({ "contents": { "twoColumnSearchResultsRenderer": { "primaryContents": {
            "sectionListRenderer": { "contents": sections } } } } });
        let later = json!({ "onResponseReceivedCommands": [
            { "appendContinuationItemsAction": { "continuationItems": sections } }] });
        for answer in [first, later] {
            let (hits, next) = parse_results(&answer).unwrap();
            assert_eq!(next.as_deref(), Some("next"));
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].title, "Air horn");
            assert_eq!(hits[0].author.as_deref(), Some("Someone"));
            assert_eq!(hits[0].duration, Some(3723.0));
        }
        assert!(parse_results(&json!({ "error": {} })).is_none());
    }

    #[test]
    fn tells_videos_from_playlists() {
        let id = |link: &str| video_id(&Url::parse(link).unwrap());
        for link in [
            "https://www.youtube.com/watch?v=aaaaaaaaaaa&list=PLx",
            "https://music.youtube.com/watch?v=aaaaaaaaaaa",
            "https://youtu.be/aaaaaaaaaaa?t=3",
            "https://www.youtube.com/shorts/aaaaaaaaaaa",
            "https://www.youtube.com/live/aaaaaaaaaaa?feature=share",
        ] {
            assert_eq!(id(link).as_deref(), Some("aaaaaaaaaaa"), "{link}");
        }
        assert_eq!(id("https://www.youtube.com/playlist?list=PLx"), None);
        assert_eq!(id("https://www.youtube.com/@someone"), None);
        assert_eq!(id("https://www.youtube.com/watch?v=--exec=x%20y"), None);
    }

    #[test]
    fn skips_unavailable_playlist_entries() {
        let private = json!({ "id": "aaaaaaaaaaa", "title": "[Private video]", "duration": null });
        assert!(parse_item(&private).is_none());
        let video =
            json!({ "id": "aaaaaaaaaaa", "title": "Song", "duration": 12.0, "channel": "A" });
        assert_eq!(parse_item(&video).unwrap().author.as_deref(), Some("A"));
    }
}
