//! The phone page and the Stream Deck plugin. The protocol is described in `docs/REMOTE-API.md`.

mod auth;
mod protocol;
mod server;

pub use protocol::{Message, Topic};

use crate::{
    app::{self, App},
    error::{AppError, Result},
    playback::Press,
    store::Document,
    util::{lock, random_bytes},
};
use protocol::{Command, State, Volume};
use serde::Serialize;
use server::{Deck, Hub, Server};
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::{Arc, Mutex},
};
use tauri::AppHandle;

/// Limits the server to one network, for example `127.0.0.1` to serve only this computer.
const NETWORK: &str = "YAPDECK_REMOTE_ADDRESS";

/// 32 characters that need no escaping in an address, from 192 random bits.
pub fn new_key() -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    random_bytes::<32>()
        .iter()
        .map(|byte| LETTERS[(byte & 63) as usize] as char)
        .collect()
}

#[derive(Clone, Debug, Serialize)]
pub struct RemoteInfo {
    running: bool,
    urls: Vec<String>,
    qr: Option<String>,
    clients: usize,
}

#[derive(Default)]
pub struct Remote {
    hub: Arc<Hub>,
    server: Mutex<Option<Server>>,
}

impl Remote {
    /// Something phones show has changed.
    pub fn mark(&self, topic: Topic) {
        self.hub.mark(topic);
    }

    pub fn send(&self, message: impl FnOnce() -> Message) {
        self.hub.send(message);
    }
}

struct AppDeck(AppHandle);

impl Deck for AppDeck {
    fn state(&self) -> State {
        app::with(&self.0, App::remote_state)
    }

    fn run(&self, command: Command) -> Result<()> {
        app::with(&self.0, |app| app.run_remote(command))
    }
}

impl App {
    /// Makes the server match the settings.
    pub fn restart_remote(&self) {
        let settings = self.settings();
        let mut server = lock(&self.remote.server);
        if let Some(old) = server.take() {
            old.stop();
        }
        if !settings.remote {
            return;
        }
        self.remote.hub.set_key(&lock(&self.settings).remote_key);
        let network = std::env::var(NETWORK).ok();
        let network = network.and_then(|address| address.parse().ok());
        let address = (
            network.unwrap_or(Ipv4Addr::UNSPECIFIED),
            settings.remote_port,
        );
        let deck = Arc::new(AppDeck(self.handle.clone()));
        match Server::start(address.into(), self.remote.hub.clone(), deck) {
            Ok(running) => *server = Some(running),
            Err(error) => self.problem("remote", format!("port {}: {error}", settings.remote_port)),
        }
    }

    pub fn stop_remote(&self) {
        if let Some(server) = lock(&self.remote.server).take() {
            server.stop();
        }
    }

    pub fn remote_info(&self) -> Result<RemoteInfo> {
        let running = lock(&self.remote.server).is_some();
        let (port, key) = {
            let file = lock(&self.settings);
            (file.settings.remote_port, file.remote_key.clone())
        };
        let urls: Vec<String> = if running {
            local_addresses()
                .iter()
                .map(|address| format!("http://{address}:{port}/?key={key}"))
                .collect()
        } else {
            Vec::new()
        };
        let qr = match urls.first() {
            Some(url) => Some(qr_code(url)?),
            None => None,
        };
        Ok(RemoteInfo {
            running,
            urls,
            qr,
            clients: self.remote.hub.clients(),
        })
    }

    pub fn reset_remote_key(&self) -> Result<RemoteInfo> {
        let key = new_key();
        lock(&self.settings).remote_key = key.clone();
        self.saver.mark(Document::Settings);
        self.remote.hub.replace_key(&key);
        self.remote_info()
    }

    fn remote_state(&self) -> State {
        let settings = self.settings();
        let (sounds, collections) = {
            let library = lock(&self.library);
            protocol::describe_library(&library, settings.default_mode)
        };
        State {
            version: env!("CARGO_PKG_VERSION"),
            sounds,
            collections,
            voices: lock(&self.voices)
                .all()
                .into_iter()
                .map(Into::into)
                .collect(),
            voice: self.voice_state(),
            volume: Volume {
                monitor: settings.monitor_volume,
                mic: settings.mic_volume,
            },
            playing: self.now_playing(),
            theme: settings.theme,
            accent: settings.accent,
        }
    }

    fn run_remote(&self, command: Command) -> Result<()> {
        match command {
            Command::Play { sound } => self.press(&sound, Press::Button),
            Command::Release { sound } => {
                self.release(&sound);
                Ok(())
            }
            Command::Stop { id: Some(id), .. } => {
                self.stop(id);
                Ok(())
            }
            Command::Stop { sound, .. } => {
                match sound {
                    Some(sound) => self.stop_sound(&sound),
                    None => self.stop_all(),
                }
                Ok(())
            }
            Command::Random { collection } => self.play_random(collection.as_deref()),
            Command::Voice { voice: Some(voice) } => self.pick_voice(&voice),
            Command::Voice { voice: None } => self.switch_voice(Some(false)),
            Command::VoiceOn { on } => self.switch_voice(on),
            Command::HearSelf { on } => {
                self.hear_self(on);
                Ok(())
            }
            Command::Queue { sound, next } => {
                let id = self.find_sound(&sound)?;
                self.queue_add(vec![id], next);
                Ok(())
            }
            Command::Playlist { playlist, shuffle } => {
                let id = self.find_playlist(&playlist)?;
                self.play_playlist(&id, None, shuffle)
            }
            Command::Next => {
                self.queue_next();
                Ok(())
            }
            Command::Previous => {
                self.queue_previous();
                Ok(())
            }
            Command::Pause { paused } => {
                match paused {
                    Some(paused) => self.queue_pause(paused),
                    None => self.queue_toggle(),
                }
                Ok(())
            }
            Command::Volume { monitor, mic } => {
                if [monitor, mic].iter().flatten().any(|v| !v.is_finite()) {
                    return Err(AppError::new("badRequest", "volume"));
                }
                self.change_settings(|settings| {
                    settings.monitor_volume = monitor.unwrap_or(settings.monitor_volume);
                    settings.mic_volume = mic.unwrap_or(settings.mic_volume);
                });
                Ok(())
            }
        }
    }
}

/// The address this computer uses to reach the internet. Nothing is sent to find out.
fn main_address() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(1, 1, 1, 1), 53)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(_) => None,
    }
}

/// Addresses a phone could use, the most likely one first.
fn local_addresses() -> Vec<Ipv4Addr> {
    let main = main_address();
    let mut found: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(address) if !address.is_loopback() && !address.is_link_local() => {
                Some(address)
            }
            _ => None,
        })
        .collect();
    // Virtual machines and VPNs mostly use the 172.16 and 10 ranges.
    found.sort_by_key(|address| match address.octets() {
        _ if Some(*address) == main => 0,
        [192, 168, _, 1] => 2,
        [192, 168, ..] => 1,
        [10, ..] => 3,
        [172, ..] => 4,
        _ => 5,
    });
    found
}

fn qr_code(text: &str) -> Result<String> {
    use qrcode::{render::svg, QrCode};
    let code = QrCode::new(text).map_err(AppError::other)?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        .dark_color(svg::Color("#000"))
        .light_color(svg::Color("#fff"))
        .build())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_long_and_plain() {
        let key = new_key();
        assert_eq!(key.len(), 32);
        assert!(key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert_ne!(key, new_key());
    }

    #[test]
    fn draws_a_code() {
        let svg = qr_code("http://192.168.1.20:5252/?key=abc").unwrap();
        assert!(svg.contains("<svg"));
    }
}
