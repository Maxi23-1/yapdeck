//! Talks to the same service as YouTube's own apps, which answers in a fraction of a second.
//! yt-dlp steps in when that fails.

use std::future::Future;
use std::sync::Mutex;

use reqwest::Url;
use serde_json::{json, Value};

use super::{
    host_is, is_final, list_at, number_at, path_parts, text_at, Audio, Context, Counter,
    LinkReader, Site, Task,
};
use crate::net::{parse_public, too_large};
use crate::text::parse_clock;
use crate::ytdlp::MAX_AUDIO_BYTES;
use crate::{ImportTrack, LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "YouTube";
const SERVICE: &str = "https://www.youtube.com/youtubei/v1/";
const CLIENT_VERSION: &str = "2.20261222.00.00";
/// Search filter "type: video".
const ONLY_VIDEOS: &str = "EgIQAQ==";
const FALLBACK_PAGE: u32 = 20;
const MAX_PLAYLIST: usize = 500;
/// Audio we can play, best first: AAC in MP4, then Opus in WebM, then low quality AAC.
const FORMATS: [u64; 5] = [140, 251, 250, 249, 139];
/// Several pieces at once arrive up to twice as fast as one long answer.
const PIECE_BYTES: u64 = 1024 * 1024;

/// The anonymous visitor YouTube makes of everyone. Without one it takes us for a robot. It is
/// only shown when asking for audio: once used for a search, the answer names another one, and
/// that is refused. About one in four only ever gets the first megabyte of anything, and the others
/// everything, so one that works is kept.
#[derive(Default)]
pub(crate) struct Visitor(Mutex<Option<String>>);

impl Visitor {
    fn get(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, visitor: String) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(visitor);
    }

    /// Another download may have found a better one meanwhile, which stays.
    fn forget(&self, visitor: &str) {
        let mut known = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if known.as_deref() == Some(visitor) {
            *known = None;
        }
    }
}

pub(super) struct YouTube;

impl Site for YouTube {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::YouTube,
            name: NAME,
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

    fn locate<'a>(&'a self, ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(audio(ctx, &hit.id))
    }
}

pub(super) async fn audio(ctx: &Context, id: &str) -> Result<Audio, SourceError> {
    if !is_video_id(id) {
        return Err(SourceError::NotFound);
    }
    let page = parse_public(&watch_url(id))?;
    match files(ctx, id).await {
        Ok((urls, visitor)) => Ok(Audio::Pieces {
            urls,
            page,
            visitor: Some(visitor),
        }),
        Err(error @ (SourceError::Offline | SourceError::Unsupported(_))) => Err(error),
        Err(error) => Ok(Audio::YtDlp {
            page,
            because: Some(error),
        }),
    }
}

/// New addresses after those that `visitor` got were refused.
pub(crate) async fn audio_for_another(
    ctx: &Context,
    page: &Url,
    visitor: &str,
) -> Result<Audio, SourceError> {
    ctx.youtube_visitor.forget(visitor);
    audio(ctx, &video_id(page).ok_or(SourceError::NotFound)?).await
}

/// Addresses that make up the audio of a video, in order, and the visitor they were given to.
async fn files(ctx: &Context, id: &str) -> Result<(Vec<Url>, String), SourceError> {
    if let Some(visitor) = ctx.youtube_visitor.get() {
        match parse_player(&player(ctx, id, &visitor).await?) {
            // A visitor wears out after a while, so a refusal deserves a new one.
            Err(SourceError::Blocked) => ctx.youtube_visitor.forget(&visitor),
            result => return Ok((result?, visitor)),
        }
    }
    let answer = ask(ctx, "visitor_id", json!({})).await?;
    let visitor = text_at(&answer, "/responseContext/visitorData")
        .ok_or_else(|| SourceError::Changed(NAME.into()))?;
    let urls = parse_player(&player(ctx, id, &visitor).await?)?;
    ctx.youtube_visitor.set(visitor.clone());
    Ok((urls, visitor))
}

/// The app for this headset gets plain audio files, where the website needs a script to be run.
async fn player(ctx: &Context, id: &str, visitor: &str) -> Result<Value, SourceError> {
    let body = json!({
        "context": { "client": {
            "clientName": "VISIONOS", "clientVersion": "1.02",
            "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
            "osName": "visionOS", "osVersion": "26.5.23O471",
            "hl": "en", "visitorData": visitor
        } },
        "videoId": id, "contentCheckOk": true, "racyCheckOk": true
    });
    post(ctx, "player", &body).await
}

fn parse_player(answer: &Value) -> Result<Vec<Url>, SourceError> {
    let reason = text_at(answer, "/playabilityStatus/reason").unwrap_or_default();
    let reason = reason.to_lowercase();
    match answer
        .pointer("/playabilityStatus/status")
        .and_then(Value::as_str)
    {
        Some("OK") => {}
        Some("LOGIN_REQUIRED") if reason.contains("bot") => return Err(SourceError::Blocked),
        Some("LOGIN_REQUIRED") if reason.contains("age") => {
            return Err(SourceError::Unsupported("age-restricted".into()))
        }
        Some("LIVE_STREAM_OFFLINE") => return Err(live()),
        Some(_) => return Err(SourceError::NotFound),
        None => return Err(SourceError::Changed(NAME.into())),
    }
    if answer.pointer("/videoDetails/isLive") == Some(&Value::Bool(true)) {
        return Err(live());
    }
    let formats = list_at(answer, "/streamingData/adaptiveFormats");
    let mut usable: Vec<_> = formats
        .iter()
        .filter_map(|format| {
            let quality = FORMATS.iter().position(|id| format["itag"] == *id)?;
            // Dubbed videos have one track per language, and some a second one with less range.
            let dubbed = format.pointer("/audioTrack/audioIsDefault") == Some(&false.into());
            let flat = format["isDrc"] == true;
            let size: u64 = format["contentLength"].as_str()?.parse().ok()?;
            Some(((dubbed, flat, quality), size, format["url"].as_str()?))
        })
        .collect();
    usable.sort_unstable();
    if usable.is_empty() {
        return Err(SourceError::Changed(NAME.into()));
    }
    let fits = |(_, size, _): &&(_, u64, _)| *size <= MAX_AUDIO_BYTES;
    let (_, size, link) = usable
        .iter()
        .find(fits)
        .ok_or_else(|| too_large(MAX_AUDIO_BYTES))?;
    let link = parse_public(link)?;
    let pieces = (0..*size).step_by(PIECE_BYTES as usize).map(|start| {
        let end = (start + PIECE_BYTES).min(*size) - 1;
        let mut piece = link.clone();
        piece
            .query_pairs_mut()
            .append_pair("range", &format!("{start}-{end}"));
        piece
    });
    Ok(pieces.collect())
}

fn live() -> SourceError {
    SourceError::Unsupported("live streams".into())
}

/// A request the way the website makes it.
async fn ask(ctx: &Context, what: &str, mut body: Value) -> Result<Value, SourceError> {
    body["context"] = json!({
        "client": {
            "clientName": "WEB", "clientVersion": CLIENT_VERSION, "hl": "en"
        }
    });
    post(ctx, what, &body).await
}

async fn post(ctx: &Context, what: &str, body: &Value) -> Result<Value, SourceError> {
    let address = parse_public(&format!("{SERVICE}{what}?prettyPrint=false"))?;
    ctx.http.post(&address, body).await
}

async fn search_site(ctx: &Context, query: &str, page: u32) -> Result<SearchPage, SourceError> {
    let key = format!("videos {query}");
    walk(ctx, &key, page, |token| request(ctx, query, token)).await
}

/// Gets to a page of results, which can only be asked for with a token from the one before.
/// `request` returns the hits of a page and the token of the next. `key` names the search.
pub(super) async fn walk<F>(
    ctx: &Context,
    key: &str,
    page: u32,
    request: impl Fn(Option<String>) -> F,
) -> Result<SearchPage, SourceError>
where
    F: Future<Output = Result<(Vec<SoundHit>, Option<String>), SourceError>>,
{
    let mut current = page;
    let mut token = None;
    // Without the token of an earlier search, walk there from the closest known page.
    while current > 1 {
        token = ctx.continuations.get(&(key.to_owned(), current));
        if token.is_some() {
            break;
        }
        current -= 1;
    }
    loop {
        let (hits, next) = request(token).await?;
        if let Some(next) = &next {
            let key = (key.to_owned(), current + 1);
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
    continuation: Option<String>,
) -> Result<(Vec<SoundHit>, Option<String>), SourceError> {
    let body = match continuation {
        Some(token) => json!({ "continuation": token }),
        None => json!({ "query": query, "params": ONLY_VIDEOS }),
    };
    let answer = ask(ctx, "search", body).await?;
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

pub(super) fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

pub(super) fn is_video_id(id: &str) -> bool {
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
                None => match playlist_id(url) {
                    Some(id) => match playlist(ctx, &id, found).await {
                        Err(error) if !is_final(&error) => list_ytdlp(ctx, url, found).await,
                        result => result,
                    },
                    None => list_ytdlp(ctx, url, found).await,
                },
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

fn playlist_id(url: &Url) -> Option<String> {
    let id = url.query_pairs().find(|(key, _)| key == "list")?.1;
    let is_id = id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    // Mixes are made up for each visitor and only exist next to a video.
    (is_id && id.len() > 10 && !id.starts_with("RD")).then(|| id.into_owned())
}

async fn playlist(ctx: &Context, id: &str, found: Counter<'_>) -> Result<LinkImport, SourceError> {
    let mut answer = ask(ctx, "browse", json!({ "browseId": format!("VL{id}") })).await?;
    let title = text_at(&answer, "/metadata/playlistMetadataRenderer/title");
    let title = title.ok_or_else(|| SourceError::Changed(NAME.into()))?;
    let mut hits: Vec<SoundHit> = Vec::new();
    let mut truncated = false;
    loop {
        let (more, next) = parse_playlist(&answer);
        if more.is_empty() {
            break;
        }
        hits.extend(more);
        found(hits.len());
        let Some(token) = next else { break };
        if hits.len() >= MAX_PLAYLIST {
            truncated = true;
            break;
        }
        answer = ask(ctx, "browse", json!({ "continuation": token })).await?;
    }
    if hits.is_empty() {
        return Err(SourceError::Changed(NAME.into()));
    }
    hits.truncate(MAX_PLAYLIST);
    let tracks = hits.into_iter().map(Into::into).collect();
    Ok(LinkImport {
        truncated,
        ..LinkImport::playlist(NAME, title, tracks)
    })
}

/// Videos of a playlist page and the token of the next one.
fn parse_playlist(answer: &Value) -> (Vec<SoundHit>, Option<String>) {
    let first = "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content\
                 /sectionListRenderer/contents/0/itemSectionRenderer/contents";
    let later = "/onResponseReceivedActions/0/appendContinuationItemsAction/continuationItems";
    let items = match list_at(answer, first) {
        [] => list_at(answer, later),
        items => items,
    };
    let token = "/continuationItemViewModel/continuationCommand/innertubeCommand\
                 /continuationCommand/token";
    (
        items.iter().filter_map(parse_lockup).collect(),
        items.iter().find_map(|item| text_at(item, token)),
    )
}

/// One video of a playlist. Private, deleted and live ones show no length.
fn parse_lockup(item: &Value) -> Option<SoundHit> {
    let video = item.get("lockupViewModel")?;
    let id = text_at(video, "/contentId").filter(|id| is_video_id(id))?;
    let about = video.pointer("/metadata/lockupMetadataViewModel")?;
    let badges = list_at(video, "/contentImage/thumbnailViewModel/overlays")
        .iter()
        .flat_map(|overlay| list_at(overlay, "/thumbnailBottomOverlayViewModel/badges"));
    let duration = badges
        .filter_map(|badge| text_at(badge, "/thumbnailBadgeViewModel/text"))
        .find_map(|text| parse_clock(&text))?;
    let author = "/metadata/contentMetadataViewModel/metadataRows/0/metadataParts/0/text/content";
    Some(hit(
        id,
        text_at(about, "/title/content")?,
        text_at(about, author),
        Some(duration),
    ))
}

async fn list_ytdlp(
    ctx: &Context,
    url: &Url,
    found: Counter<'_>,
) -> Result<LinkImport, SourceError> {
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

    fn player_json(formats: Value) -> Value {
        json!({ "playabilityStatus": { "status": "OK" },
                "streamingData": { "adaptiveFormats": formats } })
    }

    #[test]
    fn picks_the_audio_of_a_video() {
        let format = |itag: u64, size: u64| {
            json!({ "itag": itag, "contentLength": size.to_string(),
                    "url": format!("https://a.googlevideo.com/v?itag={itag}") })
        };
        let mut dubbed = format(140, 10);
        dubbed["url"] = "https://a.googlevideo.com/dubbed?x=1".into();
        dubbed["audioTrack"] = json!({ "audioIsDefault": false });
        let formats = json!([
            format(18, 5),
            format(251, 10),
            dubbed,
            format(140, PIECE_BYTES + 2)
        ]);
        let urls = parse_player(&player_json(formats)).unwrap();
        let urls: Vec<_> = urls.iter().map(Url::as_str).collect();
        assert_eq!(
            urls,
            [
                "https://a.googlevideo.com/v?itag=140&range=0-1048575",
                "https://a.googlevideo.com/v?itag=140&range=1048576-1048577"
            ]
        );
        // One that is too large gives way to a smaller one.
        let formats = json!([format(140, MAX_AUDIO_BYTES + 1), format(249, 10)]);
        assert!(parse_player(&player_json(formats)).unwrap()[0]
            .as_str()
            .contains("249"));
        let formats = json!([format(140, MAX_AUDIO_BYTES + 1)]);
        assert!(matches!(
            parse_player(&player_json(formats)),
            Err(SourceError::Unsupported(_))
        ));
    }

    #[test]
    fn understands_refusals() {
        let refuse = |status: &str, reason: &str| {
            let status = json!({ "status": status, "reason": reason });
            parse_player(&json!({ "playabilityStatus": status })).unwrap_err()
        };
        let robot = refuse("LOGIN_REQUIRED", "Sign in to confirm you’re not a bot");
        assert_eq!(robot, SourceError::Blocked);
        let age = refuse("LOGIN_REQUIRED", "Sign in to confirm your age");
        assert_eq!(age, SourceError::Unsupported("age-restricted".into()));
        assert_eq!(
            refuse("LOGIN_REQUIRED", "Private video"),
            SourceError::NotFound
        );
        assert_eq!(refuse("UNPLAYABLE", "Not available"), SourceError::NotFound);
        assert!(matches!(
            parse_player(&json!({})),
            Err(SourceError::Changed(_))
        ));
    }

    #[test]
    fn parses_playlist_pages() {
        let video = |id: &str, badge: &str| {
            json!({ "lockupViewModel": {
                "contentId": id,
                "contentImage": { "thumbnailViewModel": { "overlays": [
                    { "thumbnailBottomOverlayViewModel": { "badges": [
                        { "thumbnailBadgeViewModel": { "text": badge } }] } }] } },
                "metadata": { "lockupMetadataViewModel": {
                    "title": { "content": "Song" },
                    "metadata": { "contentMetadataViewModel": { "metadataRows": [
                        { "metadataParts": [{ "text": { "content": "Band - Topic" } }] }] } }
                } }
            } })
        };
        let next = json!({ "continuationItemViewModel": { "continuationCommand": {
            "innertubeCommand": { "continuationCommand": { "token": "next" } } } } });
        let items = json!([
            video("aaaaaaaaaaa", "3:55"),
            video("bbbbbbbbbbb", "LIVE"),
            next
        ]);
        let first = json!({ "contents": { "twoColumnBrowseResultsRenderer": { "tabs": [
            { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                { "itemSectionRenderer": { "contents": items } }] } } } }] } } });
        let later = json!({ "onResponseReceivedActions": [
            { "appendContinuationItemsAction": { "continuationItems": items } }] });
        for answer in [first, later] {
            let (hits, next) = parse_playlist(&answer);
            assert_eq!(next.as_deref(), Some("next"));
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].author.as_deref(), Some("Band"));
            assert_eq!(hits[0].duration, Some(235.0));
        }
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
        let list = |id: &str| {
            let link = format!("https://www.youtube.com/playlist?list={id}");
            playlist_id(&Url::parse(&link).unwrap()).is_some()
        };
        assert!(list("PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI"));
        assert!(!list("RDaaaaaaaaaaa") && !list("PL/../../../x") && !list("x"));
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
