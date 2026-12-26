use super::{
    auth::{is_host_allowed, is_origin_allowed, Guard, Verdict},
    protocol::{Command, Message, State, Topic},
};
use crate::{error::AppError, util::Id};
use axum::{
    body::Bytes,
    extract::{
        ws::{self, CloseFrame, Utf8Bytes, WebSocket, WebSocketUpgrade},
        ConnectInfo, DefaultBodyLimit, Path, Query, Request, State as Shared,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    net::{IpAddr, SocketAddr},
    sync::{
        atomic::{AtomicU8, AtomicUsize, Ordering::SeqCst},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{broadcast, watch, Notify},
    time::{interval_at, sleep, timeout},
};

const PAGE: &str = include_str!("../../remote/index.html");
const KEY_HEADER: &str = "x-yapdeck-key";
const MOST_BYTES: usize = 16 * 1024;
const MOST_CLIENTS: usize = 16;
const TIME_FOR_KEY: Duration = Duration::from_secs(5);
const PING_EVERY: Duration = Duration::from_secs(20);
const SILENCE: Duration = Duration::from_secs(60);
const TIME_TO_SEND: Duration = Duration::from_secs(10);
/// Changes that follow each other faster than this are sent as one.
const PAUSE: Duration = Duration::from_millis(50);

/// The app as seen by a phone.
pub trait Deck: Send + Sync + 'static {
    fn state(&self) -> State;
    fn run(&self, command: Command) -> crate::error::Result<()>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Closing {
    #[default]
    No,
    NewKey,
    Stopping,
}

/// Connects the app with the phones. Lives on while the server is off, when it costs nothing.
pub struct Hub {
    guard: Guard,
    clients: AtomicUsize,
    /// Bits of the topics that changed.
    changed: AtomicU8,
    wake: Notify,
    news: broadcast::Sender<Utf8Bytes>,
    closing: watch::Sender<Closing>,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            guard: Guard::default(),
            clients: AtomicUsize::new(0),
            changed: AtomicU8::new(0),
            wake: Notify::new(),
            news: broadcast::channel(32).0,
            closing: watch::Sender::default(),
        }
    }
}

impl Hub {
    pub fn clients(&self) -> usize {
        self.clients.load(SeqCst)
    }

    pub fn set_key(&self, key: &str) {
        self.guard.set_key(key);
    }

    /// Also disconnects everybody who used the old key.
    pub fn replace_key(&self, key: &str) {
        self.set_key(key);
        self.closing.send_replace(Closing::NewKey);
    }

    pub fn mark(&self, topic: Topic) {
        if self.clients() > 0 {
            self.changed.fetch_or(topic.bit(), SeqCst);
            self.wake.notify_one();
        }
    }

    pub fn send(&self, message: impl FnOnce() -> Message) {
        if self.clients() > 0 {
            let _ = self.news.send(message().0.to_string().into());
        }
    }

    async fn pass_on_changes(&self, deck: &dyn Deck) {
        loop {
            self.wake.notified().await;
            let changed = self.changed.swap(0, SeqCst);
            let state = deck.state();
            for topic in Topic::ALL {
                if changed & topic.bit() != 0 {
                    self.send(|| Message::new(topic, &state));
                }
            }
            sleep(PAUSE).await;
        }
    }
}

pub struct Server {
    hub: Arc<Hub>,
    changes: tauri::async_runtime::JoinHandle<()>,
    stop: Arc<Notify>,
}

#[derive(Clone)]
struct Context {
    hub: Arc<Hub>,
    deck: Arc<dyn Deck>,
}

impl Server {
    /// Fails if the port is taken.
    pub fn start(address: SocketAddr, hub: Arc<Hub>, deck: Arc<dyn Deck>) -> std::io::Result<Self> {
        let listener = std::net::TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        hub.closing.send_replace(Closing::No);
        let context = Context {
            hub: hub.clone(),
            deck: deck.clone(),
        };
        let router = routes(context).into_make_service_with_connect_info::<SocketAddr>();
        let stop = Arc::new(Notify::new());
        let stopped = stop.clone();
        tauri::async_runtime::spawn(async move {
            // Must happen inside the runtime.
            let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                return;
            };
            let server = axum::serve(listener, router);
            let _ = server
                .with_graceful_shutdown(async move { stopped.notified().await })
                .await;
        });
        let watched = hub.clone();
        let changes = tauri::async_runtime::spawn(async move {
            watched.pass_on_changes(&*deck).await;
        });
        Ok(Self { hub, changes, stop })
    }

    pub fn stop(self) {
        self.hub.closing.send_replace(Closing::Stopping);
        self.changes.abort();
        self.stop.notify_one();
    }
}

fn routes(context: Context) -> Router {
    Router::new()
        .route("/", get(|| async { Html(PAGE) }))
        .route("/api/state", get(state))
        .route("/api/live", get(live))
        .route("/api/{command}", post(command))
        .fallback(|| async { refuse(StatusCode::NOT_FOUND, "notFound") })
        .layer(DefaultBodyLimit::max(MOST_BYTES))
        .layer(middleware::from_fn(check_browser))
        .with_state(context)
}

fn refuse(status: StatusCode, kind: &str) -> Response {
    (status, Json(json!({ "error": { "kind": kind } }))).into_response()
}

fn failure(error: &AppError) -> Response {
    let status = match error.kind {
        "notFound" => StatusCode::NOT_FOUND,
        "badRequest" => StatusCode::BAD_REQUEST,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, Json(json!({ "error": error }))).into_response()
}

fn is_from_us(headers: &HeaderMap) -> bool {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let host = text(header::HOST).unwrap_or_default();
    is_host_allowed(host) && is_origin_allowed(text(header::ORIGIN), host)
}

async fn check_browser(request: Request, next: Next) -> Response {
    if !is_from_us(request.headers()) {
        return refuse(StatusCode::FORBIDDEN, "badOrigin");
    }
    let mut response = next.run(request).await;
    // The page is one file; its address may hold the key.
    for (name, value) in [
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
             img-src data: blob:; font-src data:; manifest-src data:; connect-src 'self' ws:; \
             base-uri 'none'; form-action 'none'",
        ),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

#[derive(Deserialize)]
struct Access {
    key: Option<String>,
}

fn given_key(headers: &HeaderMap, access: Access) -> Option<String> {
    let header = headers.get(KEY_HEADER).and_then(|key| key.to_str().ok());
    header.map(str::to_owned).or(access.key)
}

fn refusal(verdict: Verdict) -> Option<Response> {
    match verdict {
        Verdict::Welcome => None,
        Verdict::WrongKey => Some(refuse(StatusCode::UNAUTHORIZED, "badKey")),
        Verdict::TooManyTries => Some(refuse(StatusCode::TOO_MANY_REQUESTS, "tooManyTries")),
    }
}

impl Context {
    fn admit(&self, address: IpAddr, key: Option<String>) -> Option<Response> {
        match key {
            Some(key) => refusal(self.hub.guard.check(address, &key, Instant::now())),
            None => refusal(Verdict::WrongKey),
        }
    }
}

async fn state(
    Shared(context): Shared<Context>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Query(access): Query<Access>,
    headers: HeaderMap,
) -> Response {
    match context.admit(address.ip(), given_key(&headers, access)) {
        Some(refusal) => refusal,
        None => Json(context.deck.state()).into_response(),
    }
}

async fn command(
    Shared(context): Shared<Context>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path(name): Path<String>,
    Query(access): Query<Access>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Some(refusal) = context.admit(address.ip(), given_key(&headers, access)) {
        return refusal;
    }
    if !Command::NAMES.contains(&name.as_str()) {
        return refuse(StatusCode::NOT_FOUND, "notFound");
    }
    let result = Command::from_request(&name, &body)
        .map_err(|error| AppError::new("badRequest", error))
        .and_then(|command| context.deck.run(command));
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => failure(&error),
    }
}

async fn live(
    Shared(context): Shared<Context>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Query(access): Query<Access>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let key = given_key(&headers, access);
    let admitted = key.is_some();
    if admitted {
        if let Some(refusal) = context.admit(address.ip(), key) {
            return refusal;
        }
    }
    upgrade
        .max_message_size(MOST_BYTES)
        .on_upgrade(move |socket| async move {
            let mut client = Client {
                socket,
                context,
                held: Vec::new(),
            };
            let code = client.serve(address.ip(), admitted).await;
            client.close(code).await;
        })
}

mod code {
    pub const GOING_AWAY: u16 = 1001;
    pub const BUSY: u16 = 1013;
    pub const BAD_KEY: u16 = 4401;
    pub const NO_KEY: u16 = 4408;
}

struct Client {
    socket: WebSocket,
    context: Context,
    /// Sounds whose button is down on this phone.
    held: Vec<Id>,
}

/// Counts a connection for as long as it exists.
struct Seat(Arc<Hub>);

impl Seat {
    fn take(hub: &Arc<Hub>) -> Option<Self> {
        let seat = Self(hub.clone());
        (hub.clients.fetch_add(1, SeqCst) < MOST_CLIENTS).then_some(seat)
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.0.clients.fetch_sub(1, SeqCst);
    }
}

impl Client {
    /// Returns the code to close the connection with.
    async fn serve(&mut self, address: IpAddr, admitted: bool) -> u16 {
        if !admitted {
            if let Err(code) = self.ask_for_key(address).await {
                return code;
            }
        }
        let hub = self.context.hub.clone();
        let Some(_seat) = Seat::take(&hub) else {
            return code::BUSY;
        };
        let mut news = hub.news.subscribe();
        let mut closing = hub.closing.subscribe();
        // The key may have been replaced just now; anything later wakes the loop below.
        if *closing.borrow_and_update() == Closing::Stopping {
            return code::GOING_AWAY;
        }
        if !self.send_everything().await {
            return code::GOING_AWAY;
        }
        let mut pings = interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
        let mut heard = Instant::now();
        loop {
            let alive = tokio::select! {
                message = self.socket.recv() => {
                    heard = Instant::now();
                    match message {
                        Some(Ok(message)) => self.receive(message).await,
                        _ => false,
                    }
                }
                message = news.recv() => match message {
                    Ok(message) => self.send(ws::Message::Text(message)).await,
                    // Too slow to follow: start over with the whole state.
                    Err(broadcast::error::RecvError::Lagged(_)) => self.send_everything().await,
                    Err(broadcast::error::RecvError::Closed) => false,
                },
                _ = pings.tick() => {
                    heard.elapsed() < SILENCE && self.send(ws::Message::Ping(Bytes::new())).await
                }
                _ = closing.changed() => match *closing.borrow() {
                    Closing::No => true,
                    Closing::NewKey => return code::BAD_KEY,
                    Closing::Stopping => return code::GOING_AWAY,
                },
            };
            if !alive {
                return code::GOING_AWAY;
            }
        }
    }

    async fn ask_for_key(&mut self, address: IpAddr) -> Result<(), u16> {
        #[derive(Deserialize)]
        #[serde(tag = "type", rename = "auth")]
        struct Auth {
            key: String,
        }
        let first = timeout(TIME_FOR_KEY, self.socket.recv()).await;
        let Ok(Some(Ok(ws::Message::Text(text)))) = first else {
            return Err(code::NO_KEY);
        };
        let auth: Auth = serde_json::from_str(&text).map_err(|_| code::BAD_KEY)?;
        let guard = &self.context.hub.guard;
        match guard.check(address, &auth.key, Instant::now()) {
            Verdict::Welcome => Ok(()),
            _ => Err(code::BAD_KEY),
        }
    }

    async fn receive(&mut self, message: ws::Message) -> bool {
        let text = match message {
            ws::Message::Text(text) => text,
            ws::Message::Close(_) => return false,
            _ => return true,
        };
        let result = serde_json::from_str::<Command>(&text)
            .map_err(|error| AppError::new("badRequest", error))
            .and_then(|command| {
                match &command {
                    Command::Play { sound } => self.held.push(sound.clone()),
                    Command::Release { sound } => self.held.retain(|id| id != sound),
                    _ => {}
                }
                self.context.deck.run(command)
            });
        match result {
            Ok(()) => true,
            Err(error) => {
                let message = json!({ "type": "error", "error": error });
                self.send(ws::Message::Text(message.to_string().into()))
                    .await
            }
        }
    }

    async fn send_everything(&mut self) -> bool {
        let message = Message::new(Topic::Everything, &self.context.deck.state());
        self.send(ws::Message::Text(message.0.to_string().into()))
            .await
    }

    async fn send(&mut self, message: ws::Message) -> bool {
        matches!(
            timeout(TIME_TO_SEND, self.socket.send(message)).await,
            Ok(Ok(()))
        )
    }

    async fn close(&mut self, code: u16) {
        let frame = CloseFrame {
            code,
            reason: Utf8Bytes::default(),
        };
        self.send(ws::Message::Close(Some(frame))).await;
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        for sound in self.held.drain(..) {
            let _ = self.context.deck.run(Command::Release { sound });
        }
    }
}

#[cfg(test)]
mod tests;
