//! The sounds of TikTok videos.
//!
//! TikTok only lets its own page search, so DuckDuckGo's video search finds them. The page of a
//! video names the file of its sound, which is better than what the video itself holds.

use reqwest::Url;
use serde_json::Value;

use super::{
    direct, host_is, is_final, list_at, number_at, path_parts, text_at, with_query, Audio, Context,
    Counter, LinkReader, Site, Task,
};
use crate::net::parse_public;
use crate::text::{between, parse_clock};
use crate::{LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "TikTok";
const FINDER: &str = "DuckDuckGo";
const SEARCH_PAGE: &str = "https://duckduckgo.com/";
const SEARCH: &str = "https://duckduckgo.com/v.js";
const PAGE_SIZE: u32 = 60;
const ANY_TIME: &str = ",,,";
const LAST_MONTH: &str = "publishedAfter:m,,,";
const POPULAR: &str = "trending sound";
/// Where the page of a video describes it.
const VIDEO: &str = "/__DEFAULT_SCOPE__/webapp.video-detail";

pub(super) struct TikTok;

impl Site for TikTok {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::TikTok,
            name: NAME,
            has_trending: true,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            let answer = find(ctx, query, page, ANY_TIME).await?;
            read_results(&answer, page, false)
        })
    }

    fn trending<'a>(&'a self, ctx: &'a Context, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            let answer = find(ctx, POPULAR, page, LAST_MONTH).await?;
            read_results(&answer, page, true)
        })
    }

    fn locate<'a>(&'a self, ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(async move {
            let page = parse_public(&hit.page_url)?;
            match load_video(ctx, &page).await {
                Ok(video) => {
                    let url = parse_public(&video.sound)?;
                    Ok(match video.song {
                        Some((title, artist)) => Audio::Song { url, title, artist },
                        None => Audio::Http(url),
                    })
                }
                Err(error) if is_final(&error) => Err(error),
                Err(error) => Ok(Audio::YtDlp {
                    page,
                    because: Some(error),
                }),
            }
        })
    }
}

async fn find(ctx: &Context, query: &str, page: u32, when: &str) -> Result<Value, SourceError> {
    let query = format!("{query} site:tiktok.com");
    // Results only come together with a token, which their page has. It is good for all pages.
    let key = (query.clone(), 0);
    let token = match ctx.continuations.get(&key) {
        Some(token) => token,
        None => {
            let page = [("q", query.as_str()), ("iax", "videos"), ("ia", "videos")];
            let html = ctx.http.text(&with_query(SEARCH_PAGE, &page)).await?;
            let token = between(&html, "vqd=\"", "\"").ok_or(SourceError::Blocked)?;
            ctx.continuations.put(key, token.to_owned());
            token.to_owned()
        }
    };
    let skip = ((page - 1) * PAGE_SIZE).to_string();
    let options = [
        ("l", "wt-wt"),
        ("o", "json"),
        ("q", query.as_str()),
        ("vqd", token.as_str()),
        ("f", when),
        // Moderate safe search.
        ("p", "-1"),
        ("s", skip.as_str()),
    ];
    ctx.http.json(&with_query(SEARCH, &options)).await
}

fn read_results(
    answer: &Value,
    page: u32,
    most_seen_first: bool,
) -> Result<SearchPage, SourceError> {
    if !answer["results"].is_array() {
        return Err(SourceError::Changed(FINDER.into()));
    }
    let mut results: Vec<&Value> = list_at(answer, "/results").iter().collect();
    if most_seen_first {
        let seen = |result: &Value| number_at(result, "/statistics/viewCount").unwrap_or(0.0);
        results.sort_by(|a, b| seen(b).total_cmp(&seen(a)));
    }
    Ok(SearchPage {
        hits: results.into_iter().filter_map(read_result).collect(),
        next: text_at(answer, "/next").map(|_| page + 1),
    })
}

fn read_result(result: &Value) -> Option<SoundHit> {
    let page = Url::parse(&text_at(result, "/content")?).ok()?;
    let id = video_id(&page)?.to_owned();
    Some(SoundHit {
        source: SourceId::TikTok,
        title: clean_title(&text_at(result, "/title")?),
        author: text_at(result, "/uploader"),
        duration: text_at(result, "/duration").and_then(|clock| parse_clock(&clock)),
        page_url: page.into(),
        audio_url: None,
        thumbnail: text_at(result, "/images/medium"),
        license: None,
        id,
    })
}

fn video_id(url: &Url) -> Option<&str> {
    let parts = path_parts(url);
    let id = match parts.as_slice() {
        [_, "video" | "photo", id, ..] => *id,
        _ => return None,
    };
    let is_id = host_is(url, "tiktok.com") && id.bytes().all(|byte| byte.is_ascii_digit());
    is_id.then_some(id)
}

/// Without hashtags, unless there is nothing else.
fn clean_title(title: &str) -> String {
    let words = title.split_whitespace();
    let kept: Vec<&str> = words.filter(|word| !word.starts_with('#')).collect();
    let kept = kept.join(" ");
    let kept = kept.trim_matches(|c: char| c == '|' || c.is_whitespace());
    if kept.is_empty() {
        title.replace('#', "").trim().to_owned()
    } else {
        kept.to_owned()
    }
}

/// What the page of a video says about it.
struct Video {
    hit: SoundHit,
    /// Address of its sound, which only works for a while.
    sound: String,
    /// Title and artist, if the sound is a song and not from the video itself.
    song: Option<(String, Option<String>)>,
}

async fn load_video(ctx: &Context, page: &Url) -> Result<Video, SourceError> {
    read_video(&ctx.http.text(page).await?)
}

fn read_video(html: &str) -> Result<Video, SourceError> {
    let changed = || SourceError::Changed(NAME.into());
    let data = between(html, "__UNIVERSAL_DATA_FOR_REHYDRATION__\"", "</script>");
    let (_, data) = data
        .and_then(|data| data.split_once('>'))
        .ok_or_else(changed)?;
    let data: Value = serde_json::from_str(data).map_err(|_| changed())?;
    let page = data.pointer(VIDEO).ok_or_else(changed)?;
    // Deleted, private, or not for everybody.
    if number_at(page, "/statusCode").is_some_and(|code| code != 0.0) {
        return Err(SourceError::NotFound);
    }
    let video = page.pointer("/itemInfo/itemStruct").ok_or_else(changed)?;
    parse_video(video).ok_or_else(changed)
}

fn parse_video(video: &Value) -> Option<Video> {
    let id = text_at(video, "/id")?;
    let author = text_at(video, "/author/uniqueId")?;
    let song = (video["music"]["original"] != true)
        .then(|| text_at(video, "/music/title"))
        .flatten()
        .map(|title| (title, text_at(video, "/music/authorName")));
    let title = text_at(video, "/desc").or_else(|| text_at(video, "/music/title"));
    let length = |pointer: &str| number_at(video, pointer).filter(|seconds| *seconds > 0.0);
    let duration = length("/music/duration").or_else(|| length("/video/duration"));
    Some(Video {
        sound: text_at(video, "/music/playUrl")?,
        song,
        hit: SoundHit {
            source: SourceId::TikTok,
            title: title.map_or_else(|| NAME.to_owned(), |title| clean_title(&title)),
            duration: duration.map(|seconds| seconds as f32),
            page_url: format!("https://www.tiktok.com/@{author}/video/{id}"),
            audio_url: None,
            thumbnail: text_at(video, "/video/cover"),
            license: None,
            author: Some(author),
            id,
        },
    })
}

impl LinkReader for TikTok {
    /// Also `vm.tiktok.com` and the like, which lead to a video.
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "tiktok.com")
    }

    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport> {
        Box::pin(async move {
            match load_video(ctx, url).await {
                Ok(video) => Ok(LinkImport::single(NAME, video.hit)),
                Err(error) if is_final(&error) => Err(error),
                // A profile, or something that yt-dlp may know better.
                Err(_) => direct::read(ctx, url, found).await,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_was_found() {
        let result = |link: &str, title: &str, views: u32| {
            json!({
                "content": link, "title": title, "uploader": "someone", "duration": "1:02",
                "images": { "medium": "https://pictures.example/1" },
                "statistics": { "viewCount": views }
            })
        };
        let answer = json!({ "next": "v.js?s=60", "results": [
            result("https://www.tiktok.com/@someone/video/7216787149570526469", "Boom #fyp", 5),
            result("https://www.tiktok.com/@other/video/7216787149570526470", "#boom #fyp", 9),
            result("https://www.tiktok.com/discover/boom", "A list", 1),
        ]});
        let found = read_results(&answer, 1, false).unwrap();
        let titles: Vec<&str> = found.hits.iter().map(|hit| hit.title.as_str()).collect();
        assert_eq!(titles, ["Boom", "boom fyp"]);
        assert_eq!(found.hits[0].id, "7216787149570526469");
        assert_eq!(found.hits[0].duration, Some(62.0));
        assert_eq!(found.next, Some(2));
        let popular = read_results(&answer, 1, true).unwrap();
        assert_eq!(popular.hits[0].title, "boom fyp");
        assert!(read_results(&json!({}), 1, false).is_err());
    }

    fn page(status: u32, original: bool) -> String {
        let data = json!({ "__DEFAULT_SCOPE__": { "webapp.video-detail": {
            "statusCode": status,
            "itemInfo": { "itemStruct": {
                "id": "72", "desc": "Look at this #wow", "author": { "uniqueId": "someone" },
                "video": { "duration": 8, "cover": "https://pictures.example/2" },
                "music": { "title": "Song", "authorName": "Band", "duration": 60,
                           "original": original, "playUrl": "https://files.example/a" }
            } }
        } } });
        format!(
            "<script id=\"__UNIVERSAL_DATA_FOR_REHYDRATION__\" type=\"application/json\">{data}</script>"
        )
    }

    #[test]
    fn reads_the_page_of_a_video() {
        let video = read_video(&page(0, true)).unwrap();
        assert_eq!(video.sound, "https://files.example/a");
        assert_eq!(video.song, None);
        assert_eq!(video.hit.title, "Look at this");
        assert_eq!(
            video.hit.page_url,
            "https://www.tiktok.com/@someone/video/72"
        );
        let song = read_video(&page(0, false)).unwrap().song;
        assert_eq!(song, Some(("Song".into(), Some("Band".into()))));
        assert_eq!(
            read_video(&page(10204, true)).err(),
            Some(SourceError::NotFound)
        );
        assert!(read_video("<html></html>").is_err());
    }
}
