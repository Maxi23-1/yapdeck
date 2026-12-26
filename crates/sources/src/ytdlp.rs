//! Runs yt-dlp. Links always follow `--`, so nothing the user types can become an option, and
//! no shell is involved.

use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::Url;
use serde_json::Value;
use tokio::sync::Semaphore;

use crate::process;
use crate::tools::Tools;
use crate::SourceError;

pub(crate) const MAX_AUDIO_BYTES: u64 = 60 * 1024 * 1024;

const MAX_PROCESSES: usize = 3;
const LIST_SILENCE: Duration = Duration::from_secs(45);
/// Solving a YouTube challenge takes QuickJS up to a minute on a slow computer.
const DOWNLOAD_SILENCE: Duration = Duration::from_secs(120);
const PROGRESS_MARK: &str = "progress:";
const NO_AUDIO: &str = "no playable audio under 60 MB";

const COMMON: &[&str] = &[
    "--ignore-config",
    "--no-plugin-dirs",
    "--no-js-runtimes",
    "--encoding",
    "utf-8",
    "--socket-timeout",
    "15",
    "--extractor-retries",
    "1",
    // The generic extractor would fetch any address, including private ones.
    "--use-extractors",
    "all,-generic",
];

/// Ways to ask YouTube for a video, tried in order while it refuses.
/// The first needs no JavaScript and is several times faster.
const YOUTUBE_CLIENTS: [&str; 3] = [
    "youtube:player_client=visionos",
    "youtube:player_client=default",
    "youtube:player_client=tv_simply,web_embedded,android_vr",
];

pub(crate) struct YtDlp {
    tools: Tools,
    slots: Semaphore,
}

impl YtDlp {
    pub fn new(tools: Tools) -> Self {
        Self {
            tools,
            slots: Semaphore::new(MAX_PROCESSES),
        }
    }

    pub fn tools(&self) -> &Tools {
        &self.tools
    }

    /// Metadata of every item behind `target`, one JSON object each. `found` gets the running
    /// count. Items that fail are left out as long as at least one works.
    pub async fn list(
        &self,
        target: &str,
        extra: &[&str],
        found: &(dyn Fn(usize) + Send + Sync),
    ) -> Result<Vec<Value>, SourceError> {
        let mut args = vec!["--dump-json", "--no-warnings", "--ignore-errors"];
        args.extend(extra);
        let mut items = Vec::new();
        let finished = self
            .run(&args, target, LIST_SILENCE, &mut |line| {
                if let Ok(item) = serde_json::from_str(line) {
                    items.push(item);
                    found(items.len());
                }
                Ok(())
            })
            .await?;
        if items.is_empty() && !finished.success {
            return Err(classify(&finished.stderr));
        }
        Ok(items)
    }

    /// Downloads the best playable audio into `folder` and returns the file.
    pub async fn download(
        &self,
        url: &Url,
        folder: &Path,
        progress: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<PathBuf, SourceError> {
        let is_youtube = url
            .host_str()
            .is_some_and(|host| host.ends_with("youtube.com"));
        if !is_youtube {
            return self.download_with(url, folder, &[], progress).await;
        }
        let mut failure = None;
        for client in YOUTUBE_CLIENTS {
            let extra = ["--extractor-args", client];
            match self.download_with(url, folder, &extra, progress).await {
                // Once refused, the other clients fail in odd ways that would hide the reason.
                Err(error) if may_depend_on_client(&error) => {
                    if failure != Some(SourceError::Blocked) {
                        failure = Some(error);
                    }
                }
                result => return result,
            }
        }
        Err(failure.unwrap_or(SourceError::Blocked))
    }

    async fn download_with(
        &self,
        url: &Url,
        folder: &Path,
        extra: &[&str],
        progress: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<PathBuf, SourceError> {
        let formats = formats();
        let template = format!(
            "download:{PROGRESS_MARK}%(progress.downloaded_bytes)s %(progress.total_bytes)s \
             %(progress.total_bytes_estimate)s %(progress.fragment_index)s \
             %(progress.fragment_count)s"
        );
        // A path cannot go through the output template, where % has a meaning.
        let folder_arg = format!("home:{}", folder.display());
        let mut args = vec![
            "--quiet",
            "--no-warnings",
            "--progress",
            "--newline",
            "--progress-template",
            &template,
            "--no-playlist",
            "--playlist-items",
            "1",
            "--match-filters",
            "!is_live & !is_upcoming",
            "--format",
            &formats,
            // Everything below keeps ffmpeg out of the picture.
            "--fixup",
            "never",
            "--downloader",
            "m3u8,dash:native",
            "--concurrent-fragments",
            "4",
            "--no-part",
            "--no-mtime",
            "--paths",
            &folder_arg,
            "--output",
            "audio.%(ext)s",
        ];
        args.extend(extra);
        let finished = self
            .run(&args, url.as_str(), DOWNLOAD_SILENCE, &mut |line| {
                let Some(state) = line.trim().strip_prefix(PROGRESS_MARK) else {
                    return Ok(());
                };
                let state = Progress::parse(state);
                if state.bytes > MAX_AUDIO_BYTES as f64 {
                    return Err(crate::net::too_large(MAX_AUDIO_BYTES));
                }
                if let Some(fraction) = state.fraction() {
                    progress(fraction);
                }
                Ok(())
            })
            .await?;
        if !finished.success {
            return Err(classify(&finished.stderr));
        }
        let files = std::fs::read_dir(folder)?
            .flatten()
            .map(|entry| entry.path());
        let audio = files.filter(|path| path.file_stem().is_some_and(|stem| stem == "audio"));
        // yt-dlp counts a video skipped by a filter as a success.
        audio
            .last()
            .ok_or_else(|| SourceError::Unsupported("live streams".into()))
    }

    async fn run(
        &self,
        args: &[&str],
        target: &str,
        silence: Duration,
        on_line: &mut (dyn FnMut(&str) -> Result<(), SourceError> + Send),
    ) -> Result<process::Finished, SourceError> {
        let (ytdlp, js) = self.tools.ready().await?;
        let _slot = self.slots.acquire().await.expect("never closed");
        let cache = self.tools.cache_dir();
        let cache = cache.to_string_lossy();
        let js = js.map(|js| format!("{}:{}", js.name, js.tool.path.display()));
        let mut all = COMMON.to_vec();
        all.extend(["--cache-dir", &cache]);
        if let Some(js) = &js {
            all.extend(["--js-runtimes", js]);
        }
        all.extend(args);
        all.extend(["--", target]);
        process::run(&ytdlp.path, &all, silence, on_line).await
    }
}

/// YouTube refuses some clients and not others, and not all of them get every format.
fn may_depend_on_client(error: &SourceError) -> bool {
    match error {
        SourceError::Blocked | SourceError::Other(_) => true,
        SourceError::Unsupported(what) => what == NO_AUDIO,
        _ => false,
    }
}

/// AAC in MP4 first, then Opus in WebM, then MP3. Files known to be too large are skipped in
/// favour of a lower quality. The last entry covers sites that only have video files.
fn formats() -> String {
    [
        "140",
        "bestaudio[ext=m4a][acodec^=mp4a.40.2]",
        "251",
        "250",
        "249",
        "bestaudio[ext=webm][acodec=opus]",
        "bestaudio[ext=mp3]",
        "bestaudio[acodec=mp3]",
        "bestaudio[ext=m4a]",
        "bestaudio[acodec=opus]",
        "bestaudio[ext!=ts]",
        "worst[ext=mp4][acodec!=none][protocol^=http][protocol!*=m3u8]",
    ]
    .map(|format| format!("{format}[filesize<?{MAX_AUDIO_BYTES}]"))
    .join("/")
}

#[derive(Debug, PartialEq)]
struct Progress {
    bytes: f64,
    total: Option<f64>,
    fragments: Option<(f64, f64)>,
}

impl Progress {
    /// Fields yt-dlp does not know arrive as `NA`.
    fn parse(line: &str) -> Self {
        let mut fields = line.split_whitespace().map(|field| field.parse().ok());
        let mut next = || fields.next().flatten();
        let bytes = next().unwrap_or(0.0);
        let (exact, estimate) = (next(), next());
        let (index, count) = (next(), next());
        Self {
            bytes,
            total: exact.or(estimate),
            fragments: index.zip(count),
        }
    }

    fn fraction(&self) -> Option<f32> {
        let (done, total) = match (self.fragments, self.total) {
            (Some(fragments), _) => fragments,
            (None, Some(total)) => (self.bytes, total),
            _ => return None,
        };
        (total > 0.0).then(|| (done / total).clamp(0.0, 1.0) as f32)
    }
}

/// Reads yt-dlp's messages, which are the only way it tells failures apart.
fn classify(stderr: &str) -> SourceError {
    let text = stderr.to_lowercase().replace('’', "'");
    let has = |needles: &[&str]| needles.iter().any(|needle| text.contains(needle));
    if has(&["confirm your age", "age-restricted"]) {
        return SourceError::Unsupported("age-restricted".into());
    }
    if has(&["drm"]) {
        return SourceError::Unsupported("protected content".into());
    }
    if has(&["unsupported url", "no suitable extractor"]) {
        return SourceError::Unsupported("this site".into());
    }
    if has(&["requested format is not available"]) {
        return SourceError::Unsupported(NO_AUDIO.into());
    }
    if has(&[
        "not a bot",
        "http error 403",
        "http error 429",
        "captcha",
        "rate-limit",
        "rate limit",
        "try again later",
        "in your country",
        "from your location",
    ]) {
        return SourceError::Blocked;
    }
    if has(&[
        "http error 404",
        "http error 410",
        "unavailable",
        "private video",
        "is private",
        "has been removed",
        "does not exist",
        "no longer available",
        "is not available",
    ]) {
        return SourceError::NotFound;
    }
    if has(&["timed out"]) {
        return SourceError::Timeout;
    }
    if has(&[
        "getaddrinfo",
        "failed to resolve",
        "name resolution",
        "network is unreachable",
        "connection refused",
    ]) {
        return SourceError::Offline;
    }
    let message = stderr
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("ERROR: "));
    let message: String = message
        .unwrap_or("yt-dlp failed")
        .chars()
        .take(200)
        .collect();
    SourceError::Other(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_progress() {
        let plain = Progress::parse("50 200 NA NA NA");
        assert_eq!(plain.fraction(), Some(0.25));
        let estimated = Progress::parse("50 NA 100.0 NA NA");
        assert_eq!(estimated.fraction(), Some(0.5));
        let pieces = Progress::parse("50 NA 9000 3 4");
        assert_eq!(pieces.fraction(), Some(0.75));
        assert_eq!(Progress::parse("NA NA NA NA NA").fraction(), None);
    }

    #[test]
    fn classifies_failures() {
        let cases = [
            (
                "ERROR: [youtube] x: Sign in to confirm you’re not a bot.",
                SourceError::Blocked,
            ),
            (
                "ERROR: unable to download: HTTP Error 429: Too Many Requests",
                SourceError::Blocked,
            ),
            (
                "ERROR: [youtube] x: This video is unavailable",
                SourceError::NotFound,
            ),
            (
                "ERROR: [youtube] x: Private video. Sign in",
                SourceError::NotFound,
            ),
            (
                "ERROR: Unable to download: HTTP Error 404: Not Found",
                SourceError::NotFound,
            ),
            (
                "ERROR: <urlopen error [Errno 11001] getaddrinfo failed>",
                SourceError::Offline,
            ),
            ("ERROR: The read operation timed out", SourceError::Timeout),
            (
                "ERROR: [youtube] x: Sign in to confirm your age",
                SourceError::Unsupported("age-restricted".into()),
            ),
            (
                "ERROR: Unsupported URL: https://example.com/",
                SourceError::Unsupported("this site".into()),
            ),
            (
                "WARNING: a\nERROR: something new\n",
                SourceError::Other("something new".into()),
            ),
            ("", SourceError::Other("yt-dlp failed".into())),
        ];
        for (stderr, expected) in cases {
            assert_eq!(classify(stderr), expected, "{stderr}");
        }
    }
}
