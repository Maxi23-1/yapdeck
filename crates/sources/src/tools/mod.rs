//! yt-dlp and the JavaScript runtime it needs for some YouTube videos.
//!
//! Managed copies live in one folder per version, `tools/<tool>/<version>/`. A folder only gets
//! its final name after the download was verified and the program ran, so the newest folder is
//! always usable, and updating never touches files that are in use.

mod install;
pub(crate) mod stems;
pub(crate) mod strong;
mod system;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::{SourceError, ToolsStatus};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tool {
    pub path: PathBuf,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JsRuntime {
    /// Name used by yt-dlp's `--js-runtimes`.
    pub name: &'static str,
    pub tool: Tool,
}

#[derive(Debug, Clone, Default)]
struct Found {
    ytdlp: Option<Tool>,
    js: Option<JsRuntime>,
}

pub(crate) struct Tools {
    root: PathBuf,
    found: Mutex<Option<Found>>,
    installing: tokio::sync::Mutex<()>,
}

impl Tools {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            found: Mutex::new(None),
            installing: tokio::sync::Mutex::new(()),
        }
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join("cache")
    }

    pub async fn status(&self) -> ToolsStatus {
        let found = self.find().await;
        let js = |js: JsRuntime| format!("{} {}", js.name, js.tool.version);
        ToolsStatus {
            ready: found.ytdlp.is_some() && found.js.is_some(),
            ytdlp: found.ytdlp.map(|tool| tool.version),
            js_runtime: found.js.map(js),
        }
    }

    /// yt-dlp and, when there is one, a JavaScript runtime.
    pub async fn ready(&self) -> Result<(Tool, Option<JsRuntime>), SourceError> {
        let found = self.find().await;
        Ok((found.ytdlp.ok_or(SourceError::NeedsTools)?, found.js))
    }

    async fn find(&self) -> Found {
        let known = self.lock().clone();
        let still_there = |tool: &Tool| tool.path.is_file();
        if let Some(found) = known {
            let ytdlp = found.ytdlp.as_ref().is_none_or(still_there);
            if ytdlp && found.js.as_ref().is_none_or(|js| still_there(&js.tool)) {
                return found;
            }
        }
        let ytdlp = match newest(&self.root.join("yt-dlp"), install::YTDLP_PROGRAM) {
            Some(tool) => Some(tool),
            None => system::ytdlp().await,
        };
        let js = match newest(&self.root.join("quickjs"), install::QUICKJS_PROGRAM) {
            Some(tool) => Some(JsRuntime {
                name: "quickjs",
                tool,
            }),
            None => system::js_runtime().await,
        };
        let found = Found { ytdlp, js };
        *self.lock() = Some(found.clone());
        found
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Found>> {
        self.found.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Version folders of a tool, newest first.
fn versions(folder: &Path) -> Vec<(Vec<u64>, PathBuf)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut versions: Vec<_> = entries
        .filter_map(|entry| Some((parse_version(entry.file_name().to_str()?)?, entry.path())))
        .collect();
    versions.sort_by(|a, b| b.cmp(a));
    versions
}

fn newest(folder: &Path, program: &str) -> Option<Tool> {
    versions(folder).into_iter().find_map(|(_, folder)| {
        let path = folder.join(program);
        let version = folder.file_name()?.to_str()?.to_owned();
        path.is_file().then_some(Tool { path, version })
    })
}

/// `2026.12.22.232701` and the like. Anything else is refused, since it becomes a folder name.
fn parse_version(text: &str) -> Option<Vec<u64>> {
    text.split('.').map(|part| part.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    #[test]
    fn picks_the_newest_complete_version() {
        let dir = TempDir::new("versions");
        for (version, complete) in [
            ("2026.9.1", true),
            ("2026.12.22.232701", true),
            ("2027.1.1", false),
            (".new-2028.1.1", true),
        ] {
            let folder = dir.path().join(version);
            fs::create_dir(&folder).unwrap();
            if complete {
                fs::write(folder.join("tool"), "").unwrap();
            }
        }
        let tool = newest(dir.path(), "tool").unwrap();
        assert_eq!(tool.version, "2026.12.22.232701");
        assert_eq!(newest(dir.path(), "other"), None);
    }

    #[test]
    fn versions_cannot_escape_the_folder() {
        assert_eq!(parse_version("0.19.0"), Some(vec![0, 19, 0]));
        for bad in ["", "..", "../x", "1..2", "v1.2", "1.2/3", "+1.2.x"] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
    }
}
