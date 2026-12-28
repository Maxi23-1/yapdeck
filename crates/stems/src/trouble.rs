//! Remembers that a graphics card failed, so that not every song has to wait for it to fail again.

use crate::Error;
use std::{fs, path::Path, time::Duration};

const FILE: &str = "graphics.txt";
/// After this long the card gets another chance: it may only have been busy with a game.
const FORGET: Duration = Duration::from_secs(24 * 60 * 60);

/// Best effort: without the note it only takes longer.
pub fn note(folder: &Path, error: &Error) {
    let text = format!("{}\n{error}\n", env!("CARGO_PKG_VERSION"));
    let _ = fs::write(folder.join(FILE), text);
}

/// Whether it failed lately, in this version.
pub fn is_known(folder: &Path) -> bool {
    let file = folder.join(FILE);
    let Ok(text) = fs::read_to_string(&file) else {
        return false;
    };
    let written = fs::metadata(&file).and_then(|data| data.modified());
    let age = written.ok().and_then(|at| at.elapsed().ok());
    text.lines().next() == Some(env!("CARGO_PKG_VERSION")) && age.is_none_or(|age| age < FORGET)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trouble_is_remembered_for_this_version() {
        let name = format!("yapdeck-stems-trouble-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        assert!(!is_known(&folder));
        note(&folder, &Error::Network("it hangs".into()));
        assert!(is_known(&folder));
        fs::write(folder.join(FILE), "0.0.1\nit hangs\n").unwrap();
        assert!(!is_known(&folder));
        fs::remove_dir_all(&folder).unwrap();
    }
}
