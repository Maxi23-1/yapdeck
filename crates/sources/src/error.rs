use std::fmt;

use serde::Serialize;

/// Stable, machine-readable failures the interface can translate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
pub enum SourceError {
    Offline,
    Timeout,
    /// Captcha, 403, 429 or "confirm you're not a bot".
    Blocked,
    NotFound,
    NeedsTools,
    Unsupported(String),
    /// The site changed its layout and the parser needs an update.
    Changed(String),
    Io(String),
    Other(String),
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offline => f.write_str("no connection"),
            Self::Timeout => f.write_str("the site took too long to answer"),
            Self::Blocked => f.write_str("the site refused the request"),
            Self::NotFound => f.write_str("not found"),
            Self::NeedsTools => f.write_str("the download tools are not installed"),
            Self::Unsupported(what) => write!(f, "not supported: {what}"),
            Self::Changed(what) => write!(f, "unexpected answer from {what}"),
            Self::Io(what) => write!(f, "file error: {what}"),
            Self::Other(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for SourceError {}

impl From<std::io::Error> for SourceError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<reqwest::Error> for SourceError {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            return Self::Timeout;
        }
        if let Some(status) = error.status() {
            return Self::from_status(status.as_u16());
        }
        if error.is_connect() {
            return Self::Offline;
        }
        // Direct links are private to the user, so they stay out of messages and logs.
        Self::Other(error.without_url().to_string())
    }
}

impl SourceError {
    pub(crate) fn from_status(status: u16) -> Self {
        match status {
            404 | 410 => Self::NotFound,
            401 | 403 | 429 | 451 => Self::Blocked,
            408 | 504 => Self::Timeout,
            _ => Self::Other(format!("HTTP {status}")),
        }
    }
}
