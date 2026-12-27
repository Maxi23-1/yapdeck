//! Talks to the same service as SoundCloud's website. It wants the public id that the site hands
//! to every visitor, which is read from the home page and kept until it is refused.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use futures_util::{stream, StreamExt, TryStreamExt};
use reqwest::Url;
use serde_json::Value;

use super::{
    direct, host_is, is_final, list_at, number_at, seconds_from_ms, text_at, Audio, Context,
    Counter, LinkReader, Site, Task,
};
use crate::net::{parse_public, Cache};
use crate::{ImportTrack, LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "SoundCloud";
const HOME: &str = "https://soundcloud.com/";
const API: &str = "https://api-v2.soundcloud.com/";
/// Large, because many results are previews that get left out.
const PAGE_SIZE: u32 = 50;
const MAX_EMPTY_PAGES: usize = 3;
const MAX_SET: usize = 500;
const LOOKUP_SIZE: usize = 50;
const LOOKUPS_AT_ONCE: usize = 4;
const CLIENT_ID_CHARS: usize = 32;

pub(crate) struct Session {
    client_id: Mutex<Option<String>>,
    /// Remembers the id between runs, which saves the first search most of a second.
    file: PathBuf,
    /// Tracks as the service described them, by id. Saves a request per download.
    tracks: Cache<String, Value>,
}

impl Session {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            client_id: Mutex::new(None),
            file: folder.join("soundcloud-id.txt"),
            tracks: Cache::new(500, Duration::from_secs(1800)),
        }
    }

    fn known_id(&self) -> Option<String> {
        let mut known = self.client_id.lock().unwrap_or_else(|e| e.into_inner());
        if known.is_none() {
            let saved = std::fs::read_to_string(&self.file).ok();
            *known = saved.filter(|id| is_client_id(id));
        }
        known.clone()
    }

    fn keep_id(&self, id: &str) {
        *self.client_id.lock().unwrap_or_else(|e| e.into_inner()) = Some(id.to_owned());
        // Only a shortcut for next time, so failing to write it does not matter.
        if let Some(folder) = self.file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(&self.file, id);
    }
}

pub(super) struct SoundCloud;

impl Site for SoundCloud {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::SoundCloud,
            name: NAME,
            has_trending: false,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            for page in (page..).take(MAX_EMPTY_PAGES) {
                let offset = ((page - 1) * PAGE_SIZE).to_string();
                let limit = PAGE_SIZE.to_string();
                let query = [("q", query), ("limit", &limit), ("offset", &offset)];
                let answer = api(ctx, "search/tracks", &query).await?;
                if !answer["collection"].is_array() {
                    return Err(SourceError::Changed(NAME.into()));
                }
                let hits = keep(ctx, list_at(&answer, "/collection"));
                let next = answer["next_href"].is_string().then_some(page + 1);
                if !hits.is_empty() || next.is_none() {
                    return Ok(SearchPage { hits, next });
                }
            }
            Ok(SearchPage::default())
        })
    }

    fn locate<'a>(&'a self, ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(async move {
            let page = parse_public(&hit.page_url)?;
            if !host_is(&page, "soundcloud.com") {
                return Err(SourceError::NotFound);
            }
            match files(ctx, &hit.id).await {
                Ok(urls) => Ok(Audio::Pieces {
                    urls,
                    page,
                    visitor: None,
                }),
                Err(error) if is_final(&error) => Err(error),
                Err(error) => Ok(Audio::YtDlp {
                    page,
                    because: Some(error),
                }),
            }
        })
    }
}

async fn api(ctx: &Context, path: &str, query: &[(&str, &str)]) -> Result<Value, SourceError> {
    let mut address = Url::parse(API)
        .and_then(|base| base.join(path))
        .map_err(|_| SourceError::NotFound)?;
    address.query_pairs_mut().extend_pairs(query);
    signed(ctx, &address).await
}

/// Asks with the public id. A refusal usually means that it expired.
async fn signed(ctx: &Context, address: &Url) -> Result<Value, SourceError> {
    let ask = |id: String| {
        let mut address = address.clone();
        address.query_pairs_mut().append_pair("client_id", &id);
        async move { ctx.http.json(&address).await }
    };
    if let Some(id) = ctx.soundcloud.known_id() {
        match ask(id).await {
            Err(SourceError::Blocked) => {}
            result => return result,
        }
    }
    let id = fresh_id(ctx).await?;
    ctx.soundcloud.keep_id(&id);
    ask(id).await
}

async fn fresh_id(ctx: &Context) -> Result<String, SourceError> {
    let page = ctx.http.text(&parse_public(HOME)?).await?;
    if let Some(id) = id_after(&page, r#""apiClient","data":{"id":""#) {
        return Ok(id);
    }
    // Before that it was only found in one of the last scripts of the page.
    let scripts = page.split("<script").skip(1).filter_map(|tag| {
        let link = tag.split_once("src=\"")?.1.split('"').next()?;
        parse_public(link)
            .ok()
            .filter(|url| host_is(url, "sndcdn.com"))
    });
    for script in scripts.collect::<Vec<_>>().iter().rev() {
        if let Some(id) = id_after(&ctx.http.text(script).await?, "client_id:\"") {
            return Ok(id);
        }
    }
    Err(SourceError::Changed(NAME.into()))
}

fn id_after(text: &str, mark: &str) -> Option<String> {
    text.split(mark)
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .find(|id| is_client_id(id))
        .map(str::to_owned)
}

fn is_client_id(text: &str) -> bool {
    text.len() == CLIENT_ID_CHARS && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Turns tracks into hits and remembers them for the download.
fn keep(ctx: &Context, tracks: &[Value]) -> Vec<SoundHit> {
    let hits = tracks.iter().filter_map(|track| {
        let hit = parse_track(track)?;
        ctx.soundcloud.tracks.put(hit.id.clone(), track.clone());
        Some(hit)
    });
    hits.collect()
}

/// `None` for tracks that cannot be had in full.
fn parse_track(track: &Value) -> Option<SoundHit> {
    if matches!(track["policy"].as_str(), Some("SNIP" | "BLOCK")) {
        return None;
    }
    let image = text_at(track, "/artwork_url").or_else(|| text_at(track, "/user/avatar_url"));
    let duration = number_at(track, "/full_duration").or_else(|| number_at(track, "/duration"));
    Some(SoundHit {
        source: SourceId::SoundCloud,
        id: track["id"].as_u64()?.to_string(),
        title: text_at(track, "/title")?,
        author: text_at(track, "/user/username"),
        duration: duration.map(seconds_from_ms),
        page_url: text_at(track, "/permalink_url")?,
        audio_url: None,
        thumbnail: image.map(|image| image.replace("-large.", "-t300x300.")),
        license: text_at(track, "/license").filter(|license| license != "all-rights-reserved"),
    })
}

/// Addresses that make up the audio of a track, in order.
async fn files(ctx: &Context, id: &str) -> Result<Vec<Url>, SourceError> {
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(SourceError::Changed(NAME.into()));
    }
    if let Some(known) = ctx.soundcloud.tracks.get(&id.to_owned()) {
        match files_of(ctx, &known).await {
            // The permission that came with the search result may have expired.
            Err(SourceError::Blocked | SourceError::NotFound) => {}
            result => return result,
        }
    }
    let track = api(ctx, &format!("tracks/{id}"), &[]).await?;
    files_of(ctx, &track).await
}

async fn files_of(ctx: &Context, track: &Value) -> Result<Vec<Url>, SourceError> {
    let (address, is_playlist) = pick_format(track)?;
    let mut address = parse_public(&address)?;
    if let Some(permission) = text_at(track, "/track_authorization") {
        address
            .query_pairs_mut()
            .append_pair("track_authorization", &permission);
    }
    let answer = signed(ctx, &address).await?;
    let link = text_at(&answer, "/url").ok_or_else(|| SourceError::Changed(NAME.into()))?;
    let link = parse_public(&link)?;
    if !is_playlist {
        return Ok(vec![link]);
    }
    let list = ctx.http.text(&link).await?;
    parse_pieces(&list, &link)
}

/// Address of the best version we can play, and whether it leads to a list of pieces.
fn pick_format(track: &Value) -> Result<(String, bool), SourceError> {
    let formats = list_at(track, "/media/transcodings");
    if formats.is_empty() {
        return Err(SourceError::Changed(NAME.into()));
    }
    let whole = formats.iter().filter(|format| format["snipped"] != true);
    let best = whole
        .filter_map(|format| {
            let preset = format["preset"].as_str()?;
            let is_list = match format.pointer("/format/protocol")?.as_str()? {
                "progressive" => false,
                "hls" => true,
                // The others are encrypted.
                _ => return None,
            };
            let rank = match (preset.split('_').next()?, is_list) {
                ("mp3", false) => 3,
                ("aac", _) if preset.contains("160") => 2,
                ("aac", _) => 1,
                ("mp3", true) => 0,
                _ => return None,
            };
            Some((rank, text_at(format, "/url")?, is_list))
        })
        .max_by_key(|(rank, ..)| *rank);
    best.map(|(_, url, is_list)| (url, is_list))
        .ok_or_else(|| SourceError::Unsupported("protected content".into()))
}

/// Reads an HLS list: the header, if there is one, and then every piece.
fn parse_pieces(list: &str, base: &Url) -> Result<Vec<Url>, SourceError> {
    let changed = || SourceError::Changed(NAME.into());
    let mut links = Vec::new();
    for line in list.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix("#EXT-X-MAP:") {
            let link = header.split_once("URI=\"").ok_or_else(changed)?.1;
            links.push(link.split('"').next().unwrap_or_default());
        } else if line.starts_with("#EXT-X-KEY:") && !line.contains("METHOD=NONE") {
            return Err(SourceError::Unsupported("protected content".into()));
        } else if line.starts_with("#EXT-X-STREAM-INF") || line.starts_with("#EXT-X-BYTERANGE") {
            return Err(changed());
        } else if !line.is_empty() && !line.starts_with('#') {
            links.push(line);
        }
    }
    if links.is_empty() {
        return Err(changed());
    }
    let whole = |link: &str| parse_public(base.join(link).map_err(|_| changed())?.as_str());
    links.into_iter().map(whole).collect()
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
            match read_directly(ctx, &url, found).await {
                Err(error) if !is_final(&error) => direct::with_ytdlp(ctx, &url, found).await,
                result => result,
            }
        })
    }
}

async fn read_directly(
    ctx: &Context,
    url: &Url,
    found: Counter<'_>,
) -> Result<LinkImport, SourceError> {
    let thing = api(ctx, "resolve", &[("url", url.as_str())]).await?;
    let (title, tracks, total) = match thing["kind"].as_str() {
        Some("track") => {
            let hit = keep(ctx, std::slice::from_ref(&thing)).pop();
            let preview = || SourceError::Unsupported("protected content".into());
            return Ok(LinkImport::single(NAME, hit.ok_or_else(preview)?));
        }
        Some("playlist") => {
            let tracks = fill_in(ctx, list_at(&thing, "/tracks"), found).await?;
            (text_at(&thing, "/title"), tracks, "/track_count")
        }
        Some("user") => {
            let path = format!("users/{}/tracks", thing["id"]);
            let answer = api(ctx, &path, &[("limit", "200")]).await?;
            let tracks = list_at(&answer, "/collection").to_vec();
            found(tracks.len());
            (text_at(&thing, "/username"), tracks, "/track_count")
        }
        _ => return Err(SourceError::Changed(NAME.into())),
    };
    let total = number_at(&thing, total).unwrap_or(0.0) as usize;
    let hits = keep(ctx, &tracks);
    if hits.is_empty() {
        return Err(SourceError::NotFound);
    }
    let hits: Vec<ImportTrack> = hits.into_iter().map(Into::into).collect();
    Ok(LinkImport {
        truncated: total > hits.len(),
        ..LinkImport::playlist(NAME, title.unwrap_or_else(|| NAME.to_owned()), hits)
    })
}

/// Sets describe their first tracks and only number the others.
async fn fill_in(
    ctx: &Context,
    tracks: &[Value],
    found: Counter<'_>,
) -> Result<Vec<Value>, SourceError> {
    let mut tracks = tracks[..tracks.len().min(MAX_SET)].to_vec();
    let missing = tracks.iter().filter(|track| track["title"].is_null());
    let missing: Vec<String> = missing.map(|track| track["id"].to_string()).collect();
    found(tracks.len() - missing.len());
    let lookups = missing.chunks(LOOKUP_SIZE).map(|ids| async move {
        let ids = ids.join(",");
        api(ctx, "tracks", &[("ids", &ids)]).await
    });
    let lookups: Vec<_> = lookups.collect();
    let mut lookups = stream::iter(lookups).buffer_unordered(LOOKUPS_AT_ONCE);
    while let Some(answer) = lookups.try_next().await? {
        for full in list_at(&answer, "") {
            let place = tracks.iter_mut().find(|track| track["id"] == full["id"]);
            if let Some(place) = place {
                *place = full.clone();
            }
        }
        found(
            tracks
                .iter()
                .filter(|track| !track["title"].is_null())
                .count(),
        );
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_a_track() {
        let mut track = json!({
            "id": 1, "title": "Horn", "user": { "username": "Someone" }, "duration": 2500,
            "full_duration": 2500, "permalink_url": "https://soundcloud.com/someone/horn",
            "license": "cc-by", "policy": "ALLOW",
            "artwork_url": "https://i1.sndcdn.com/a-large.jpg"
        });
        let hit = parse_track(&track).unwrap();
        assert_eq!((hit.id.as_str(), hit.duration), ("1", Some(2.5)));
        assert_eq!(hit.author.as_deref(), Some("Someone"));
        assert_eq!(hit.license.as_deref(), Some("cc-by"));
        assert!(hit.thumbnail.unwrap().ends_with("a-t300x300.jpg"));
        track["policy"] = "SNIP".into();
        assert!(parse_track(&track).is_none());
    }

    #[test]
    fn finds_the_public_id() {
        let id = "a1".repeat(16);
        let page = format!(r#"x"apiClient","data":{{"id":"{id}","isExpiring":true}}"#);
        let mark = r#""apiClient","data":{"id":""#;
        assert_eq!(id_after(&page, mark), Some(id));
        assert_eq!(id_after(r#"client_id:"short""#, "client_id:\""), None);
    }

    #[test]
    fn picks_what_we_can_play() {
        let format = |preset: &str, protocol: &str, snipped: bool| {
            json!({ "preset": preset, "format": { "protocol": protocol }, "snipped": snipped,
                    "url": format!("https://x/{preset}/{protocol}") })
        };
        let pick =
            |formats: Vec<Value>| pick_format(&json!({ "media": { "transcodings": formats } }));
        let aac = [("aac_96k", "hls"), ("aac_160k", "hls"), ("abr_sq", "hls")];
        let mut formats: Vec<Value> = aac.map(|(a, b)| format(a, b, false)).to_vec();
        assert_eq!(
            pick(formats.clone()).unwrap(),
            ("https://x/aac_160k/hls".into(), true)
        );
        formats.push(format("mp3_1_0", "progressive", false));
        assert!(!pick(formats).unwrap().1);
        for useless in [
            format("mp3_1_0", "progressive", true),
            format("aac_160k", "ctr-encrypted-hls", false),
        ] {
            assert!(matches!(
                pick(vec![useless]),
                Err(SourceError::Unsupported(_))
            ));
        }
    }

    #[test]
    fn reads_lists_of_pieces() {
        let base = Url::parse("https://cdn.example.com/a/list.m3u8?x=1").unwrap();
        let list = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4?t=1\"\n#EXTINF:10,\n\
                    https://cdn.example.com/b/1.m4s\n#EXTINF:3,\n2.m4s\n#EXT-X-ENDLIST\n";
        let links: Vec<String> = parse_pieces(list, &base)
            .unwrap()
            .iter()
            .map(Url::to_string)
            .collect();
        let expected = ["a/init.mp4?t=1", "b/1.m4s", "a/2.m4s"];
        assert_eq!(
            links,
            expected.map(|path| format!("https://cdn.example.com/{path}"))
        );
        let secret = "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\"\n1.m4s";
        assert!(matches!(
            parse_pieces(secret, &base),
            Err(SourceError::Unsupported(_))
        ));
        assert!(parse_pieces("#EXTM3U", &base).is_err());
        assert!(parse_pieces("http://127.0.0.1/1.m4s", &base).is_err());
    }
}
