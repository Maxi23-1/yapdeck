use serde::Serialize;
use yapdeck_sources::SourceError;

/// A failure the window can translate: `kind` is stable, `detail` is extra text.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppError {
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

pub type Result<T> = std::result::Result<T, AppError>;

impl AppError {
    pub fn new(kind: &'static str, detail: impl ToString) -> Self {
        Self {
            kind,
            detail: Some(detail.to_string()),
        }
    }

    pub fn not_found() -> Self {
        Self {
            kind: "notFound",
            detail: None,
        }
    }

    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub fn declined() -> Self {
        Self {
            kind: "declined",
            detail: None,
        }
    }

    /// The microphone does not take the component, whatever is tried.
    #[cfg(windows)]
    pub fn incompatible() -> Self {
        Self {
            kind: "incompatible",
            detail: None,
        }
    }

    pub fn unsupported(detail: impl ToString) -> Self {
        Self::new("unsupported", detail)
    }

    pub fn other(detail: impl ToString) -> Self {
        Self::new("other", detail)
    }
}

impl From<SourceError> for AppError {
    fn from(error: SourceError) -> Self {
        let (kind, detail) = match error {
            SourceError::Offline => ("offline", None),
            SourceError::Timeout => ("timeout", None),
            SourceError::Blocked => ("blocked", None),
            SourceError::NotFound => ("notFound", None),
            SourceError::NeedsTools => ("needsTools", None),
            SourceError::Unsupported(what) => ("unsupported", Some(what)),
            SourceError::Changed(what) => ("changed", Some(what)),
            SourceError::Io(what) => ("io", Some(what)),
            SourceError::Other(what) => ("other", Some(what)),
        };
        Self { kind, detail }
    }
}

impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::not_found(),
            _ => Self::new("io", error),
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(error: serde_json::Error) -> Self {
        Self::unsupported(error)
    }
}

impl From<zip::result::ZipError> for AppError {
    fn from(error: zip::result::ZipError) -> Self {
        match error {
            zip::result::ZipError::Io(error) => error.into(),
            zip::result::ZipError::FileNotFound => Self::not_found(),
            other => Self::unsupported(other),
        }
    }
}

impl From<tauri::Error> for AppError {
    fn from(error: tauri::Error) -> Self {
        Self::other(error)
    }
}
