//! Voicemod's public sound library, called Tuna.

use reqwest::Url;
use serde_json::Value;

use super::{
    host_is, list_at, number_at, path_parts, seconds_from_ms, text_at, with_query, Context,
    Counter, LinkReader, Site, Task,
};
use crate::{LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "Voicemod";
const API: &str = "https://tuna-api.voicemod.net/v1/sounds";
const PAGE_SIZE: &str = "50";

pub(super) struct Voicemod;

impl Site for Voicemod {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::Voicemod,
            name: NAME,
            needs_tools: false,
            has_trending: true,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(load(ctx, ("search", query), page))
    }

    fn trending<'a>(&'a self, ctx: &'a Context, page: u32) -> Task<'a, SearchPage> {
        Box::pin(load(ctx, ("sort", "trending"), page))
    }
}

async fn load(ctx: &Context, what: (&str, &str), page: u32) -> Result<SearchPage, SourceError> {
    let query = [what, ("page", &page.to_string()), ("size", PAGE_SIZE)];
    let url = with_query(&format!("{API}/search"), &query);
    let answer = ctx.http.json(&url).await?;
    if !answer["items"].is_array() {
        return Err(SourceError::Changed(NAME.into()));
    }
    let last = number_at(&answer, "/lastPage").unwrap_or(0.0) as u32;
    Ok(SearchPage {
        hits: list_at(&answer, "/items")
            .iter()
            .filter_map(parse_sound)
            .collect(),
        next: (page < last).then_some(page + 1),
    })
}

fn parse_sound(sound: &Value) -> Option<SoundHit> {
    if sound["dmca"] == true {
        return None;
    }
    let id = text_at(sound, "/id")?;
    Some(SoundHit {
        source: SourceId::Voicemod,
        title: text_at(sound, "/title")?,
        author: text_at(sound, "/owner/name"),
        duration: number_at(sound, "/properties/duration").map(seconds_from_ms),
        page_url: format!("https://tuna.voicemod.net/sound/{id}"),
        audio_url: Some(text_at(sound, "/path").or_else(|| text_at(sound, "/oggPath"))?),
        thumbnail: text_at(sound, "/thumbnailS").or_else(|| text_at(sound, "/imagePath")),
        license: None,
        id,
    })
}

fn sound_id(url: &Url) -> Option<&str> {
    match path_parts(url).as_slice() {
        [.., "sound", id] | [.., "sound", id, _] => Some(id),
        _ => None,
    }
}

impl LinkReader for Voicemod {
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "tuna.voicemod.net") && sound_id(url).is_some()
    }

    fn read<'a>(&'a self, ctx: &'a Context, url: &'a Url, _: Counter<'a>) -> Task<'a, LinkImport> {
        Box::pin(async move {
            let id = sound_id(url).ok_or(SourceError::NotFound)?;
            let answer = ctx
                .http
                .json(&with_query(&format!("{API}/{id}"), &[]))
                .await?;
            let hit = parse_sound(&answer).ok_or(SourceError::NotFound)?;
            Ok(LinkImport::single(NAME, hit))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_sounds() {
        let mut sound = json!({
            "id": "abc", "title": "Horn", "owner": { "name": "Someone" }, "dmca": false,
            "path": "https://files.example/abc.mp3", "properties": { "duration": 1500 }
        });
        let hit = parse_sound(&sound).unwrap();
        assert_eq!(hit.duration, Some(1.5));
        assert_eq!(hit.page_url, "https://tuna.voicemod.net/sound/abc");
        sound["dmca"] = true.into();
        assert!(parse_sound(&sound).is_none());
    }

    #[test]
    fn reads_links() {
        let id = |link: &str| sound_id(&Url::parse(link).unwrap()).map(str::to_owned);
        assert_eq!(
            id("https://tuna.voicemod.net/sound/abc").as_deref(),
            Some("abc")
        );
        assert_eq!(
            id("https://tuna.voicemod.net/es/sound/abc/horn").as_deref(),
            Some("abc")
        );
        assert_eq!(id("https://tuna.voicemod.net/create"), None);
    }
}
