//! Copies the user installed themselves, used when there is no managed one.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{parse_version, JsRuntime, Tool};
use crate::process;

/// Sites change so often that an older yt-dlp fails more than it works.
const MAX_AGE_DAYS: i64 = 180;
const ANSWER_TIME: Duration = Duration::from_secs(20);

pub(super) async fn ytdlp() -> Option<Tool> {
    let path = on_path("yt-dlp")?;
    let version = version_of(&path).await?;
    is_recent(&version, today()).then_some(Tool { path, version })
}

pub(super) async fn js_runtime() -> Option<JsRuntime> {
    for (name, oldest) in [("deno", 2), ("node", 22)] {
        let Some(path) = on_path(name) else { continue };
        let Some(version) = version_of(&path).await else {
            continue;
        };
        if parse_version(&version).is_some_and(|parts| parts[0] >= oldest) {
            let tool = Tool { path, version };
            return Some(JsRuntime { name, tool });
        }
    }
    None
}

/// Finds a real executable. Script wrappers are skipped on Windows, because starting one goes
/// through `cmd.exe` and its quoting rules.
fn on_path(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(&file))
        .find(|path| path.is_file())
}

/// First version number a program prints for `--version`.
pub(super) async fn version_of(program: &Path) -> Option<String> {
    let mut version = None;
    let mut read = |line: &str| {
        if version.is_none() {
            version = line
                .split_whitespace()
                .map(|word| word.trim_start_matches('v'))
                .find(|word| word.contains('.') && parse_version(word).is_some())
                .map(str::to_owned);
        }
        Ok(())
    };
    let finished = process::run(program, &["--version"], ANSWER_TIME, &mut read).await;
    finished.ok()?.success.then_some(version)?
}

fn is_recent(version: &str, today: i64) -> bool {
    match parse_version(version).as_deref() {
        Some([year, month, day, ..]) => {
            today - days_since_epoch(*year as i64, *month as i64, *day as i64) <= MAX_AGE_DAYS
        }
        _ => false,
    }
}

fn today() -> i64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.unwrap_or_default().as_secs() as i64 / 86_400
}

/// Gregorian date to days since 1970, counting years from March so leap days come last.
fn days_since_epoch(year: i64, month: i64, day: i64) -> i64 {
    let (year, month) = match month {
        ..=2 => (year - 1, month + 9),
        _ => (year, month - 3),
    };
    year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 719_469
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_days() {
        assert_eq!(days_since_epoch(1970, 1, 1), 0);
        assert_eq!(days_since_epoch(2000, 3, 1), 11_017);
        assert_eq!(days_since_epoch(2026, 12, 26), 20_813);
    }

    #[test]
    fn judges_age() {
        let today = days_since_epoch(2026, 12, 26);
        assert!(is_recent("2026.12.22.232701", today));
        assert!(is_recent("2026.07.04", today));
        assert!(!is_recent("2025.12.01", today));
        assert!(!is_recent("unknown", today));
    }
}
