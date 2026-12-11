//! Getting OpenUI Lang text into a view: labelled replay recordings and an optional live
//! OpenAI-compatible SSE client. Feature `transport` (recordings, replay, SSE decoding);
//! feature `live` adds the HTTP client.
//!
//! Both sources produce the same [`StreamEvent`]s, so a host feeds a view through one code
//! path whether the text comes from a model or from a recording:
//!
//! ```no_run
//! # #[cfg(feature = "transport")] {
//! use openui_gtk::transport::{ReplayPlayer, Recording, StreamEvent};
//! # gtk::init().unwrap();
//! # let view = openui_gtk::OpenUiView::new(openui_gtk::Library::intelligent_ui(), Default::default());
//! let recording = Recording::from_json_str(&std::fs::read_to_string("recordings/x.json").unwrap()).unwrap();
//! let v = view.clone();
//! let player = ReplayPlayer::new(recording, move |event| match event {
//!     StreamEvent::Chunk(text) => { let _ = v.push(&text); }
//!     StreamEvent::Done => { let _ = v.finish(); }
//!     StreamEvent::Error(e) => { eprintln!("{e}"); v.cancel(); }
//! });
//! player.play();
//! # }
//! ```
//!
//! Provenance is part of the format: a [`Recording`] is either [`Provenance::Live`] (captured
//! from a model by [`Recorder`]) or [`Provenance::AuthoredFixture`] (hand-written text cut
//! into chunks by [`author_fixture`]). Hosts must show the label; an authored fixture is never
//! model output.

mod recording;
mod replay;
mod sse;

#[cfg(feature = "live")]
mod http;
#[cfg(feature = "live")]
mod live;

pub use recording::{
    AUTHORED_NOTE, Provenance, RECORDING_FORMAT, RecordedChunk, Recorder, Recording, StreamEnd, author_fixture,
    sha256_hex,
};
pub use replay::{PlayerState, ReplayPlayer};
pub use sse::{ChatDelta, SseDecoder, SseEvent, parse_chat_delta};

#[cfg(feature = "live")]
pub use live::{ChatMessage, LiveConfig, LiveStream, Secret};

/// One step of a streamed reply, from a live model or a replay.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamEvent {
    /// More program text (any split; UTF-8 complete).
    Chunk(String),
    /// The reply ended normally (`[DONE]`, a finish reason, or the last recorded chunk).
    Done,
    /// The reply ended with an error; no more events follow.
    Error(TransportError),
}

/// Why a stream failed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TransportErrorKind {
    /// Missing or invalid configuration (no model, bad URL).
    Config,
    /// Could not connect or the connection broke while writing.
    Connect,
    /// The server answered with a non-success HTTP status.
    Http(u16),
    /// No data within the idle timeout, or the whole reply took longer than allowed.
    Timeout,
    /// The connection closed before the reply ended.
    Disconnected,
    /// The server sent something that is not valid HTTP / SSE / chat-completion JSON.
    Protocol,
    /// The provider reported an error inside the stream.
    Provider,
    /// The host cancelled the stream.
    Cancelled,
}

/// A transport failure. The message never contains the API key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransportError {
    pub kind: TransportErrorKind,
    pub message: String,
}

impl TransportError {
    pub fn new(kind: TransportErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match &self.kind {
            TransportErrorKind::Config => "configuration".to_string(),
            TransportErrorKind::Connect => "connection".to_string(),
            TransportErrorKind::Http(code) => format!("HTTP {code}"),
            TransportErrorKind::Timeout => "timeout".to_string(),
            TransportErrorKind::Disconnected => "disconnected".to_string(),
            TransportErrorKind::Protocol => "protocol".to_string(),
            TransportErrorKind::Provider => "provider".to_string(),
            TransportErrorKind::Cancelled => "cancelled".to_string(),
        };
        write!(f, "{kind}: {}", self.message)
    }
}

impl std::error::Error for TransportError {}
