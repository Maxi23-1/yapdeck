//! The Internet Archive groups files into items. Search finds items; the files of one are only
//! looked up when it is downloaded or its link is pasted.

use reqwest::Url;
use serde_json::Value;

use super::{
    host_is, list_at, path_parts, text_at, with_query, Audio, Context, Counter, LinkReader, Site,
    Task,
};
use crate::net::parse_public;
use crate::text::{parse_clock, without_extension};
use crate::ytdlp::MAX_AUDIO_BYTES;
use crate::{ImportTrack, LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "Internet Archive";
const PAGE_SIZE: u32 = 30;

pub(super) struct Archive;

impl Site for Archive {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::Archive,
            name: NAME,
            needs_tools: false,
            has_trending: false,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            let words = search_words(query);
            if words.is_empty() {
                return Ok(SearchPage::default());
            }
            // Matches in descriptions are mostly podcasts that mention the word in passing.
            let in_title = query_items(ctx, &format!("title:({words})"), page).await?;
            if in_title.hits.is_empty() && page == 1 {
                return query_items(ctx, &format!("({words})"), page).await;
            }
            Ok(in_title)
        })
    }

    fn locate<'a>(&'a self, ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(async move {
            let audio = match &hit.audio_url {
                Some(link) => link.clone(),
                None => {
                    let item = load_item(ctx, &hit.id).await?;
                    let smallest = files(&item).min_by_key(|file| file.preference());
                    let file = smallest.ok_or(SourceError::NotFound)?;
                    file_url(&hit.id, file.name)?.into()
                }
            };
            Ok(Audio::Http(parse_public(&audio)?))
        })
    }
}

async fn query_items(ctx: &Context, words: &str, page: u32) -> Result<SearchPage, SourceError> {
    // Whole concerts and audiobooks are over the size limit and only bury the rest.
    let query = format!("{words} AND mediatype:audio AND item_size:[1 TO {MAX_AUDIO_BYTES}]");
    let url = with_query(
        "https://archive.org/advancedsearch.php",
        &[
            ("q", &query),
            ("fl[]", "identifier"),
            ("fl[]", "title"),
            ("fl[]", "creator"),
            ("fl[]", "licenseurl"),
            ("sort[]", "downloads desc"),
            ("rows", &PAGE_SIZE.to_string()),
            ("page", &page.to_string()),
            ("output", "json"),
        ],
    );
    let answer = ctx.http.json(&url).await?;
    if !answer["response"].is_object() {
        return Err(SourceError::Changed(NAME.into()));
    }
    let total = answer.pointer("/response/numFound").and_then(Value::as_u64);
    let seen = u64::from(page) * u64::from(PAGE_SIZE);
    let items = list_at(&answer, "/response/docs").iter();
    Ok(SearchPage {
        hits: items.filter_map(parse_item).collect(),
        next: (seen < total.unwrap_or(0)).then_some(page + 1),
    })
}

/// Keeps the words and drops everything that has a meaning in the query language.
fn search_words(query: &str) -> String {
    let words = query.split(|c: char| !c.is_alphanumeric() && c != '\'');
    let words = words.map(|word| word.trim_matches('\'').to_lowercase());
    words
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A field holds one value or a list of them.
fn first_text(value: &Value, field: &str) -> Option<String> {
    text_at(value, &format!("/{field}")).or_else(|| text_at(value, &format!("/{field}/0")))
}

fn parse_item(item: &Value) -> Option<SoundHit> {
    let id = text_at(item, "/identifier")?;
    Some(SoundHit {
        source: SourceId::Archive,
        title: first_text(item, "title").unwrap_or_else(|| id.clone()),
        author: first_text(item, "creator"),
        duration: None,
        page_url: format!("https://archive.org/details/{id}"),
        audio_url: None,
        thumbnail: Some(format!("https://archive.org/services/img/{id}")),
        license: first_text(item, "licenseurl"),
        id,
    })
}

async fn load_item(ctx: &Context, id: &str) -> Result<Value, SourceError> {
    let mut url = parse_public("https://archive.org/metadata/")?;
    push_parts(&mut url, [id]);
    let item = ctx.http.json(&url).await?;
    // Unknown items are an empty object, not a 404.
    if item["files"].is_array() {
        Ok(item)
    } else {
        Err(SourceError::NotFound)
    }
}

struct AudioFile<'a> {
    name: &'a str,
    original: &'a str,
    title: Option<String>,
    duration: Option<f32>,
    size: u64,
    rank: usize,
}

impl AudioFile<'_> {
    fn preference(&self) -> (usize, u64) {
        (self.rank, self.size)
    }
}

/// Playable files within the size limit.
fn files(item: &Value) -> impl Iterator<Item = AudioFile<'_>> {
    const FORMATS: [&str; 6] = ["mp3", "m4a", "ogg", "opus", "flac", "wav"];
    list_at(item, "/files").iter().filter_map(|file| {
        let name = file["name"].as_str()?;
        let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
        let size = file["size"].as_str().and_then(|size| size.parse().ok())?;
        let is_open = file["private"] != "true";
        (is_open && (1..=MAX_AUDIO_BYTES).contains(&size)).then_some(())?;
        Some(AudioFile {
            name,
            original: file["original"].as_str().unwrap_or(name),
            title: text_at(file, "/title"),
            duration: file["length"].as_str().and_then(parse_clock),
            size,
            rank: FORMATS.iter().position(|format| *format == extension)?,
        })
    })
}

fn file_url(id: &str, name: &str) -> Result<Url, SourceError> {
    let mut url = parse_public("https://archive.org/download/")?;
    push_parts(&mut url, std::iter::once(id).chain(name.split('/')));
    Ok(url)
}

fn push_parts<'a>(url: &mut Url, parts: impl IntoIterator<Item = &'a str>) {
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty().extend(parts);
    }
}

/// One hit per recording, in the best format there is of it.
fn tracks(id: &str, item: &Value) -> Vec<SoundHit> {
    let mut best: Vec<AudioFile> = Vec::new();
    for file in files(item) {
        match best
            .iter_mut()
            .find(|known| known.original == file.original)
        {
            Some(known) if file.preference() < known.preference() => *known = file,
            Some(_) => {}
            None => best.push(file),
        }
    }
    let metadata = &item["metadata"];
    let hits = best.into_iter().filter_map(|file| {
        let name = file.name.rsplit('/').next().unwrap_or(file.name);
        Some(SoundHit {
            id: format!("{id}/{}", file.name),
            title: file
                .title
                .unwrap_or_else(|| without_extension(name).to_owned()),
            duration: file.duration,
            audio_url: Some(file_url(id, file.name).ok()?.into()),
            ..parse_item(metadata)?
        })
    });
    hits.collect()
}

impl LinkReader for Archive {
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "archive.org") && matches!(path_parts(url).as_slice(), ["details", _, ..])
    }

    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport> {
        Box::pin(async move {
            let id = path_parts(url)[1];
            let item = load_item(ctx, id).await?;
            let mut hits = tracks(id, &item);
            found(hits.len());
            match hits.len() {
                0 => Err(SourceError::Unsupported("no audio in this item".into())),
                1 => Ok(LinkImport::single(NAME, hits.remove(0))),
                _ => {
                    let title = first_text(&item["metadata"], "title");
                    let tracks: Vec<ImportTrack> = hits.into_iter().map(Into::into).collect();
                    let title = title.unwrap_or_else(|| id.to_owned());
                    Ok(LinkImport::playlist(NAME, title, tracks))
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn neutralises_the_query_language() {
        assert_eq!(
            search_words("  Air-horn: (loud) OR title:x* "),
            "air horn loud or title x"
        );
        assert_eq!(search_words("don't \"stop\""), "don't stop");
        assert_eq!(search_words("*:*"), "");
    }

    #[test]
    fn picks_one_file_per_recording() {
        let item = json!({
            "metadata": { "identifier": "set", "title": ["Set", "Other"], "creator": "Someone" },
            "files": [
                { "name": "one.flac", "source": "original", "size": "900", "length": "61.5" },
                { "name": "one.mp3", "original": "one.flac", "size": "300", "length": "01:01" },
                { "name": "disc 1/two#.mp3", "size": "200", "title": "Second" },
                { "name": "huge.wav", "size": "99999999999" },
                { "name": "locked.mp3", "size": "10", "private": "true" },
                { "name": "cover.jpg", "size": "10" }
            ]
        });
        let hits = tracks("set", &item);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].title, "one");
        assert_eq!(hits[0].duration, Some(61.0));
        assert_eq!(
            hits[0].audio_url.as_deref(),
            Some("https://archive.org/download/set/one.mp3")
        );
        assert_eq!(hits[1].title, "Second");
        assert_eq!(
            hits[1].audio_url.as_deref(),
            Some("https://archive.org/download/set/disc%201/two%23.mp3")
        );
        assert_eq!(
            files(&item)
                .min_by_key(|file| file.preference())
                .unwrap()
                .size,
            200
        );
    }
}
