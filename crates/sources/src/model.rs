use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A place sounds come from. `Link` covers anything the user pasted that no other source owns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceId {
    YouTube,
    SoundCloud,
    MyInstants,
    Voicemod,
    Archive,
    Wikimedia,
    Bbc,
    Link,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub id: SourceId,
    pub name: &'static str,
    /// Needs yt-dlp, see `Sources::install_tools`.
    pub needs_tools: bool,
    pub has_trending: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundHit {
    pub source: SourceId,
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    /// Seconds.
    pub duration: Option<f32>,
    pub page_url: String,
    /// Set when the audio can be streamed directly, for previews.
    pub audio_url: Option<String>,
    pub thumbnail: Option<String>,
    pub license: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub hits: Vec<SoundHit>,
    /// The next page number, if there is one.
    pub next: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fetched {
    pub path: PathBuf,
    pub hit: SoundHit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportTrack {
    pub title: String,
    pub artist: Option<String>,
    /// Seconds.
    pub duration: Option<f32>,
    pub thumbnail: Option<String>,
    /// `None` means the service only gave metadata: use `Sources::match_track`.
    pub hit: Option<SoundHit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    Single,
    Playlist,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkImport {
    /// Display name, e.g. "YouTube" or "Spotify".
    pub service: String,
    pub kind: LinkKind,
    pub title: String,
    pub thumbnail: Option<String>,
    pub tracks: Vec<ImportTrack>,
    /// The service only exposed part of the list.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub hit: SoundHit,
    /// 0 to 1.
    pub confidence: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsStatus {
    /// yt-dlp version.
    pub ytdlp: Option<String>,
    /// JavaScript runtime name and version, e.g. "quickjs-ng 0.19.0".
    pub js_runtime: Option<String>,
    pub ready: bool,
}

/// A sound found in another soundboard's library or in a folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedSound {
    pub path: PathBuf,
    pub title: String,
    pub category: Option<String>,
    /// e.g. "Ctrl+Num1".
    pub hotkey: Option<String>,
    /// 1.0 is unchanged.
    pub volume: Option<f32>,
}

/// Another soundboard found on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedApp {
    pub app: String,
    /// Pass this to `importers::read_list`.
    pub path: PathBuf,
    pub count: usize,
}
