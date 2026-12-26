//! Searches sound sites, downloads audio, resolves pasted links and reads other soundboards'
//! libraries. Everything here is I/O; decoding happens in the engine.

mod error;
mod files;
pub mod importers;
mod matching;
mod model;
mod net;
mod process;
mod sites;
#[cfg(test)]
mod test_support;
mod text;
mod tools;
mod ytdlp;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use error::SourceError;
pub use model::*;

use files::Staging;
use net::{parse_public, Cache};
use sites::{Audio, Context};
use tools::Tools;
use ytdlp::MAX_AUDIO_BYTES;

const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const MAX_QUERY_CHARS: usize = 200;
const MAX_PAGE: u32 = 50;

/// Every source that can be searched, in the order worth showing them.
pub fn sources() -> Vec<SourceInfo> {
    sites::all().map(|site| site.info()).collect()
}

/// Entry point for everything that needs the network. Cheap to clone.
#[derive(Clone)]
pub struct Sources {
    shared: Arc<Shared>,
}

struct Shared {
    context: Context,
    pages: Cache<PageKey, SearchPage>,
}

/// `None` as the query stands for the trending list.
type PageKey = (SourceId, Option<String>, u32);

impl Sources {
    /// yt-dlp and its JavaScript runtime live in `data_dir/tools`.
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            shared: Arc::new(Shared {
                context: Context::new(Tools::new(data_dir.join("tools"))),
                pages: Cache::new(100, Duration::from_secs(600)),
            }),
        }
    }

    /// Pages start at 1.
    pub async fn search(
        &self,
        source: SourceId,
        query: &str,
        page: u32,
    ) -> Result<SearchPage, SourceError> {
        let query = clean_query(query);
        if query.is_empty() {
            return Ok(SearchPage::default());
        }
        self.page(source, Some(query), page).await
    }

    pub async fn trending(&self, source: SourceId, page: u32) -> Result<SearchPage, SourceError> {
        self.page(source, None, page).await
    }

    async fn page(
        &self,
        source: SourceId,
        query: Option<String>,
        page: u32,
    ) -> Result<SearchPage, SourceError> {
        let site = sites::site(source)
            .ok_or_else(|| SourceError::Unsupported("searching links".into()))?;
        let page = page.max(1);
        if page > MAX_PAGE {
            return Ok(SearchPage::default());
        }
        let key = (source, query, page);
        if let Some(known) = self.shared.pages.get(&key) {
            return Ok(known);
        }
        let context = &self.shared.context;
        let found = match &key.1 {
            Some(query) => site.search(context, query, page).await?,
            None => site.trending(context, page).await?,
        };
        if !found.hits.is_empty() {
            self.shared.pages.put(key, found.clone());
        }
        Ok(found)
    }

    /// Downloads the audio of `hit` into `dir`, which is created if missing, under a safe name
    /// that is not taken. The file is playable without conversion.
    pub async fn fetch(
        &self,
        hit: &SoundHit,
        dir: &Path,
        progress: impl Fn(f32) + Send + Sync,
    ) -> Result<Fetched, SourceError> {
        let furthest = Mutex::new(0.0_f32);
        // A second attempt starts over, but a bar that jumps back looks broken.
        let progress = |fraction: f32| {
            let mut furthest = furthest.lock().unwrap_or_else(|e| e.into_inner());
            if fraction > *furthest {
                *furthest = fraction;
                progress(fraction);
            }
        };
        let download = self.download(hit, dir, &progress);
        let path = tokio::time::timeout(DOWNLOAD_TIMEOUT, download)
            .await
            .map_err(|_| SourceError::Timeout)??;
        progress(1.0);
        Ok(Fetched {
            path,
            hit: hit.clone(),
        })
    }

    async fn download(
        &self,
        hit: &SoundHit,
        dir: &Path,
        progress: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<PathBuf, SourceError> {
        let context = &self.shared.context;
        let audio = sites::locate(context, hit).await?;
        let staging = Staging::new(dir)?;
        let file = match audio {
            Audio::Http(url) => {
                let file = staging.folder().join("audio");
                let answer = context.http.open(&url).await?;
                answer.save(&file, MAX_AUDIO_BYTES, progress).await?;
                file
            }
            Audio::YtDlp(url) => {
                let folder = staging.folder();
                context.ytdlp.download(&url, folder, progress).await?
            }
        };
        staging.publish(&file, &hit.title)
    }

    /// Reads any pasted link: a sound, a video, a playlist, an album or an audio file.
    /// `progress` gets the number of tracks found so far.
    pub async fn resolve(
        &self,
        url: &str,
        progress: impl Fn(usize) + Send + Sync,
    ) -> Result<LinkImport, SourceError> {
        let url = parse_public(url)?;
        sites::read_link(&self.shared.context, &url, &progress).await
    }

    /// Best audio matches for a track known only by name, best first.
    pub async fn match_track(&self, track: &ImportTrack) -> Result<Vec<Match>, SourceError> {
        self.match_track_on(SourceId::YouTube, track).await
    }

    /// The same on another site, for when YouTube refuses.
    pub async fn match_track_on(
        &self,
        source: SourceId,
        track: &ImportTrack,
    ) -> Result<Vec<Match>, SourceError> {
        let query = matching::search_query(track);
        let found = self.search(source, &query, 1).await?;
        Ok(matching::rank(track, found.hits))
    }

    pub async fn tools_status(&self) -> ToolsStatus {
        self.shared.context.ytdlp.tools().status().await
    }

    /// Installs yt-dlp and a JavaScript runtime, or updates them. Without a newer version this
    /// only costs one small request.
    pub async fn install_tools(
        &self,
        progress: impl Fn(f32) + Send + Sync,
    ) -> Result<ToolsStatus, SourceError> {
        let context = &self.shared.context;
        context
            .ytdlp
            .tools()
            .install(&context.http, &progress)
            .await
    }
}

/// One line with single spaces, so equal searches share a cache entry.
fn clean_query(query: &str) -> String {
    let query: String = query.chars().take(MAX_QUERY_CHARS).collect();
    let words = query.split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_queries() {
        assert_eq!(clean_query("  air \n horn\0 "), "air horn");
        assert_eq!(clean_query(&"a".repeat(500)).len(), MAX_QUERY_CHARS);
    }

    #[test]
    fn lists_each_source_once() {
        let sources = sources();
        assert_eq!(sources.len(), 7);
        assert!(sources.iter().all(|source| source.id != SourceId::Link));
    }

    #[test]
    fn futures_can_move_between_threads() {
        fn check<T: Send>(_: T) {}
        let sources = Sources::new(PathBuf::new());
        let track = ImportTrack {
            title: String::new(),
            artist: None,
            duration: None,
            thumbnail: None,
            hit: None,
        };
        check(sources.search(SourceId::Bbc, "x", 1));
        check(sources.trending(SourceId::Bbc, 1));
        check(sources.resolve("x", |_| ()));
        let hit = SoundHit {
            source: SourceId::Link,
            id: String::new(),
            title: String::new(),
            author: None,
            duration: None,
            page_url: String::new(),
            audio_url: None,
            thumbnail: None,
            license: None,
        };
        check(sources.fetch(&hit, Path::new(""), |_| ()));
        check(sources.match_track(&track));
        check(sources.install_tools(|_| ()));
        check(sources.tools_status());
    }
}
