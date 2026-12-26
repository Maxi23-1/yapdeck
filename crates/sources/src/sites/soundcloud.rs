use reqwest::Url;
use serde_json::Value;

use super::{
    host_is, list_at, number_at, path_parts, text_at, Audio, Context, Counter, LinkReader, Site,
    Task,
};
use crate::net::parse_public;
use crate::{ImportTrack, LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "SoundCloud";
const PAGE_SIZE: u32 = 20;
/// SoundCloud lists sets without titles, so every track costs a request of its own.
const MAX_SET: usize = 200;

pub(super) struct SoundCloud;

impl Site for SoundCloud {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::SoundCloud,
            name: NAME,
            needs_tools: true,
            has_trending: false,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            let last = page.saturating_mul(PAGE_SIZE);
            let range = format!("{}:{last}", last - PAGE_SIZE + 1);
            let target = format!("scsearch{last}:{query}");
            let extra = ["--flat-playlist", "--playlist-items", &range];
            let items = ctx.ytdlp.list(&target, &extra, &|_| ()).await?;
            Ok(SearchPage {
                hits: items.iter().filter_map(parse_track).collect(),
                next: (items.len() as u32 == PAGE_SIZE).then_some(page + 1),
            })
        })
    }

    fn locate<'a>(&'a self, _ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(async move {
            let url = parse_public(&hit.page_url)?;
            if host_is(&url, "soundcloud.com") {
                Ok(Audio::YtDlp(url))
            } else {
                Err(SourceError::NotFound)
            }
        })
    }
}

fn parse_track(item: &Value) -> Option<SoundHit> {
    let thumbnails = list_at(item, "/thumbnails");
    let by_name = |name: &str| thumbnails.iter().find(|image| image["id"] == name);
    let thumbnail = by_name("t300x300").or(thumbnails.last());
    let license = text_at(item, "/license").filter(|license| license != "all-rights-reserved");
    Some(SoundHit {
        source: SourceId::SoundCloud,
        id: text_at(item, "/id")?,
        title: text_at(item, "/title")?,
        author: text_at(item, "/uploader"),
        duration: number_at(item, "/duration").map(|seconds| seconds as f32),
        page_url: text_at(item, "/webpage_url")?,
        audio_url: None,
        thumbnail: thumbnail.and_then(|image| text_at(image, "/url")),
        license,
    })
}

impl LinkReader for SoundCloud {
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "soundcloud.com")
    }

    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport> {
        Box::pin(async move {
            // Links shared from the app are short ones that redirect.
            let url = match url.host_str() {
                Some("on.soundcloud.com") => ctx.http.open(url).await?.url().clone(),
                _ => url.clone(),
            };
            let range = format!("1:{MAX_SET}");
            let extra = [
                "--playlist-items",
                &range,
                // Only the details matter here; looking up the audio doubles the wait.
                "--extractor-args",
                "soundcloud:formats=none_none",
                "--ignore-no-formats-error",
            ];
            let items = ctx.ytdlp.list(url.as_str(), &extra, found).await?;
            let first = items.first().ok_or(SourceError::NotFound)?;
            let tracks = items.iter().filter_map(parse_track);
            let Some(title) = text_at(first, "/playlist_title") else {
                let track = tracks.into_iter().next().ok_or(SourceError::NotFound)?;
                return Ok(LinkImport::single(NAME, track));
            };
            let total = number_at(first, "/playlist_count").unwrap_or(0.0) as usize;
            let is_profile = path_parts(&url).len() < 3;
            let tracks: Vec<ImportTrack> = tracks.map(Into::into).collect();
            Ok(LinkImport {
                truncated: total > items.len() || (is_profile && items.len() == MAX_SET),
                ..LinkImport::playlist(NAME, title, tracks)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_a_track() {
        let track = json!({
            "id": "1", "title": "Horn", "uploader": "Someone", "duration": 2.5,
            "webpage_url": "https://soundcloud.com/someone/horn", "license": "cc-by",
            "thumbnails": [
                { "id": "t300x300", "url": "https://i1.sndcdn.com/a-t300x300.jpg" },
                { "id": "original", "url": "https://i1.sndcdn.com/a-original.jpg" }
            ]
        });
        let hit = parse_track(&track).unwrap();
        assert_eq!(hit.duration, Some(2.5));
        assert_eq!(hit.license.as_deref(), Some("cc-by"));
        assert!(hit.thumbnail.unwrap().contains("t300x300"));
        assert!(parse_track(&json!({ "id": "1" })).is_none());
    }
}
