use reqwest::Url;
use serde_json::{json, Value};

use super::{
    host_is, list_at, number_at, seconds_from_ms, text_at, with_query, Context, Counter,
    LinkReader, Site, Task,
};
use crate::net::parse_public;
use crate::{ImportTrack, LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "BBC Sound Effects";
const SEARCH: &str = "https://sound-effects-api.bbcrewind.co.uk/api/sfx/search";
const MEDIA: &str = "https://sound-effects-media.bbcrewind.co.uk/mp3";
const PAGE: &str = "https://sound-effects.bbcrewind.co.uk/search";
const LICENSE: &str = "RemArc (personal, educational or research use)";
const PAGE_SIZE: u32 = 20;

pub(super) struct Bbc;

impl Site for Bbc {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::Bbc,
            name: NAME,
            needs_tools: false,
            has_trending: false,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            // Despite the name, this counts pages and not results.
            let from = page - 1;
            let body = json!({ "criteria": { "from": from, "size": PAGE_SIZE, "query": query } });
            let answer = ctx.http.post(&parse_public(SEARCH)?, &body).await?;
            if !answer["results"].is_array() {
                return Err(SourceError::Changed(NAME.into()));
            }
            let hits = list_at(&answer, "/results").iter().filter_map(parse_effect);
            let total = number_at(&answer, "/total").unwrap_or(0.0) as u32;
            Ok(SearchPage {
                hits: hits.collect(),
                next: (page.saturating_mul(PAGE_SIZE) < total).then_some(page + 1),
            })
        })
    }
}

fn parse_effect(effect: &Value) -> Option<SoundHit> {
    let id = text_at(effect, "/id")?;
    // The id ends up in the path of the audio file.
    if !id
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return None;
    }
    Some(SoundHit {
        source: SourceId::Bbc,
        title: text_at(effect, "/description").unwrap_or_else(|| id.clone()),
        author: Some("BBC".into()),
        duration: number_at(effect, "/duration").map(seconds_from_ms),
        page_url: with_query(PAGE, &[("q", &id)]).into(),
        audio_url: Some(format!("{MEDIA}/{id}.mp3")),
        thumbnail: None,
        license: Some(LICENSE.into()),
        id,
    })
}

impl LinkReader for Bbc {
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "sound-effects.bbcrewind.co.uk")
    }

    /// The site only has links to searches; one for an id has a single result.
    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport> {
        Box::pin(async move {
            let query = url.query_pairs().find(|(key, _)| key == "q");
            let query = query
                .ok_or_else(|| SourceError::Unsupported("this page".into()))?
                .1;
            let page = self.search(ctx, &query, 1).await?;
            found(page.hits.len());
            let mut hits = page.hits;
            match hits.len() {
                0 => Err(SourceError::NotFound),
                1 => Ok(LinkImport::single(NAME, hits.remove(0))),
                _ => {
                    let tracks: Vec<ImportTrack> = hits.into_iter().map(Into::into).collect();
                    Ok(LinkImport {
                        truncated: page.next.is_some(),
                        ..LinkImport::playlist(NAME, query.into_owned(), tracks)
                    })
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_effects() {
        let effect = json!({ "id": "0701", "description": "Rain on a roof.", "duration": 72300.0 });
        let hit = parse_effect(&effect).unwrap();
        assert_eq!(hit.duration, Some(72.3));
        assert!(hit.audio_url.unwrap().ends_with("/mp3/0701.mp3"));
        assert!(parse_effect(&json!({ "id": "../x" })).is_none());
    }
}
