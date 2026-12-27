//! Links, the world chart and search. The page of the embedded player carries the token that
//! Spotify gives to visitors without an account; the search of its website accepts it.

use std::sync::Mutex;

use reqwest::Url;
use serde_json::{json, Value};

use super::super::{
    host_is, list_at, number_at, seconds_from_ms, text_at, with_query, Audio, Context, Counter,
    LinkReader, Site, Task,
};
use super::{as_hit, join_names, kind_and_id, song_elsewhere};
use crate::text::between;
use crate::{ImportTrack, LinkImport, SearchPage, SoundHit, SourceError, SourceId, SourceInfo};

const NAME: &str = "Spotify";
const KINDS: [&str; 4] = ["playlist", "album", "track", "artist"];
/// The embedded player never lists more.
const EMBED_LIMIT: usize = 100;
/// Spotify's own playlist "Top 50 - Global".
const CHART: &str = "https://open.spotify.com/embed/playlist/37i9dQZEVXbMDoHDwVN2tF";
const API: &str = "https://api-partner.spotify.com/pathfinder/v1/query";
/// The site only answers queries it knows, by their hash. It replaces them now and then but keeps
/// accepting old ones for long. These all do the same search, newest first.
const SEARCHES: [&str; 3] = [
    "b02683192a98dde7966b5e6655a79eeb62713eab703eda9902c932818dd52751",
    "59ee4a659c32e9ad894a71308207594a65ba67bb6b632b183abe97303a51fa55",
    "16c02d6304f5f721fc2eb39dacf2361a4543815112506a9c05c9e0bc9733a679",
];
/// Describes songs given by address.
const LOOKUP: &str = "f952da037440f694cc6925b9e3f649d39077a744c4db7dfba01cb883723f4f77";
const RESULTS: usize = 40;
/// The search refuses to go further.
const MAX_RESULTS: usize = 1000;
const COVER_SIZE: u64 = 300;

/// The token of the last visit. It works for about an hour.
#[derive(Default)]
pub(crate) struct Session(Mutex<Option<String>>);

impl Session {
    fn token(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn keep(&self, token: Option<String>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = token;
    }
}

pub(in super::super) struct Spotify;

impl Site for Spotify {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: SourceId::Spotify,
            name: NAME,
            has_trending: true,
        }
    }

    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage> {
        Box::pin(search_songs(ctx, query, page))
    }

    fn trending<'a>(&'a self, ctx: &'a Context, page: u32) -> Task<'a, SearchPage> {
        Box::pin(async move {
            // The chart is a single page.
            if page > 1 {
                return Ok(SearchPage::default());
            }
            let mut hits = parse_chart(&open_chart(ctx).await?)?;
            add_covers(ctx, &mut hits).await;
            Ok(SearchPage { hits, next: None })
        })
    }

    fn locate<'a>(&'a self, ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(song_elsewhere(ctx, hit))
    }
}

fn changed() -> SourceError {
    SourceError::Changed(NAME.into())
}

async fn search_songs(ctx: &Context, query: &str, page: u32) -> Result<SearchPage, SourceError> {
    let end = page as usize * RESULTS;
    if end > MAX_RESULTS {
        return Ok(SearchPage::default());
    }
    for search in SEARCHES {
        let body = json!({
            "operationName": "searchTracks",
            "variables": { "searchTerm": query, "offset": end - RESULTS, "limit": RESULTS },
            "extensions": known_query(search)
        });
        match ask(ctx, &body).await {
            // How it says that it no longer knows the query.
            Err(error) if error == SourceError::from_status(412) => {}
            Err(error) => return Err(error),
            Ok(answer) => {
                let (hits, is_full) = parse_results(&answer).ok_or_else(changed)?;
                let next = (is_full && end + RESULTS <= MAX_RESULTS).then_some(page + 1);
                return Ok(SearchPage { hits, next });
            }
        }
    }
    Err(changed())
}

fn known_query(hash: &str) -> Value {
    json!({ "persistedQuery": { "version": 1, "sha256Hash": hash } })
}

/// Asks with the token of the last visit. A refusal usually means that it expired.
async fn ask(ctx: &Context, body: &Value) -> Result<Value, SourceError> {
    let api = with_query(API, &[]);
    if let Some(token) = ctx.spotify.token() {
        match ctx.http.post_as(&api, body, &token).await {
            Err(SourceError::Blocked) => {}
            result => return result,
        }
    }
    open_chart(ctx).await?;
    let token = ctx.spotify.token().ok_or_else(changed)?;
    ctx.http.post_as(&api, body, &token).await
}

/// Loads the page of the chart and keeps the token that comes with it.
async fn open_chart(ctx: &Context) -> Result<String, SourceError> {
    let page = ctx.http.text(&with_query(CHART, &[])).await?;
    let token = between(&page, "\"accessToken\":\"", "\"");
    ctx.spotify.keep(token.map(str::to_owned));
    Ok(page)
}

fn parse_chart(html: &str) -> Result<Vec<SoundHit>, SourceError> {
    let list = parse_entity(html)?;
    let songs = list_at(&list, "/trackList").iter();
    let hits: Vec<_> = songs
        .filter_map(|song| song_hit(song, parse_listed(song)?))
        .collect();
    if hits.is_empty() {
        return Err(changed());
    }
    Ok(hits)
}

/// Lists come without covers. They are nice to have, so failing to get them does not matter.
async fn add_covers(ctx: &Context, hits: &mut [SoundHit]) {
    let songs = hits.iter().map(|hit| format!("spotify:track:{}", hit.id));
    let songs: Vec<_> = songs.collect();
    let body = json!({ "variables": { "uris": songs }, "extensions": known_query(LOOKUP) });
    let Ok(answer) = ask(ctx, &body).await else {
        return;
    };
    let songs = list_at(&answer, "/data/lookupEntities").iter();
    let songs = songs.filter_map(|song| parse_song(song.pointer("/typedEntity/data")?));
    for song in songs {
        for hit in hits.iter_mut().filter(|hit| hit.id == song.id) {
            hit.thumbnail.clone_from(&song.thumbnail);
        }
    }
}

/// The songs, and whether there may be more. `None` when the answer has an unknown shape.
fn parse_results(answer: &Value) -> Option<(Vec<SoundHit>, bool)> {
    let items = answer.pointer("/data/searchV2/tracksV2/items")?;
    let items = items.as_array()?;
    let songs = items.iter().filter_map(|item| item.pointer("/item/data"));
    let hits = songs.filter_map(parse_song).collect();
    // The total it gives is a guess that grows from page to page.
    Some((hits, items.len() >= RESULTS))
}

fn parse_song(song: &Value) -> Option<SoundHit> {
    let covers = list_at(song, "/albumOfTrack/coverArt/sources");
    let fits = |cover: &&Value| cover["height"].as_u64() == Some(COVER_SIZE);
    let cover = covers.iter().find(fits).or(covers.first());
    let track = ImportTrack {
        title: text_at(song, "/name")?,
        artist: join_names(list_at(song, "/artists/items"), "/profile/name"),
        duration: number_at(song, "/duration/totalMilliseconds").map(seconds_from_ms),
        thumbnail: cover.and_then(|cover| text_at(cover, "/url")),
        hit: None,
    };
    song_hit(song, track)
}

/// `None` for anything that is not a song, such as an episode.
fn song_hit(song: &Value, track: ImportTrack) -> Option<SoundHit> {
    let address = text_at(song, "/uri")?;
    let id = address.strip_prefix("spotify:track:")?;
    let page = format!("https://open.spotify.com/track/{id}");
    Some(as_hit(SourceId::Spotify, id.to_owned(), page, track))
}

impl LinkReader for Spotify {
    fn accepts(&self, url: &Url) -> bool {
        host_is(url, "spotify.com") || host_is(url, "spotify.link")
    }

    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport> {
        Box::pin(async move {
            let url = match kind_and_id(url, &KINDS) {
                Some(_) => url.clone(),
                None => ctx.http.open(url).await?.url().clone(),
            };
            let (kind, id) = kind_and_id(&url, &KINDS)
                .ok_or_else(|| SourceError::Unsupported("this Spotify page".into()))?;
            let page = with_query(&format!("https://open.spotify.com/embed/{kind}/{id}"), &[]);
            let import = parse_page(&ctx.http.text(&page).await?)?;
            found(import.tracks.len());
            Ok(import)
        })
    }
}

/// What the embedded player shows: a song or a list of them.
fn parse_entity(html: &str) -> Result<Value, SourceError> {
    let data = between(
        html,
        "<script id=\"__NEXT_DATA__\" type=\"application/json\">",
        "</script>",
    );
    let data: Value = serde_json::from_str(data.ok_or_else(changed)?).map_err(|_| changed())?;
    let props = &data["props"]["pageProps"];
    if props["status"].as_u64() == Some(404) {
        return Err(SourceError::NotFound);
    }
    let entity = props.pointer("/state/data/entity");
    entity.cloned().ok_or_else(changed)
}

/// A song of a list.
fn parse_listed(song: &Value) -> Option<ImportTrack> {
    Some(ImportTrack {
        title: text_at(song, "/title")?,
        // Artists are joined with a comma and a non-breaking space.
        artist: text_at(song, "/subtitle").map(|artists| artists.replace('\u{a0}', " ")),
        duration: number_at(song, "/duration").map(seconds_from_ms),
        thumbnail: None,
        hit: None,
    })
}

fn parse_page(html: &str) -> Result<LinkImport, SourceError> {
    let entity = &parse_entity(html)?;
    let title = text_at(entity, "/title").ok_or_else(changed)?;
    let cover = text_at(entity, "/coverArt/sources/0/url")
        .or_else(|| text_at(entity, "/visualIdentity/image/0/url"));

    if entity["type"] == "track" {
        let track = ImportTrack {
            title,
            artist: join_names(list_at(entity, "/artists"), "/name"),
            duration: number_at(entity, "/duration").map(seconds_from_ms),
            thumbnail: cover,
            hit: None,
        };
        return Ok(LinkImport::single(NAME, track));
    }
    let is_album = entity["type"] == "album";
    let tracks = list_at(entity, "/trackList").iter().filter_map(|song| {
        Some(ImportTrack {
            thumbnail: cover.clone().filter(|_| is_album),
            ..parse_listed(song)?
        })
    });
    let tracks: Vec<_> = tracks.collect();
    Ok(LinkImport {
        truncated: tracks.len() >= EMBED_LIMIT,
        thumbnail: cover.clone(),
        ..LinkImport::playlist(NAME, title, tracks)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(entity: Value) -> String {
        let data =
            json!({ "props": { "pageProps": { "state": { "data": { "entity": entity } } } } });
        format!("<script id=\"__NEXT_DATA__\" type=\"application/json\">{data}</script>")
    }

    #[test]
    fn parses_playlists_and_tracks() {
        let song = json!({ "title": "Song", "subtitle": "A,\u{a0}B", "duration": 1500 });
        let short = page(json!({ "type": "playlist", "title": "List", "trackList": [song] }));
        let import = parse_page(&short).unwrap();
        assert_eq!(import.tracks[0].artist.as_deref(), Some("A, B"));
        assert_eq!(import.tracks[0].duration, Some(1.5));
        assert!(!import.truncated);

        let full = page(json!({ "type": "playlist", "title": "L", "trackList": vec![song; 100] }));
        assert!(parse_page(&full).unwrap().truncated);

        let track = page(json!({
            "type": "track", "title": "Song", "duration": 2000,
            "artists": [{ "name": "A" }, { "name": "B" }]
        }));
        assert_eq!(
            parse_page(&track).unwrap().tracks[0].artist.as_deref(),
            Some("A, B")
        );
    }

    #[test]
    fn parses_the_chart() {
        let song = json!({ "uri": "spotify:track:2FRnf9qhLbvw8fu4IBXx78", "duration": 262960,
                           "title": "Last Christmas", "subtitle": "Wham!" });
        let episode = json!({ "uri": "spotify:episode:1", "title": "Talk" });
        let chart = json!({ "type": "playlist", "title": "Top 50", "trackList": [song, episode] });
        let hits = parse_chart(&page(chart)).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "2FRnf9qhLbvw8fu4IBXx78");
        assert_eq!(hits[0].author.as_deref(), Some("Wham!"));
        let empty = page(json!({ "type": "playlist", "title": "Top 50", "trackList": [] }));
        assert_eq!(parse_chart(&empty), Err(changed()));
    }

    #[test]
    fn parses_search_results() {
        let answer = json!({ "data": { "searchV2": { "tracksV2": { "totalCount": 53, "items": [
            { "item": { "__typename": "TrackResponseWrapper", "data": {
                "uri": "spotify:track:0DiWol3AO6WpXZgp0goxAV",
                "name": "One More Time",
                "artists": { "items": [{ "profile": { "name": "Daft Punk" } },
                                       { "profile": { "name": "Romanthony" } }] },
                "duration": { "totalMilliseconds": 320357 },
                "albumOfTrack": { "coverArt": { "sources": [
                    { "height": 64, "url": "https://i.scdn.co/image/small" },
                    { "height": 300, "url": "https://i.scdn.co/image/medium" }] } }
            } } },
            { "item": { "__typename": "NotFound", "data": {} } }
        ] } } } });
        let (hits, is_full) = parse_results(&answer).unwrap();
        assert!(!is_full);
        assert_eq!(hits.len(), 1);
        let hit = &hits[0];
        assert_eq!(hit.source, SourceId::Spotify);
        assert_eq!(hit.title, "One More Time");
        assert_eq!(hit.author.as_deref(), Some("Daft Punk, Romanthony"));
        assert_eq!(hit.duration, Some(320.357));
        assert_eq!(
            hit.page_url,
            "https://open.spotify.com/track/0DiWol3AO6WpXZgp0goxAV"
        );
        let cover = Some("https://i.scdn.co/image/medium");
        assert_eq!(hit.thumbnail.as_deref(), cover);

        let refused = json!({ "data": { "searchV2": null }, "errors": [{ "message": "no" }] });
        assert!(parse_results(&refused).is_none());
    }

    #[test]
    fn reports_missing_pages_and_new_layouts() {
        let missing = r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"status":404}}}</script>"#;
        assert_eq!(parse_page(missing), Err(SourceError::NotFound));
        assert_eq!(parse_page("<html>"), Err(changed()));
    }
}
