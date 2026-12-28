//! One module per site. Nothing here is shared between sites except HTTP access and yt-dlp, so
//! one that changes its layout only breaks itself.

mod direct;
mod myinstants;
mod playlists;
mod soundcloud;
mod tiktok;
mod voicemod;
pub(crate) mod youtube;
mod youtube_music;

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use reqwest::Url;
use serde_json::Value;

use crate::matching;
use crate::net::{has_suffix, Cache, Http};
use crate::tools::Tools;
use crate::ytdlp::YtDlp;
use crate::{
    ImportTrack, LinkImport, LinkKind, Match, SearchPage, SoundHit, SourceError, SourceId,
    SourceInfo,
};

pub(crate) type Task<'a, T> = Pin<Box<dyn Future<Output = Result<T, SourceError>> + Send + 'a>>;
/// Receives the number of tracks found so far.
pub(crate) type Counter<'a> = &'a (dyn Fn(usize) + Send + Sync);

/// What every site works with.
pub(crate) struct Context {
    pub http: Http,
    pub ytdlp: YtDlp,
    /// YouTube only hands out the address of a results page together with the previous page.
    pub continuations: Cache<(String, u32), String>,
    pub youtube_visitor: youtube::Visitor,
    pub soundcloud: soundcloud::Session,
    pub spotify: playlists::SpotifySession,
}

impl Context {
    pub fn new(tools: Tools) -> Self {
        Self {
            youtube_visitor: Default::default(),
            spotify: Default::default(),
            soundcloud: soundcloud::Session::new(tools.cache_dir()),
            http: Http::new(),
            ytdlp: YtDlp::new(tools),
            continuations: Cache::new(64, Duration::from_secs(900)),
        }
    }
}

/// Where the audio of a hit can be had.
pub(crate) enum Audio {
    Http(Url),
    /// The same, for a song that has another name than what it was found with.
    Song {
        url: Url,
        title: String,
        artist: Option<String>,
    },
    /// The site's own files, to be joined in this order. yt-dlp gets `page` if that fails.
    Pieces {
        urls: Vec<Url>,
        page: Url,
        /// Who YouTube gave them to, see `youtube::audio_for_another`.
        visitor: Option<String>,
    },
    /// `because` is why the site could not be asked directly.
    YtDlp {
        page: Url,
        because: Option<SourceError>,
    },
}

/// A place that can be searched.
pub(crate) trait Site: Send + Sync {
    fn info(&self) -> SourceInfo;

    /// `page` starts at 1.
    fn search<'a>(&'a self, ctx: &'a Context, query: &'a str, page: u32) -> Task<'a, SearchPage>;

    fn trending<'a>(&'a self, _ctx: &'a Context, _page: u32) -> Task<'a, SearchPage> {
        Box::pin(async { Err(SourceError::Unsupported("trending".into())) })
    }

    fn locate<'a>(&'a self, _ctx: &'a Context, hit: &'a SoundHit) -> Task<'a, Audio> {
        Box::pin(async move {
            let link = hit.audio_url.as_deref().ok_or(SourceError::NotFound)?;
            Ok(Audio::Http(crate::net::parse_public(link)?))
        })
    }
}

/// A service whose links can be pasted.
pub(crate) trait LinkReader: Send + Sync {
    fn accepts(&self, url: &Url) -> bool;
    fn read<'a>(
        &'a self,
        ctx: &'a Context,
        url: &'a Url,
        found: Counter<'a>,
    ) -> Task<'a, LinkImport>;
}

/// Confidence that makes looking for a better match unnecessary.
const SURE: f32 = 0.6;

const SITES: [&dyn Site; 9] = [
    &youtube::YouTube,
    &youtube_music::YouTubeMusic,
    &playlists::Spotify,
    &playlists::Tidal,
    &playlists::Deezer,
    &myinstants::MyInstants,
    &tiktok::TikTok,
    &soundcloud::SoundCloud,
    &voicemod::Voicemod,
];

const LINK_READERS: [&dyn LinkReader; 9] = [
    &tiktok::TikTok,
    &youtube::YouTube,
    &soundcloud::SoundCloud,
    &myinstants::MyInstants,
    &voicemod::Voicemod,
    &playlists::Spotify,
    &playlists::Deezer,
    &playlists::AppleMusic,
    &playlists::Tidal,
];

pub(crate) fn all() -> impl Iterator<Item = &'static dyn Site> {
    SITES.into_iter()
}

pub(crate) fn site(id: SourceId) -> Option<&'static dyn Site> {
    all().find(|site| site.info().id == id)
}

pub(crate) async fn locate(ctx: &Context, hit: &SoundHit) -> Result<Audio, SourceError> {
    match site(hit.source) {
        Some(site) => site.locate(ctx, hit).await,
        None => direct::locate(hit),
    }
}

async fn rank_on(
    site: &dyn Site,
    ctx: &Context,
    track: &ImportTrack,
) -> Result<Vec<Match>, SourceError> {
    let query = matching::search_query(track);
    let found = site.search(ctx, &query, 1).await?;
    Ok(matching::rank(track, found.hits))
}

/// Audio for a song known only by name, best first.
pub(crate) async fn find_song(
    ctx: &Context,
    track: &ImportTrack,
) -> Result<Vec<Match>, SourceError> {
    match rank_on(&youtube_music::YouTubeMusic, ctx, track).await {
        Ok(songs) if songs.first().is_some_and(|it| it.confidence >= SURE) => Ok(songs),
        Err(SourceError::Offline) => Err(SourceError::Offline),
        // Remixes, covers and sound effects are often only there as videos.
        songs => match rank_on(&youtube::YouTube, ctx, track).await {
            Ok(videos) if !videos.is_empty() => Ok(videos),
            videos => songs.or(videos),
        },
    }
}

pub(crate) async fn read_link(
    ctx: &Context,
    url: &Url,
    found: Counter<'_>,
) -> Result<LinkImport, SourceError> {
    match LINK_READERS.into_iter().find(|reader| reader.accepts(url)) {
        Some(reader) => reader.read(ctx, url, found).await,
        None => direct::read(ctx, url, found).await,
    }
}

impl From<SoundHit> for ImportTrack {
    fn from(hit: SoundHit) -> Self {
        Self {
            title: hit.title.clone(),
            artist: hit.author.clone(),
            duration: hit.duration,
            thumbnail: hit.thumbnail.clone(),
            hit: Some(hit),
        }
    }
}

impl LinkImport {
    fn single(service: &str, track: impl Into<ImportTrack>) -> Self {
        let track = track.into();
        Self {
            service: service.to_owned(),
            kind: LinkKind::Single,
            title: track.title.clone(),
            thumbnail: track.thumbnail.clone(),
            tracks: vec![track],
            truncated: false,
        }
    }

    fn playlist(service: &str, title: String, tracks: Vec<ImportTrack>) -> Self {
        Self {
            service: service.to_owned(),
            kind: LinkKind::Playlist,
            title,
            thumbnail: tracks.iter().find_map(|track| track.thumbnail.clone()),
            tracks,
            truncated: false,
        }
    }
}

/// Adds a query to an address that is a constant, so building it cannot fail.
fn with_query(base: &str, query: &[(&str, &str)]) -> Url {
    Url::parse_with_params(base, query).expect("the address is a valid constant")
}

/// True when the link belongs to `domain` or one of its subdomains.
fn host_is(url: &Url, domain: &str) -> bool {
    has_suffix(url.host_str().unwrap_or_default(), domain)
}

/// True when another way of asking the same site cannot help.
fn is_final(error: &SourceError) -> bool {
    use SourceError::*;
    matches!(error, Offline | Timeout | NotFound | Unsupported(_))
}

/// Path parts without empty ones, so trailing slashes do not matter.
fn path_parts(url: &Url) -> Vec<&str> {
    let parts = url.path_segments().into_iter().flatten();
    parts.filter(|part| !part.is_empty()).collect()
}

/// Non-empty string at a JSON pointer.
fn text_at(value: &Value, pointer: &str) -> Option<String> {
    let text = value.pointer(pointer)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn number_at(value: &Value, pointer: &str) -> Option<f64> {
    value.pointer(pointer)?.as_f64()
}

fn list_at<'a>(value: &'a Value, pointer: &str) -> &'a [Value] {
    let list = value.pointer(pointer).and_then(Value::as_array);
    list.map_or(&[], Vec::as_slice)
}

fn seconds_from_ms(milliseconds: f64) -> f32 {
    (milliseconds / 1000.0) as f32
}
