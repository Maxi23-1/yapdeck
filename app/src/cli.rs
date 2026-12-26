//! The command line, which a second launch forwards to the running app. On Wayland this is how
//! desktop shortcuts reach Yapdeck.

use crate::{app::App, playback::Press};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub hidden: bool,
    /// Started by the system at sign-in.
    pub autostart: bool,
    pub actions: Vec<CliAction>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CliAction {
    /// A sound's title or id.
    Play(String),
    Stop,
    /// A voice id or name, or `None` to switch effects off.
    Voice(Option<String>),
}

pub const AUTOSTART: &str = "--autostart";

impl Request {
    /// Unknown arguments are ignored, so a shortcut made for a newer version still opens the app.
    pub fn parse<S: AsRef<str>>(arguments: &[S]) -> Self {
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
                "--voice" => request.actions.extend(
                    arguments
                        .next()
                        .map(|voice| CliAction::Voice((voice != "off").then(|| voice.to_owned()))),
                ),
                _ => {}
            }
        }
        request
    }

    /// A launch that only asks for something to happen leaves the window alone.
    pub fn wants_window(&self) -> bool {
        !self.hidden && self.actions.is_empty()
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

    #[test]
    fn reads_every_option() {
        let request = Request::parse(&["--play", "Air horn", "--stop", "--voice", "robot"]);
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
    fn plain_launch_opens_the_window() {
        assert!(Request::parse::<&str>(&[]).wants_window());
        assert!(Request::parse(&["--future-option"]).wants_window());
        assert!(!Request::parse(&["--hidden"]).wants_window());
    }

    #[test]
    fn voice_off_and_missing_values() {
        let off = Request::parse(&["--voice", "off"]);
        assert_eq!(off.actions, [CliAction::Voice(None)]);
        assert!(Request::parse(&["--play"]).actions.is_empty());
    }
}
