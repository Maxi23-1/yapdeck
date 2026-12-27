use std::collections::HashMap;
use std::error::Error;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{stream, StreamExt, TryStreamExt};
use reqwest::header::{ACCEPT_LANGUAGE, CONTENT_TYPE};
use reqwest::{redirect, Client, RequestBuilder, Url};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::guard::{is_public, PrivateAddress, PublicDns};
use crate::SourceError;

const USER_AGENT: &str = concat!(
    "Yapdeck/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/Maxi23-1/yapdeck)"
);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest silence tolerated between two pieces of an answer.
const READ_TIMEOUT: Duration = Duration::from_secs(20);
/// Page and API requests; downloads are only bound by `READ_TIMEOUT`.
const PAGE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_PAGE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_REQUESTS_PER_HOST: usize = 6;
const RETRY_DELAYS: [Duration; 2] = [Duration::from_millis(400), Duration::from_millis(1200)];

pub(crate) struct Http {
    client: Client,
    lanes: Mutex<HashMap<String, Arc<Semaphore>>>,
}

/// An open answer. Holds the host's lane until it is dropped.
pub(crate) struct Response {
    inner: reqwest::Response,
    _lane: OwnedSemaphorePermit,
}

impl Response {
    /// Address after redirects.
    pub fn url(&self) -> &Url {
        self.inner.url()
    }

    /// Media type without parameters, in lower case.
    pub fn content_type(&self) -> String {
        let value = self.inner.headers().get(CONTENT_TYPE);
        let value = value.and_then(|value| value.to_str().ok()).unwrap_or("");
        let essence = value.split(';').next().unwrap_or("");
        essence.trim().to_ascii_lowercase()
    }

    /// Writes the body to `file`, refusing to go over `limit` bytes. Returns its SHA-256 in hex.
    pub async fn save(
        mut self,
        file: &Path,
        limit: u64,
        progress: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<String, SourceError> {
        let total = self.inner.content_length();
        if total.is_some_and(|total| total > limit) {
            return Err(too_large(limit));
        }
        let mut output = tokio::io::BufWriter::new(tokio::fs::File::create(file).await?);
        let mut hasher = Sha256::new();
        let mut written = 0u64;
        while let Some(chunk) = self.inner.chunk().await.map_err(classify)? {
            written += chunk.len() as u64;
            if written > limit {
                return Err(too_large(limit));
            }
            hasher.update(&chunk);
            output.write_all(&chunk).await?;
            if let Some(total) = total.filter(|total| *total > 0) {
                progress((written as f32 / total as f32).min(1.0));
            }
        }
        output.flush().await?;
        Ok(hex(&hasher.finalize()))
    }

    async fn bytes(mut self, limit: u64) -> Result<Vec<u8>, SourceError> {
        let mut body = Vec::new();
        while let Some(chunk) = self.inner.chunk().await.map_err(classify)? {
            if (body.len() + chunk.len()) as u64 > limit {
                return Err(SourceError::Changed(self.host()));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    fn host(&self) -> String {
        self.url().host_str().unwrap_or("the site").to_owned()
    }
}

/// SHA-256 in hex.
pub(crate) fn hash(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn too_large(limit: u64) -> SourceError {
    SourceError::Unsupported(format!("larger than {} MB", limit / 1024 / 1024))
}

impl Http {
    pub fn new() -> Self {
        let redirects = redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 8 {
                attempt.error("too many redirects")
            } else if is_public(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error(PrivateAddress)
            }
        });
        let client = Client::builder()
            .user_agent(USER_AGENT)
            .https_only(true)
            .redirect(redirects)
            .dns_resolver(PublicDns)
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build()
            .expect("the HTTP client options are fixed and valid");
        Self {
            client,
            lanes: Mutex::new(HashMap::new()),
        }
    }

    pub async fn open(&self, url: &Url) -> Result<Response, SourceError> {
        self.send(url, |client| client.get(url.clone())).await
    }

    pub async fn text(&self, url: &Url) -> Result<String, SourceError> {
        let body = self
            .read(url, |client| {
                client.get(url.clone()).header(ACCEPT_LANGUAGE, "en")
            })
            .await?;
        Ok(String::from_utf8_lossy(&body).into_owned())
    }

    pub async fn json(&self, url: &Url) -> Result<Value, SourceError> {
        let body = self.read(url, |client| client.get(url.clone())).await?;
        parse(url, &body)
    }

    /// Like `json`, with one more header.
    pub async fn json_as(
        &self,
        url: &Url,
        (name, value): (&str, &str),
    ) -> Result<Value, SourceError> {
        let body = self
            .read(url, |client| client.get(url.clone()).header(name, value))
            .await?;
        parse(url, &body)
    }

    pub async fn post(&self, url: &Url, body: &Value) -> Result<Value, SourceError> {
        let body = self
            .read(url, |client| client.post(url.clone()).json(body))
            .await?;
        parse(url, &body)
    }

    /// Like `post`, with a token that says who is asking.
    pub async fn post_as(
        &self,
        url: &Url,
        body: &Value,
        token: &str,
    ) -> Result<Value, SourceError> {
        let body = self
            .read(url, |client| {
                client.post(url.clone()).bearer_auth(token).json(body)
            })
            .await?;
        parse(url, &body)
    }

    /// Downloads several addresses at once and writes them to `file` one after another.
    pub async fn save_pieces(
        &self,
        urls: &[Url],
        file: &Path,
        limit: u64,
        progress: &(dyn Fn(f32) + Send + Sync),
    ) -> Result<(), SourceError> {
        if let [only] = urls {
            let answer = self.open(only).await?;
            return answer.save(file, limit, progress).await.map(drop);
        }
        let mut output = tokio::io::BufWriter::new(tokio::fs::File::create(file).await?);
        let pieces: Vec<_> = urls.iter().map(|url| self.piece(url, limit)).collect();
        let mut pieces = stream::iter(pieces).buffered(MAX_REQUESTS_PER_HOST);
        let (mut written, mut done) = (0, 0);
        while let Some(piece) = pieces.try_next().await? {
            written += piece.len() as u64;
            if written > limit {
                return Err(too_large(limit));
            }
            output.write_all(&piece).await?;
            done += 1;
            progress(done as f32 / urls.len() as f32);
        }
        Ok(output.flush().await?)
    }

    /// Many pieces mean many chances for a dropped connection, so each gets a second try.
    async fn piece(&self, url: &Url, limit: u64) -> Result<Vec<u8>, SourceError> {
        let load = || async { self.open(url).await?.bytes(limit).await };
        match load().await {
            Err(SourceError::Timeout | SourceError::Other(_)) => load().await,
            result => result,
        }
    }

    async fn read(
        &self,
        url: &Url,
        request: impl Fn(&Client) -> RequestBuilder,
    ) -> Result<Vec<u8>, SourceError> {
        let answer = async { self.send(url, request).await?.bytes(MAX_PAGE_BYTES).await };
        tokio::time::timeout(PAGE_TIMEOUT, answer)
            .await
            .map_err(|_| SourceError::Timeout)?
    }

    async fn send(
        &self,
        url: &Url,
        request: impl Fn(&Client) -> RequestBuilder,
    ) -> Result<Response, SourceError> {
        let mut delays = RETRY_DELAYS.iter();
        loop {
            let lane = self.lane(url).await;
            let result = match request(&self.client).send().await {
                Ok(response) => response.error_for_status(),
                Err(error) => Err(error),
            };
            let error = match result {
                Ok(inner) => return Ok(Response { inner, _lane: lane }),
                Err(error) => error,
            };
            drop(lane);
            match delays.next() {
                Some(delay) if is_transient(&error) => tokio::time::sleep(*delay).await,
                _ => return Err(classify(error)),
            }
        }
    }

    async fn lane(&self, url: &Url) -> OwnedSemaphorePermit {
        let host = url.host_str().unwrap_or_default().to_owned();
        let lane = {
            let mut lanes = self.lanes.lock().unwrap_or_else(|e| e.into_inner());
            // Pasted links can name any host, so lanes nobody holds are not kept around.
            lanes.retain(|_, lane| Arc::strong_count(lane) > 1);
            let new = || Arc::new(Semaphore::new(MAX_REQUESTS_PER_HOST));
            lanes.entry(host).or_insert_with(new).clone()
        };
        lane.acquire_owned().await.expect("lanes are never closed")
    }
}

fn parse(url: &Url, body: &[u8]) -> Result<Value, SourceError> {
    serde_json::from_slice(body)
        .map_err(|_| SourceError::Changed(url.host_str().unwrap_or("the site").to_owned()))
}

fn is_transient(error: &reqwest::Error) -> bool {
    match error.status() {
        Some(status) => matches!(status.as_u16(), 500 | 502 | 503 | 504),
        None => {
            let gave_up = error.is_timeout() || error.is_redirect() || error.is_builder();
            !gave_up && !is_private_address(error)
        }
    }
}

fn classify(error: reqwest::Error) -> SourceError {
    if is_private_address(&error) {
        SourceError::Unsupported("not a public https link".into())
    } else {
        error.into()
    }
}

fn is_private_address(error: &reqwest::Error) -> bool {
    let mut cause = error.source();
    while let Some(current) = cause {
        if current.is::<PrivateAddress>() {
            return true;
        }
        cause = current.source();
    }
    false
}
