//! Searches sound sites, downloads audio, resolves pasted links and reads other soundboards'
//! libraries. Everything here is I/O; decoding happens in the engine.

mod error;
pub mod importers;
mod model;

use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use error::SourceError;
pub use model::*;

pub fn sources() -> Vec<SourceInfo> {
    Vec::new()
}

/// Entry point for everything that needs the network. Cheap to clone.
#[derive(Clone)]
pub struct Sources {
    _data_dir: Arc<PathBuf>,
}

fn pending<T>() -> Result<T, SourceError> {
    Err(SourceError::Unsupported("not implemented yet".into()))
}

impl Sources {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            _data_dir: Arc::new(data_dir),
        }
    }
    pub async fn search(
        &self,
        _source: SourceId,
        _query: &str,
        _page: u32,
    ) -> Result<SearchPage, SourceError> {
        pending()
    }
    pub async fn trending(&self, _source: SourceId, _page: u32) -> Result<SearchPage, SourceError> {
        pending()
    }
    pub async fn fetch(
        &self,
        _hit: &SoundHit,
        _dir: &Path,
        _progress: impl Fn(f32) + Send + Sync,
    ) -> Result<Fetched, SourceError> {
        pending()
    }
    pub async fn resolve(
        &self,
        _url: &str,
        _progress: impl Fn(usize) + Send + Sync,
    ) -> Result<LinkImport, SourceError> {
        pending()
    }
    pub async fn match_track(&self, _track: &ImportTrack) -> Result<Vec<Match>, SourceError> {
        pending()
    }
    pub async fn tools_status(&self) -> ToolsStatus {
        ToolsStatus::default()
    }
    pub async fn install_tools(
        &self,
        _progress: impl Fn(f32) + Send + Sync,
    ) -> Result<ToolsStatus, SourceError> {
        pending()
    }
}
