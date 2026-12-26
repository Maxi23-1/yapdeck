//! Reads other soundboards' libraries. Never writes to them.

use std::path::Path;

use crate::{DetectedApp, ImportedSound, SourceError};

pub fn scan_folder(_dir: &Path) -> Vec<ImportedSound> {
    Vec::new()
}

pub fn detect() -> Vec<DetectedApp> {
    Vec::new()
}

pub fn read_list(_path: &Path) -> Result<Vec<ImportedSound>, SourceError> {
    Err(SourceError::Unsupported("list".into()))
}
