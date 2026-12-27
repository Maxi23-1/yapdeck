//! Links no other module knows: audio files, and the many sites yt-dlp supports.

use reqwest::Url;
use serde_json::Value;

use super::{number_at, path_parts, text_at, Audio, Context, Counter};
use crate::net::parse_public;
use crate::text::{percent_decode, without_extension};
use crate::{ImportTrack, LinkImport, SoundHit, SourceError, SourceId};

const MAX_PLAYLIST: usize = 200;
const EXTENSIONS: [&str; 10] = [
    "mp3", "m4a", "aac", "ogg", "oga", "opus", "webm", "flac", "wav", "mp4",
];

pub(super) fn locate(hit: &SoundHit) -> Result<Audio, SourceError> {
    match &hit.audio_url {
        Some(link) => Ok(Audio::Http(parse_public(link)?)),
        None => Ok(Audio::YtDlp {
            page: parse_public(&hit.page_url)?,
            because: None,
        }),
    }
}

pub(super) async fn read(
    ctx: &Context,
    url: &Url,
    found: Counter<'_>,
) -> Result<LinkImport, SourceError> {
    let answer = ctx.http.open(url).await;
    if let Ok(answer) = &answer {
        if is_audio(&answer.content_type(), url) {
            return Ok(LinkImport::single("Link", file(url)));
        }
    }
    // Some sites refuse everything but browsers, which yt-dlp knows how to handle.
    let refused = match answer {
        Ok(_) | Err(SourceError::Blocked) => None,
        Err(error @ (SourceError::Offline | SourceError::Unsupported(_))) => return Err(error),
        Err(error) => Some(error),
    };
    match with_ytdlp(ctx, url, found).await {
        Err(SourceError::Unsupported(_)) if refused.is_some() => {
            Err(refused.unwrap_or(SourceError::NotFound))
        }
        result => result,
    }
}

fn is_audio(content_type: &str, url: &Url) -> bool {
    let untyped = matches!(
        content_type,
        "" | "application/octet-stream"
            | "binary/octet-stream"
            | "application/ogg"
            | "video/mp4"
            | "video/webm"
    );
    content_type.starts_with("audio/") && !content_type.contains("mpegurl")
        || untyped && has_audio_extension(url)
}

fn has_audio_extension(url: &Url) -> bool {
    let extension = url
        .path()
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_lowercase());
    extension.is_some_and(|extension| EXTENSIONS.contains(&extension.as_str()))
}

fn file(url: &Url) -> SoundHit {
    let name = path_parts(url).last().map(|name| percent_decode(name));
    let name = name.unwrap_or_else(|| url.host_str().unwrap_or("sound").to_owned());
    let title = without_extension(&name).replace('_', " ");
    SoundHit {
        source: SourceId::Link,
        id: url.to_string(),
        title: title.trim().to_owned(),
        author: None,
        duration: None,
        page_url: url.to_string(),
        audio_url: Some(url.to_string()),
        thumbnail: None,
        license: None,
    }
}

pub(super) async fn with_ytdlp(
    ctx: &Context,
    url: &Url,
    found: Counter<'_>,
) -> Result<LinkImport, SourceError> {
    let range = format!("1:{MAX_PLAYLIST}");
    let extra = [
        "--flat-playlist",
        "--playlist-items",
        &range,
        "--ignore-no-formats-error",
    ];
    let items = ctx.ytdlp.list(url.as_str(), &extra, found).await?;
    let first = items.first().ok_or(SourceError::NotFound)?;
    let service = text_at(first, "/extractor_key").unwrap_or_else(|| "Link".into());
    let tracks: Vec<ImportTrack> = items
        .iter()
        .filter_map(parse_item)
        .map(Into::into)
        .collect();
    match text_at(first, "/playlist_title").or_else(|| text_at(first, "/playlist_id")) {
        Some(title) => Ok(LinkImport {
            truncated: items.len() == MAX_PLAYLIST,
            ..LinkImport::playlist(&service, title, tracks)
        }),
        None => {
            let track = tracks.into_iter().next().ok_or(SourceError::NotFound)?;
            Ok(LinkImport::single(&service, track))
        }
    }
}

fn parse_item(item: &Value) -> Option<SoundHit> {
    let page = text_at(item, "/webpage_url").or_else(|| text_at(item, "/url"))?;
    let page = parse_public(&page).ok()?;
    let id = text_at(item, "/id")?;
    Some(SoundHit {
        source: SourceId::Link,
        title: text_at(item, "/title").unwrap_or_else(|| id.clone()),
        author: text_at(item, "/uploader"),
        duration: number_at(item, "/duration").map(|seconds| seconds as f32),
        page_url: page.into(),
        audio_url: None,
        thumbnail: text_at(item, "/thumbnail"),
        license: text_at(item, "/license"),
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_audio_files() {
        let page = Url::parse("https://example.com/listen").unwrap();
        let audio = Url::parse("https://example.com/a/My_air%20horn.v2.MP3?x=1").unwrap();
        assert!(is_audio("audio/mpeg", &page));
        assert!(is_audio("application/octet-stream", &audio));
        assert!(!is_audio("application/octet-stream", &page));
        assert!(!is_audio("text/html", &audio));
        assert!(!is_audio("audio/x-mpegurl", &page));
        assert_eq!(file(&audio).title, "My air horn.v2");
    }
}
