//! Speaks plain HTTP over loopback, so the whole path from socket to app is covered.

use super::*;
use crate::{
    model::{PlayMode, Theme},
    remote::protocol::Volume,
    util::lock,
    voices::VoiceState,
};
use std::sync::Mutex;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

#[derive(Default)]
struct FakeDeck(Mutex<Vec<Command>>);

impl FakeDeck {
    /// Waits for a command that is on its way.
    async fn receives(&self, command: Command) {
        for _ in 0..500 {
            if lock(&self.0).contains(&command) {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("{command:?} never arrived");
    }
}

impl Deck for FakeDeck {
    fn state(&self) -> State {
        State {
            version: "test",
            sounds: Vec::new(),
            collections: Vec::new(),
            voices: Vec::new(),
            voice: VoiceState {
                on: false,
                current: None,
                hear_self: false,
            },
            volume: Volume {
                monitor: 1.0,
                mic: 1.0,
            },
            playing: Vec::new(),
            theme: Theme::Dark,
            accent: 0,
        }
    }

    fn run(&self, command: Command) -> crate::error::Result<()> {
        let missing = matches!(&command, Command::Play { sound } if sound == "missing");
        lock(&self.0).push(command);
        if missing {
            Err(AppError::not_found())
        } else {
            Ok(())
        }
    }
}

struct Setup {
    address: SocketAddr,
    hub: Arc<Hub>,
    deck: Arc<FakeDeck>,
    server: Server,
}

fn start() -> Setup {
    let hub = Arc::new(Hub::default());
    hub.set_key("secret");
    let deck = Arc::new(FakeDeck::default());
    // Asks the system for a free port, which another program may take before we do.
    let attempts = std::iter::repeat_with(|| {
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = free.local_addr().unwrap();
        drop(free);
        Some((
            address,
            Server::start(address, hub.clone(), deck.clone()).ok()?,
        ))
    });
    let (address, server) = attempts.take(10).flatten().next().expect("a free port");
    Setup {
        address,
        hub,
        deck,
        server,
    }
}

async fn request(setup: &Setup, line: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(setup.address).await.unwrap();
    let text = format!(
        "{line} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n{body}",
        setup.address,
        body.len()
    );
    stream.write_all(text.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

fn status(answer: &str) -> &str {
    answer.split(' ').nth(1).unwrap_or_default()
}

const KEY: &str = "X-Yapdeck-Key: secret\r\n";

#[tokio::test]
async fn http_needs_the_key() {
    let setup = start();
    let page = request(&setup, "GET /", "", "").await;
    assert_eq!(status(&page), "200");
    assert!(page.contains("<!doctype html>"));

    let none = request(&setup, "GET /api/state", "", "").await;
    assert!(status(&none) == "401" && none.contains("badKey"));
    let good = request(&setup, "GET /api/state?key=secret", "", "").await;
    assert!(status(&good) == "200" && good.contains(r#""version":"test""#));

    let play = r#"{"sound":"a"}"#;
    let sent = request(&setup, "POST /api/play", KEY, play).await;
    assert_eq!(status(&sent), "204");
    assert_eq!(*lock(&setup.deck.0), [Command::Play { sound: "a".into() }]);
    let refused = request(&setup, "POST /api/play", "X-Yapdeck-Key: guess\r\n", play).await;
    assert_eq!(status(&refused), "401");
    assert_eq!(lock(&setup.deck.0).len(), 1);
    setup.server.stop();
}

#[tokio::test]
async fn http_reports_mistakes() {
    let setup = start();
    let missing = request(&setup, "POST /api/play", KEY, r#"{"sound":"missing"}"#).await;
    assert_eq!(status(&missing), "404");
    let broken = request(&setup, "POST /api/play", KEY, "{").await;
    assert_eq!(status(&broken), "400");
    let unknown = request(&setup, "POST /api/explode", KEY, "{}").await;
    assert_eq!(status(&unknown), "404");
    let foreign = format!("{KEY}Origin: https://evil.example\r\n");
    let foreign = request(&setup, "POST /api/stop", &foreign, "{}").await;
    assert_eq!(status(&foreign), "403");
    let long = "x".repeat(MOST_BYTES + 1);
    let long = request(&setup, "POST /api/stop", KEY, &long).await;
    assert_eq!(status(&long), "413");
    setup.server.stop();
}

/// Just enough of a WebSocket client for short text messages.
struct Phone(TcpStream);

impl Phone {
    async fn connect(setup: &Setup, query: &str) -> Self {
        let mut stream = TcpStream::connect(setup.address).await.unwrap();
        let text = format!(
            "GET /api/live{query} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
            setup.address
        );
        stream.write_all(text.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        while !answer.ends_with(b"\r\n\r\n") {
            answer.push(stream.read_u8().await.unwrap());
        }
        assert!(answer.starts_with(b"HTTP/1.1 101"));
        Self(stream)
    }

    async fn send(&mut self, text: &str) {
        let mut frame = vec![0x81, 0x80 | text.len() as u8, 0, 0, 0, 0];
        frame.extend(text.as_bytes());
        self.0.write_all(&frame).await.unwrap();
    }

    /// The text of a message, or the code of a close.
    async fn read(&mut self) -> Result<String, u16> {
        let kind = self.0.read_u8().await.unwrap() & 0x0F;
        let length = match self.0.read_u8().await.unwrap() {
            126 => self.0.read_u16().await.unwrap() as usize,
            short => short as usize,
        };
        let mut body = vec![0; length];
        self.0.read_exact(&mut body).await.unwrap();
        match kind {
            1 => Ok(String::from_utf8(body).unwrap()),
            8 => Err(u16::from_be_bytes([body[0], body[1]])),
            other => panic!("unexpected frame {other}"),
        }
    }
}

#[tokio::test]
async fn live_connection() {
    let setup = start();
    let mut phone = Phone::connect(&setup, "").await;
    phone.send(r#"{"type":"auth","key":"secret"}"#).await;
    assert!(phone.read().await.unwrap().contains(r#""type":"state""#));
    assert_eq!(setup.hub.clients(), 1);

    setup.hub.mark(Topic::Voice);
    assert!(phone.read().await.unwrap().contains(r#""type":"voice""#));
    phone.send(r#"{"type":"play","sound":"missing"}"#).await;
    assert!(phone.read().await.unwrap().contains("notFound"));

    // Losing the connection lets go of what was held.
    phone.send(r#"{"type":"play","sound":"a"}"#).await;
    setup
        .deck
        .receives(Command::Play { sound: "a".into() })
        .await;
    setup.hub.replace_key("other");
    assert_eq!(phone.read().await, Err(code::BAD_KEY));
    let release = Command::Release { sound: "a".into() };
    setup.deck.receives(release).await;
    assert_eq!(setup.hub.clients(), 0);
    setup.server.stop();
}

#[tokio::test]
async fn live_connection_refuses_wrong_keys() {
    let setup = start();
    let mut phone = Phone::connect(&setup, "").await;
    phone.send(r#"{"type":"auth","key":"guess"}"#).await;
    assert_eq!(phone.read().await, Err(code::BAD_KEY));
    let mut phone = Phone::connect(&setup, "").await;
    phone.send(r#"{"type":"stop"}"#).await;
    assert_eq!(phone.read().await, Err(code::BAD_KEY));
    assert!(lock(&setup.deck.0).is_empty());

    let mut phone = Phone::connect(&setup, "?key=secret").await;
    assert!(phone.read().await.is_ok());
    setup.server.stop();
    assert_eq!(phone.read().await, Err(code::GOING_AWAY));
}

#[test]
fn modes_are_plain_words() {
    assert_eq!(json!(PlayMode::Hold), "hold");
}
