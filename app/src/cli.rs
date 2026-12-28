//! The command line, which a second launch forwards to the running app. On Wayland this is how
//! desktop shortcuts reach Yapdeck.

use crate::{app::App, packs::FILE as PACK, playback::Press};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub hidden: bool,
    /// Started by the system at sign-in.
    pub autostart: bool,
    pub actions: Vec<CliAction>,
    /// Shared collections and voices that were double-clicked.
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CliAction {
    /// A sound's title or id.
    Play(String),
    Stop,
    /// A voice id or name, or `None` to switch effects off.
    Voice(Option<String>),
    /// Adds a sound to the queue, by title or id.
    Queue(String),
    /// A playlist's name or id.
    Playlist(String),
    Next,
    Previous,
    /// Pauses the queue, or goes on with it.
    Pause,
}

pub const AUTOSTART: &str = "--autostart";

/// Whether double-clicking this file opens Yapdeck.
pub fn opens(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|known| {
        [PACK, "yapvoice"]
            .iter()
            .any(|ours| ours.eq_ignore_ascii_case(known))
    })
}

impl Request {
    /// Unknown arguments are ignored, so a shortcut made for a newer version still opens the app.
    /// Files are looked for in `folder`.
    pub fn parse<S: AsRef<str>>(arguments: &[S], folder: &Path) -> Self {
        let mut request = Self::default();
        let mut arguments = arguments.iter().map(AsRef::as_ref);
        while let Some(argument) = arguments.next() {
            match argument {
                "--hidden" => request.hidden = true,
                AUTOSTART => request.autostart = true,
                "--stop" => request.actions.push(CliAction::Stop),
                "--play" => request
                    .actions
                    .extend(arguments.next().map(|sound| CliAction::Play(sound.into()))),
                "--queue" => request
                    .actions
                    .extend(arguments.next().map(|sound| CliAction::Queue(sound.into()))),
                "--playlist" => request.actions.extend(
                    arguments
                        .next()
                        .map(|name| CliAction::Playlist(name.into())),
                ),
                "--next" => request.actions.push(CliAction::Next),
                "--previous" => request.actions.push(CliAction::Previous),
                "--pause" => request.actions.push(CliAction::Pause),
                "--voice" => request.actions.extend(
                    arguments
                        .next()
                        .map(|voice| CliAction::Voice((voice != "off").then(|| voice.to_owned()))),
                ),
                file if opens(Path::new(file)) => request.files.push(folder.join(file)),
                _ => {}
            }
        }
        request
    }

    /// A launch that only asks for something to happen leaves the window alone.
    pub fn wants_window(&self) -> bool {
        !self.files.is_empty() || (!self.hidden && self.actions.is_empty())
    }
}

impl App {
    pub fn perform(&self, actions: &[CliAction]) {
        for action in actions {
            let result = match action {
                CliAction::Stop => {
                    self.stop_all();
                    Ok(())
                }
                CliAction::Play(name) => self
                    .find_sound(name)
                    .and_then(|id| self.press(&id, Press::Once)),
                CliAction::Queue(name) => self.find_sound(name).map(|id| {
                    self.queue_add(vec![id], false);
                }),
                CliAction::Playlist(name) => self
                    .find_playlist(name)
                    .and_then(|id| self.play_playlist(&id, None, None)),
                CliAction::Next => {
                    self.queue_next();
                    Ok(())
                }
                CliAction::Previous => {
                    self.queue_previous();
                    Ok(())
                }
                CliAction::Pause => {
                    self.queue_toggle();
                    Ok(())
                }
                CliAction::Voice(None) => self.switch_voice(Some(false)),
                CliAction::Voice(Some(name)) => {
                    self.find_voice(name).and_then(|id| self.pick_voice(&id))
                }
            };
            if let Err(error) = result {
                self.problem("command", format!("{action:?}: {}", error.kind));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Request {
        Request::parse(arguments, Path::new("folder"))
    }

    #[test]
    fn reads_every_option() {
        let request = parse(&["--play", "Air horn", "--stop", "--voice", "robot"]);
        assert_eq!(
            request.actions,
            [
                CliAction::Play("Air horn".into()),
                CliAction::Stop,
                CliAction::Voice(Some("robot".into()))
            ]
        );
        assert!(!request.wants_window());
    }

    #[test]
    fn steers_the_queue() {
        let request = parse(&[
            "--queue",
            "Bonk",
            "--playlist",
            "Party",
            "--next",
            "--pause",
        ]);
        assert_eq!(
            request.actions,
            [
                CliAction::Queue("Bonk".into()),
                CliAction::Playlist("Party".into()),
                CliAction::Next,
                CliAction::Pause
            ]
        );
    }

    #[test]
    fn plain_launch_opens_the_window() {
        assert!(parse(&[]).wants_window());
        assert!(parse(&["--future-option"]).wants_window());
        assert!(!parse(&["--hidden"]).wants_window());
    }

    #[test]
    fn voice_off_and_missing_values() {
        let off = parse(&["--voice", "off"]);
        assert_eq!(off.actions, [CliAction::Voice(None)]);
        assert!(parse(&["--play"]).actions.is_empty());
    }

    #[test]
    fn opens_double_clicked_files() {
        let request = parse(&["Memes.YAPPACK", "robot.yapvoice", "horn.mp3"]);
        let folder = Path::new("folder");
        assert_eq!(
            request.files,
            [folder.join("Memes.YAPPACK"), folder.join("robot.yapvoice")]
        );
        assert!(request.wants_window());
    }
}
