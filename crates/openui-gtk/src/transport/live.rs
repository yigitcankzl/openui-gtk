//! Optional live transport: an OpenAI-compatible `/chat/completions` SSE client (feature
//! `live`). Network and decoding run on a worker thread; events reach the host through a
//! bounded channel the host drains on the GTK main thread.
//!
//! Configuration comes from the environment only ([`LiveConfig::from_env`]):
//!
//! | Variable | Meaning |
//! | --- | --- |
//! | `OPENUI_MODEL` | model id; live mode is off when it is unset |
//! | `OPENAI_BASE_URL` | API base, e.g. `https://api.openai.com/v1` or a local server (default: that URL) |
//! | `OPENAI_API_KEY` | bearer key; optional for local servers. Never logged, never recorded |
//! | `OPENUI_TIMEOUT_SECS` | whole-reply limit (default 120) |
//!
//! Nothing here runs unless the host calls [`LiveStream::start`].

use std::io::Read;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::http::{self, Url};
use super::sse::{SseDecoder, parse_chat_delta};
use super::{StreamEvent, TransportError, TransportErrorKind};

/// A secret string: `Debug` and `Display` never show it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }

    /// The secret itself; only for building the request header.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

impl std::fmt::Display for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

/// Endpoint and limits for a live stream.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct LiveConfig {
    /// API base URL; the client posts to `<base>/chat/completions`.
    pub base_url: String,
    pub model: String,
    pub api_key: Option<Secret>,
    pub connect_timeout: Duration,
    /// Longest silence between two reads before the stream fails with a timeout.
    pub idle_timeout: Duration,
    /// Longest whole reply.
    pub total_timeout: Duration,
    /// Events buffered between the worker and the host; a full channel blocks the worker.
    pub channel_capacity: usize,
    /// Sampling temperature sent with the request (`None` leaves the server default).
    pub temperature: Option<f64>,
}

impl LiveConfig {
    pub fn new(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            api_key: None,
            connect_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(30),
            total_timeout: Duration::from_secs(120),
            channel_capacity: 64,
            temperature: None,
        }
    }

    pub fn with_api_key(mut self, key: Secret) -> Self {
        self.api_key = Some(key);
        self
    }

    pub fn with_timeouts(mut self, connect: Duration, idle: Duration, total: Duration) -> Self {
        self.connect_timeout = connect;
        self.idle_timeout = idle;
        self.total_timeout = total;
        self
    }

    pub fn with_channel_capacity(mut self, n: usize) -> Self {
        self.channel_capacity = n.max(1);
        self
    }

    /// Reads the variables in the module docs; `None` when `OPENUI_MODEL` is unset or empty.
    pub fn from_env() -> Option<Self> {
        Self::from_vars(|k| std::env::var(k).ok())
    }

    /// [`LiveConfig::from_env`] with a custom lookup (tests).
    pub fn from_vars(get: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let model = get("OPENUI_MODEL").filter(|m| !m.trim().is_empty())?;
        let base = get("OPENAI_BASE_URL")
            .filter(|b| !b.trim().is_empty())
            .unwrap_or_else(|| "https://api.openai.com/v1".to_string());
        let mut c = LiveConfig::new(base.trim(), model.trim());
        if let Some(k) = get("OPENAI_API_KEY").filter(|k| !k.trim().is_empty()) {
            c.api_key = Some(Secret::new(k.trim()));
        }
        if let Some(t) = get("OPENUI_TIMEOUT_SECS").and_then(|t| t.parse::<u64>().ok()) {
            c.total_timeout = Duration::from_secs(t.max(1));
        }
        Some(c)
    }

    /// The host part of the base URL, for display (no path, no credentials).
    pub fn endpoint_host(&self) -> String {
        Url::parse(&self.base_url).map(|u| format!("{}:{}", u.host, u.port)).unwrap_or_else(|_| "invalid URL".into())
    }
}

/// One chat message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self { role: "system".into(), content: content.into() }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self { role: "user".into(), content: content.into() }
    }
}

/// A running live stream. Drain it with [`LiveStream::try_next`] on the main thread (for
/// example from a `glib::timeout_add_local` every few milliseconds). Dropping it cancels.
pub struct LiveStream {
    rx: Receiver<StreamEvent>,
    cancelled: Arc<AtomicBool>,
    socket: Arc<Mutex<Option<TcpStream>>>,
    worker: Option<JoinHandle<()>>,
    finished: bool,
    model: String,
}

impl std::fmt::Debug for LiveStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveStream").field("model", &self.model).field("finished", &self.finished).finish()
    }
}

impl LiveStream {
    /// Starts a streamed chat completion on a worker thread.
    pub fn start(config: &LiveConfig, messages: &[ChatMessage]) -> LiveStream {
        let (tx, rx) = sync_channel(config.channel_capacity.max(1));
        let cancelled = Arc::new(AtomicBool::new(false));
        let socket: Arc<Mutex<Option<TcpStream>>> = Arc::new(Mutex::new(None));
        let body = request_body(config, messages);
        let worker = {
            let config = config.clone();
            let cancelled = cancelled.clone();
            let socket = socket.clone();
            std::thread::Builder::new()
                .name("openui-live-sse".into())
                .spawn(move || {
                    let outcome = run(&config, &body, &tx, &cancelled, &socket);
                    if cancelled.load(Ordering::SeqCst) {
                        return;
                    }
                    let last = match outcome {
                        Ok(()) => StreamEvent::Done,
                        Err(e) => StreamEvent::Error(redact_error(e, &config)),
                    };
                    let _ = tx.send(last);
                })
                .ok()
        };
        LiveStream { rx, cancelled, socket, worker, finished: false, model: config.model.clone() }
    }

    /// The next event if one is ready. After `Done` or an `Error` it returns `None` forever.
    /// A worker that died without a final event yields a `Disconnected` error.
    pub fn try_next(&mut self) -> Option<StreamEvent> {
        if self.finished {
            return None;
        }
        match self.rx.try_recv() {
            Ok(ev) => {
                if !matches!(ev, StreamEvent::Chunk(_)) {
                    self.finished = true;
                }
                Some(ev)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.finished = true;
                if self.cancelled.load(Ordering::SeqCst) {
                    None
                } else {
                    Some(StreamEvent::Error(TransportError::new(
                        TransportErrorKind::Disconnected,
                        "the stream worker stopped",
                    )))
                }
            }
        }
    }

    /// Whether `Done` or an error was delivered, or the stream was cancelled.
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Stops now without blocking: the socket is shut down (a blocked read returns at once),
    /// the channel is closed (a worker waiting on a full channel wakes up) and no further event
    /// is delivered. The worker thread then exits on its own; a worker still connecting exits
    /// when the connect attempt ends (at most the connect timeout).
    pub fn cancel(&mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.finished = true;
        if let Some(s) = self.socket.lock().ok().and_then(|g| g.as_ref().and_then(|s| s.try_clone().ok())) {
            http::shutdown(&s);
        }
        let (_tx, closed) = sync_channel(1);
        drop(std::mem::replace(&mut self.rx, closed));
        self.worker.take();
    }

    /// Waits for the worker thread to end (tests and orderly shutdown).
    pub fn join(&mut self) {
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

impl Drop for LiveStream {
    fn drop(&mut self) {
        if !self.finished {
            self.cancel();
        }
    }
}

fn request_body(config: &LiveConfig, messages: &[ChatMessage]) -> Vec<u8> {
    let mut v = serde_json::json!({
        "model": config.model,
        "stream": true,
        "messages": messages.iter().map(|m| serde_json::json!({"role": m.role, "content": m.content})).collect::<Vec<_>>(),
    });
    if let Some(t) = config.temperature {
        v["temperature"] = serde_json::json!(t);
    }
    serde_json::to_vec(&v).unwrap_or_default()
}

/// Removes the key from an error message, should a server echo it.
fn redact_error(mut e: TransportError, config: &LiveConfig) -> TransportError {
    if let Some(k) = &config.api_key
        && !k.expose().is_empty()
    {
        e.message = e.message.replace(k.expose(), "[redacted]");
    }
    e.message = crate::inspect::redact_text(&e.message);
    e
}

fn run(
    config: &LiveConfig,
    body: &[u8],
    tx: &SyncSender<StreamEvent>,
    cancelled: &AtomicBool,
    socket: &Mutex<Option<TcpStream>>,
) -> Result<(), TransportError> {
    let start = Instant::now();
    let url = Url::parse(&config.base_url)?.join("chat/completions");
    let mut headers = Vec::new();
    if let Some(k) = &config.api_key {
        headers.push(("Authorization", format!("Bearer {}", k.expose())));
    }
    let mut resp = http::post(&url, &headers, body, config.connect_timeout, config.idle_timeout, |s| {
        if let Ok(mut g) = socket.lock() {
            *g = Some(s);
        }
    })?;
    if cancelled.load(Ordering::SeqCst) {
        return Err(TransportError::new(TransportErrorKind::Cancelled, "cancelled"));
    }
    if !(200..300).contains(&resp.status) {
        let mut text = Vec::new();
        let _ = (&mut resp).take(8 * 1024).read_to_end(&mut text);
        let text = String::from_utf8_lossy(&text);
        let detail = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.pointer("/error/message").and_then(|m| m.as_str()).map(String::from))
            .unwrap_or_else(|| text.chars().take(300).collect());
        return Err(TransportError::new(TransportErrorKind::Http(resp.status), detail));
    }
    if let Some(ct) = resp.header("content-type")
        && !ct.contains("text/event-stream")
    {
        return Err(TransportError::new(TransportErrorKind::Protocol, format!("expected text/event-stream, got {ct}")));
    }
    let mut decoder = SseDecoder::new();
    let mut buf = vec![0u8; 8192];
    let mut finish_reason = false;
    loop {
        if start.elapsed() > config.total_timeout {
            return Err(TransportError::new(
                TransportErrorKind::Timeout,
                format!("the reply took longer than {} s", config.total_timeout.as_secs()),
            ));
        }
        let n = match resp.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                if cancelled.load(Ordering::SeqCst) {
                    return Err(TransportError::new(TransportErrorKind::Cancelled, "cancelled"));
                }
                return Err(http::io_error(e));
            }
        };
        if cancelled.load(Ordering::SeqCst) {
            return Err(TransportError::new(TransportErrorKind::Cancelled, "cancelled"));
        }
        if n == 0 {
            decoder.finish();
            if finish_reason {
                return Ok(());
            }
            return Err(TransportError::new(
                TransportErrorKind::Disconnected,
                "the connection closed before the reply ended ([DONE] missing)",
            ));
        }
        for ev in decoder.feed(&buf[..n]) {
            let delta = parse_chat_delta(&ev.data).map_err(|e| TransportError::new(TransportErrorKind::Protocol, e))?;
            if delta.done {
                return Ok(());
            }
            if let Some(err) = delta.error {
                return Err(TransportError::new(TransportErrorKind::Provider, err));
            }
            if cancelled.load(Ordering::SeqCst) {
                return Err(TransportError::new(TransportErrorKind::Cancelled, "cancelled"));
            }
            if !delta.content.is_empty() && tx.send(StreamEvent::Chunk(delta.content)).is_err() {
                return Err(TransportError::new(TransportErrorKind::Cancelled, "the receiver went away"));
            }
            if delta.finish_reason.is_some() {
                finish_reason = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_config_and_redaction() {
        let vars = |k: &str| match k {
            "OPENUI_MODEL" => Some("m-1".to_string()),
            "OPENAI_API_KEY" => Some("sk-test-SECRET-123456".to_string()),
            "OPENAI_BASE_URL" => Some("http://127.0.0.1:9/v1".to_string()),
            _ => None,
        };
        let c = LiveConfig::from_vars(vars).unwrap();
        assert_eq!(c.model, "m-1");
        assert_eq!(c.endpoint_host(), "127.0.0.1:9");
        assert!(!format!("{c:?}").contains("SECRET"));
        assert!(LiveConfig::from_vars(|_| None).is_none());
        let e = redact_error(TransportError::new(TransportErrorKind::Http(401), "bad key sk-test-SECRET-123456"), &c);
        assert!(!e.message.contains("SECRET"));
    }
}
