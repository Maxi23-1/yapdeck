//! macOS: installs "Yapdeck Mic", the virtual microphone that comes inside the app. Audio drivers
//! live in a system folder, so the system asks for an administrator's password.

use crate::error::{AppError, Result};
use std::{fs, path::Path, process::Command};

const NAME: &str = "YapdeckMic.driver";
const INSTALLED: &str = "/Library/Audio/Plug-Ins/HAL/YapdeckMic.driver";
/// Loads the drivers again. The system restarts it at once.
const RELOAD: &str = "/usr/bin/killall coreaudiod";

pub fn is_installed() -> bool {
    Path::new(INSTALLED).exists()
}

/// Whether the installed one is the one that came with this version of the app.
pub fn is_current(resources: &Path) -> bool {
    let program = "Contents/MacOS/YapdeckMic";
    let read = |driver: &Path| fs::read(driver.join(program)).ok();
    read(Path::new(INSTALLED)) == read(&resources.join(NAME))
}

pub fn install(resources: &Path) -> Result<()> {
    let bundled = resources.join(NAME);
    let bundled = bundled.to_str().filter(|_| bundled.exists());
    let bundled = bundled.ok_or_else(|| AppError::new("io", "YapdeckMic.driver is missing"))?;
    // Quarantine marks would make the system refuse a driver that was downloaded with the app.
    as_administrator(&format!(
        "/bin/rm -rf {INSTALLED} && /bin/cp -R {} {INSTALLED} && \
         /usr/bin/xattr -cr {INSTALLED} && /usr/sbin/chown -R root:wheel {INSTALLED} && {RELOAD}",
        shell_quoted(bundled),
    ))
}

pub fn remove() -> Result<()> {
    as_administrator(&format!("/bin/rm -rf {INSTALLED} && {RELOAD}"))
}

fn as_administrator(command: &str) -> Result<()> {
    let script = format!(
        "do shell script {} with administrator privileges",
        script_quoted(command)
    );
    let output = Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr);
    // The number of "User canceled".
    if message.contains("-128") {
        Err(AppError::declined())
    } else {
        Err(AppError::new("io", message.trim()))
    }
}

fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn script_quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_awkward_folders() {
        assert_eq!(shell_quoted("/a b/it's"), r"'/a b/it'\''s'");
        assert_eq!(script_quoted(r#"a\b "c""#), r#""a\\b \"c\"""#);
    }
}
