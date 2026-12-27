//! Songs instead of videos: no intros, and lengths that match what other services say. The audio
//! comes the same way as that of any other video.

use serde_json::{json, Value};

use super::{list_at, text_at, youtube, Audio, Context, Site, Task};
use crate::net::parse_public;
use crate::text::parse_clock;
use crate::{SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "YouTube Music";
const SEARCH: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
const CLIENT_VERSION: &str = "1.20261216.01.00";
/// Search filter "songs".
const ONLY_SONGS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA==";
const COVER_SIZE: &str = "=w226-h226-l90-rj";

pub(super) struct YouTubeMusic;

impl Site for YouTubeMusic {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::YouTubeMusic,
            name: NAME,
            has_trending: false,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        let key = format!("songs {query}");
        Box::pin(
            async move { youtube::walk(ctx, &key, page, |token| request(ctx, query, token)).await },
        )
    }

    fn locate<'a>(&'a self, ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(youtube::audio(ctx, &hit.id))
    }
}

async fn request(
    ctx: &Context,
    query: &str,
    continuation: Option<String>,
) -> Result<(Vec<SoundHit>, Option<String>), SourceError> {
    let mut body = match continuation {
        Some(token) => json!({ "continuation": token }),
        None => json!({ "query": query, "params": ONLY_SONGS }),
    };
    body["context"] = json!({
        "client": { "clientName": "WEB_REMIX", "clientVersion": CLIENT_VERSION, "hl": "en" }
    });
    let answer = ctx.http.post(&parse_public(SEARCH)?, &body).await?;
    parse_results(&answer).ok_or_else(|| SourceError::Changed(NAME.into()))
}

/// Songs and the token of the next page. `None` when the answer has an unknown shape.
fn parse_results(answer: &Value) -> Option<(Vec<SoundHit>, Option<String>)> {
    let sections = "/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content\
                    /sectionListRenderer/contents";
    let shelf = match answer.pointer("/continuationContents/musicShelfContinuation") {
        Some(shelf) => shelf,
        None => {
            let sections = answer.pointer(sections)?.as_array()?;
            let shelf = sections.iter().find_map(|it| it.get("musicShelfRenderer"));
            // Only a message that nothing was found.
            let Some(shelf) = shelf else {
                return Some((Vec::new(), None));
            };
            shelf
        }
    };
    let songs = list_at(shelf, "/contents").iter().filter_map(parse_song);
    let next = text_at(shelf, "/continuations/0/nextContinuationData/continuation");
    Some((songs.collect(), next))
}

fn parse_song(item: &Value) -> Option<SoundHit> {
    let song = item.get("musicResponsiveListItemRenderer")?;
    let id = text_at(song, "/playlistItemData/videoId").filter(|id| youtube::is_video_id(id))?;
    let column = |at: usize| {
        let path = format!("/flexColumns/{at}/musicResponsiveListItemFlexColumnRenderer/text/runs");
        let runs = list_at(song, &path).iter();
        runs.filter_map(|run| run["text"].as_str())
            .collect::<String>()
    };
    let title = column(0);
    // "Artist • Album • 3:58"
    let about = column(1);
    let mut parts = about.split('•').map(str::trim);
    let author = parts.next().filter(|author| !author.is_empty());
    let duration = parts.next_back().and_then(parse_clock);
    let covers = "/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails";
    let cover = list_at(song, covers)
        .last()
        .and_then(|it| text_at(it, "/url"));
    // Ends in the size, which can be any.
    let cover = cover.map(|url| match url.rsplit_once("=w") {
        Some((image, _)) => format!("{image}{COVER_SIZE}"),
        None => url,
    });
    (!title.trim().is_empty()).then(|| SoundHit {
        source: SourceId::YouTubeMusic,
        title: title.trim().to_owned(),
        author: author.map(str::to_owned),
        duration,
        page_url: youtube::watch_url(&id),
        audio_url: None,
        thumbnail: cover,
        license: None,
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_first_and_later_pages() {
        let column = |text: &[&str]| {
            let runs: Vec<Value> = text.iter().map(|text| json!({ "text": text })).collect();
            json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } })
        };
        let song = json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": "TiebZllW8As" },
            "flexColumns": [column(&["DtMF"]),
                            column(&["Bad Bunny", " • ", "Album • One", " • ", "3:58"])],
            "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                { "url": "https://yt3.googleusercontent.com/x=w120-h120-l90-rj" }] } } }
        } });
        let shelf = json!({
            "contents": [song, { "musicResponsiveListItemRenderer": {} }],
            "continuations": [{ "nextContinuationData": { "continuation": "next" } }]
        });
        let first = json!({ "contents": { "tabbedSearchResultsRenderer": { "tabs": [
            { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                { "itemSectionRenderer": {} }, { "musicShelfRenderer": shelf }] } } } }] } } });
        let later = json!({ "continuationContents": { "musicShelfContinuation": shelf } });
        for answer in [first, later] {
            let (hits, next) = parse_results(&answer).unwrap();
            assert_eq!(next.as_deref(), Some("next"));
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].title, "DtMF");
            assert_eq!(hits[0].author.as_deref(), Some("Bad Bunny"));
            assert_eq!(hits[0].duration, Some(238.0));
            let cover = hits[0].thumbnail.as_deref().unwrap();
            assert!(cover.ends_with("/x=w226-h226-l90-rj"));
        }
        assert!(parse_results(&json!({ "error": {} })).is_none());
    }
}
