use reqwest::Url;
use serde_json::Value;

use super::{
    host_is, list_at, number_at, path_parts, text_at, with_query, Context, Counter, LinkReader,
    Site, Task,
};
use crate::text::{percent_decode, plain, without_extension, words};
use crate::{LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "Wikimedia Commons";
const API: &str = "https://commons.wikimedia.org/w/api.php";
const PAGE_SIZE: u32 = 30;
/// Uncompressed files above this are swapped for the MP3 Wikimedia makes of every upload.
const LARGE_FILE: f64 = 8.0 * 1024.0 * 1024.0;

pub(super) struct Wikimedia;

impl Site for Wikimedia {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::Wikimedia,
            name: NAME,
            needs_tools: false,
            has_trending: false,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            let everywhere = format!("filetype:audio {query}");
            let answer = match find(ctx, &everywhere, page).await {
                // On a bad day the search server turns away every other request, but it always
                // has time for searches limited to titles.
                Err(SourceError::Timeout) => {
                    let words = words(query).into_iter();
                    let in_title = words.map(|word| format!(" intitle:{word}"));
                    let in_title: String = in_title.collect();
                    find(ctx, &format!("filetype:audio{in_title}"), page).await?
                }
                result => result?,
            };
            let mut files: Vec<&Value> = list_at(&answer, "/query/pages").iter().collect();
            files.sort_by_key(|file| file["index"].as_u64());
            Ok(SearchPage {
                hits: files.into_iter().filter_map(parse_file).collect(),
                next: answer.pointer("/continue/gsroffset").map(|_| page + 1),
            })
        })
    }
}

async fn find(ctx: &Context, search: &str, page: u32) -> Result<Value, SourceError> {
    let limit = PAGE_SIZE.to_string();
    let offset = (page - 1).saturating_mul(PAGE_SIZE).to_string();
    let request = [
        ("generator", "search"),
        ("gsrsearch", search),
        ("gsrnamespace", "6"),
        ("gsrlimit", &limit),
        ("gsroffset", &offset),
    ];
    call(ctx, &request).await
}

async fn call(ctx: &Context, request: &[(&str, &str)]) -> Result<Value, SourceError> {
    let mut query = vec![
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("prop", "imageinfo"),
        ("iiprop", "url|mime|size|extmetadata"),
        ("iiextmetadatafilter", "Artist|LicenseShortName"),
    ];
    query.extend(request);
    let url = with_query(API, &query);
    let answer = ctx.http.json(&url).await?;
    match text_at(&answer, "/error/code") {
        Some(code) if code.contains("too-busy") => Err(SourceError::Timeout),
        Some(code) => Err(SourceError::Other(code)),
        None => Ok(answer),
    }
}

fn parse_file(file: &Value) -> Option<SoundHit> {
    let info = file.pointer("/imageinfo/0")?;
    if info["mime"].as_str()?.contains("midi") {
        return None;
    }
    let mut audio = Url::parse(info["url"].as_str()?).ok()?;
    audio.set_query(None);
    if number_at(info, "/size").unwrap_or(0.0) > LARGE_FILE {
        audio = mp3_version(&audio).unwrap_or(audio);
    }
    let name = file["title"].as_str()?;
    let author = text_at(info, "/extmetadata/Artist/value").map(|html| plain(&html));
    Some(SoundHit {
        source: SourceId::Wikimedia,
        id: file["pageid"].as_u64()?.to_string(),
        title: without_extension(name.trim_start_matches("File:")).to_owned(),
        author: author.filter(|author| !author.is_empty()),
        duration: number_at(info, "/duration").map(|seconds| seconds as f32),
        page_url: text_at(info, "/descriptionurl")?,
        audio_url: Some(audio.into()),
        thumbnail: None,
        license: text_at(info, "/extmetadata/LicenseShortName/value"),
    })
}

/// `/commons/1/1b/A.wav` is also at `/commons/transcoded/1/1b/A.wav/A.wav.mp3`.
fn mp3_version(original: &Url) -> Option<Url> {
    let path = original.path();
    let rest = path.strip_prefix("/wikipedia/commons/")?;
    let file = rest.rsplit('/').next()?;
    if file.to_ascii_lowercase().ends_with(".mp3") {
        return None;
    }
    let mut url = original.clone();
    url.set_path(&format!("/wikipedia/commons/transcoded/{rest}/{file}.mp3"));
    Some(url)
}

impl LinkReader for Wikimedia {
    fn accepts(&self, url: &Url) -> bool {
        let parts = path_parts(url);
        let is_wiki = host_is(url, "wikimedia.org") || host_is(url, "wikipedia.org");
        is_wiki && matches!(parts.as_slice(), ["wiki", name] if name.contains(':'))
    }

    fn read<'a>(&'a self, ctx: &'a Context, url: &'a Url, _: Counter<'a>) -> Task<'a, LinkImport> {
        Box::pin(async move {
            let name = path_parts(url).last().map(|name| percent_decode(name));
            let name = name.unwrap_or_default();
            // Other wikis translate the "File" part.
            let name = name.split_once(':').map_or(name.as_str(), |(_, file)| file);
            let title = format!("File:{name}");
            let answer = call(ctx, &[("titles", &title)]).await?;
            let hit = answer.pointer("/query/pages/0").and_then(parse_file);
            Ok(LinkImport::single(NAME, hit.ok_or(SourceError::NotFound)?))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn file(size: u32, mime: &str) -> Value {
        json!({
            "pageid": 7, "title": "File:Rain storm.wav",
            "imageinfo": [{
                "size": size, "mime": mime, "duration": 3.5,
                "url": "https://upload.wikimedia.org/wikipedia/commons/1/1b/Rain_storm.wav?utm=x",
                "descriptionurl": "https://commons.wikimedia.org/wiki/File:Rain_storm.wav",
                "extmetadata": {
                    "Artist": { "value": "<a href=\"x\">Some &amp; one</a>" },
                    "LicenseShortName": { "value": "CC0" }
                }
            }]
        })
    }

    #[test]
    fn parses_files() {
        let hit = parse_file(&file(1000, "audio/wav")).unwrap();
        assert_eq!(hit.title, "Rain storm");
        assert_eq!(hit.author.as_deref(), Some("Some & one"));
        assert_eq!(
            hit.audio_url.as_deref(),
            Some("https://upload.wikimedia.org/wikipedia/commons/1/1b/Rain_storm.wav")
        );
        assert!(parse_file(&file(1000, "audio/midi")).is_none());
    }

    #[test]
    fn takes_the_mp3_of_large_files() {
        let hit = parse_file(&file(90_000_000, "audio/wav")).unwrap();
        let expected = "https://upload.wikimedia.org/wikipedia/commons/transcoded/1/1b/Rain_storm.wav/Rain_storm.wav.mp3";
        assert_eq!(hit.audio_url.as_deref(), Some(expected));
    }
}
