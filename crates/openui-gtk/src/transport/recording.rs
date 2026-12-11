//! The replay recording format (`openui-gtk-recording/1`): the raw chunks of one streamed
//! reply with their arrival times, the prompt, an optional model id, the SHA-256 of the full
//! text and the provenance label.
//!
//! JSON shape:
//!
//! ```json
//! {
//!   "format": "openui-gtk-recording/1",
//!   "id": "inventory-restock",
//!   "title": "Inventory: restock board",
//!   "provenance": "authored-fixture",          // or "live"
//!   "model": null,                              // the model id for live recordings
//!   "prompt": "Build a restock board ...",
//!   "library": "intelligent-ui",
//!   "tools": ["list_items", "restock_item"],
//!   "created": "2026-12-11",
//!   "end": "done",                              // "done", "cancelled" or "error"
//!   "notes": "...",
//!   "chunks": [{"t_ms": 0, "text": "root = "}, ...],
//!   "final_sha256": "<hex of the concatenated chunk text>"
//! }
//! ```
//!
//! Loading checks the format tag, the timestamps (non-decreasing) and the hash, so an edited
//! chunk list is rejected instead of replayed as if it were the recorded reply.

use std::time::Instant;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The format tag written into every recording.
pub const RECORDING_FORMAT: &str = "openui-gtk-recording/1";

/// The note stored with authored fixtures.
pub const AUTHORED_NOTE: &str = "Authored fixture: a hand-written OpenUI Lang program, cut into chunks with \
     deterministic synthetic timing by openui_gtk::transport::author_fixture. It is not model output.";

/// Where a recording's text came from. Hosts must show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provenance {
    /// Captured from a model reply as it streamed.
    Live,
    /// Written by a person (a fixture), replayed with synthetic timing.
    AuthoredFixture,
}

impl Provenance {
    pub fn as_str(self) -> &'static str {
        match self {
            Provenance::Live => "live",
            Provenance::AuthoredFixture => "authored-fixture",
        }
    }

    /// A label for people: "Live model recording" or "Authored fixture".
    pub fn label(self) -> &'static str {
        match self {
            Provenance::Live => "Live model recording",
            Provenance::AuthoredFixture => "Authored fixture",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "live" => Some(Provenance::Live),
            "authored-fixture" => Some(Provenance::AuthoredFixture),
            _ => None,
        }
    }
}

/// How the recorded stream ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StreamEnd {
    Done,
    Cancelled,
    Error,
}

impl StreamEnd {
    pub fn as_str(self) -> &'static str {
        match self {
            StreamEnd::Done => "done",
            StreamEnd::Cancelled => "cancelled",
            StreamEnd::Error => "error",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "done" => Some(StreamEnd::Done),
            "cancelled" => Some(StreamEnd::Cancelled),
            "error" => Some(StreamEnd::Error),
            _ => None,
        }
    }
}

/// One chunk and when it arrived, in milliseconds since the first byte of the stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedChunk {
    pub t_ms: u64,
    pub text: String,
}

/// A recorded (or authored) stream. See the module docs for the JSON shape.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Recording {
    pub id: String,
    pub title: String,
    pub provenance: Provenance,
    pub model: Option<String>,
    pub prompt: String,
    pub library: String,
    pub tools: Vec<String>,
    pub created: String,
    pub end: StreamEnd,
    pub notes: Option<String>,
    pub chunks: Vec<RecordedChunk>,
    pub final_sha256: String,
}

/// Lowercase hex SHA-256 of `text`.
pub fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

impl Recording {
    /// The concatenated chunk text (the full program as streamed).
    pub fn full_text(&self) -> String {
        self.chunks.iter().map(|c| c.text.as_str()).collect()
    }

    /// Time of the last chunk.
    pub fn duration_ms(&self) -> u64 {
        self.chunks.last().map_or(0, |c| c.t_ms)
    }

    /// Checks the hash and the timestamps.
    pub fn verify(&self) -> Result<(), String> {
        let mut last = 0;
        for (i, c) in self.chunks.iter().enumerate() {
            if c.t_ms < last {
                return Err(format!("chunk {i}: time goes backwards ({} < {last})", c.t_ms));
            }
            last = c.t_ms;
        }
        let actual = sha256_hex(&self.full_text());
        if actual != self.final_sha256 {
            return Err(format!("final_sha256 mismatch: recorded {}, chunks hash to {actual}", self.final_sha256));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "format": RECORDING_FORMAT,
            "id": self.id,
            "title": self.title,
            "provenance": self.provenance.as_str(),
            "model": self.model,
            "prompt": self.prompt,
            "library": self.library,
            "tools": self.tools,
            "created": self.created,
            "end": self.end.as_str(),
            "notes": self.notes,
            "chunks": self.chunks.iter().map(|c| json!({"t_ms": c.t_ms, "text": c.text})).collect::<Vec<_>>(),
            "final_sha256": self.final_sha256,
        })
    }

    /// Pretty JSON with a trailing newline (the on-disk form).
    pub fn to_json_string(&self) -> String {
        let mut s = serde_json::to_string_pretty(&self.to_json()).unwrap_or_default();
        s.push('\n');
        s
    }

    /// Parses and [`Recording::verify`]s a recording.
    pub fn from_json_str(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        Self::from_json(&v)
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
        if s("format").as_deref() != Some(RECORDING_FORMAT) {
            return Err(format!("format is not {RECORDING_FORMAT}"));
        }
        let provenance = s("provenance").and_then(|p| Provenance::parse(&p)).ok_or("missing or unknown provenance")?;
        let mut chunks = Vec::new();
        for (i, c) in v.get("chunks").and_then(Value::as_array).ok_or("missing chunks")?.iter().enumerate() {
            let t_ms = c.get("t_ms").and_then(Value::as_u64).ok_or(format!("chunk {i}: missing t_ms"))?;
            let text = c.get("text").and_then(Value::as_str).ok_or(format!("chunk {i}: missing text"))?;
            chunks.push(RecordedChunk { t_ms, text: text.to_string() });
        }
        let rec = Recording {
            id: s("id").ok_or("missing id")?,
            title: s("title").unwrap_or_default(),
            provenance,
            model: s("model"),
            prompt: s("prompt").unwrap_or_default(),
            library: s("library").unwrap_or_default(),
            tools: v
                .get("tools")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                .unwrap_or_default(),
            created: s("created").unwrap_or_default(),
            end: s("end").and_then(|e| StreamEnd::parse(&e)).unwrap_or(StreamEnd::Done),
            notes: s("notes"),
            chunks,
            final_sha256: s("final_sha256").ok_or("missing final_sha256")?,
        };
        rec.verify()?;
        Ok(rec)
    }
}

/// Captures a live stream as it arrives (call [`Recorder::chunk`] for every chunk, in order).
#[derive(Debug)]
pub struct Recorder {
    started: Option<Instant>,
    chunks: Vec<RecordedChunk>,
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder {
    pub fn new() -> Self {
        Self { started: None, chunks: Vec::new() }
    }

    /// Records `text` with the time since the first chunk.
    pub fn chunk(&mut self, text: &str) {
        let start = *self.started.get_or_insert_with(Instant::now);
        self.chunks.push(RecordedChunk { t_ms: start.elapsed().as_millis() as u64, text: text.to_string() });
    }

    /// Chunks so far.
    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// Builds a [`Provenance::Live`] recording. `created` is a date string chosen by the host.
    #[allow(clippy::too_many_arguments)]
    pub fn finish(
        self,
        id: &str,
        title: &str,
        model: Option<&str>,
        prompt: &str,
        tools: Vec<String>,
        created: &str,
        end: StreamEnd,
    ) -> Recording {
        let text: String = self.chunks.iter().map(|c| c.text.as_str()).collect();
        Recording {
            id: id.to_string(),
            title: title.to_string(),
            provenance: Provenance::Live,
            model: model.map(String::from),
            prompt: prompt.to_string(),
            library: "intelligent-ui".into(),
            tools,
            created: created.to_string(),
            end,
            notes: None,
            chunks: self.chunks,
            final_sha256: sha256_hex(&text),
        }
    }
}

/// Turns a hand-written program into an [`Provenance::AuthoredFixture`] recording: the text is
/// cut into chunks of 2 to 24 bytes (at UTF-8 boundaries) with 15 to 70 ms between them, from
/// a generator seeded with `id`, so the same input always gives the same recording.
pub fn author_fixture(id: &str, title: &str, prompt: &str, source: &str, tools: Vec<String>) -> Recording {
    let mut seed: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes() {
        seed ^= b as u64;
        seed = seed.wrapping_mul(0x0100_0000_01b3);
    }
    let mut next = move |lo: u64, hi: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        lo + seed % (hi - lo + 1)
    };
    let mut chunks = Vec::new();
    let mut t = 0;
    let mut rest = source;
    while !rest.is_empty() {
        let mut n = (next(2, 24) as usize).min(rest.len());
        while !rest.is_char_boundary(n) {
            n += 1;
        }
        chunks.push(RecordedChunk { t_ms: t, text: rest[..n].to_string() });
        rest = &rest[n..];
        t += next(15, 70);
    }
    Recording {
        id: id.to_string(),
        title: title.to_string(),
        provenance: Provenance::AuthoredFixture,
        model: None,
        prompt: prompt.to_string(),
        library: "intelligent-ui".into(),
        tools,
        created: String::new(),
        end: StreamEnd::Done,
        notes: Some(AUTHORED_NOTE.to_string()),
        chunks,
        final_sha256: sha256_hex(source),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_fixture_roundtrip_and_tamper_check() {
        let src = "root = Card([Title(\"Grüße\"), t])\nt = Text(\"ok\")\n";
        let a = author_fixture("x", "X", "p", src, vec!["t".into()]);
        assert_eq!(a, author_fixture("x", "X", "p", src, vec!["t".into()]), "deterministic");
        assert_eq!(a.full_text(), src);
        assert_eq!(a.provenance, Provenance::AuthoredFixture);
        assert!(a.chunks.len() > 2);
        let back = Recording::from_json_str(&a.to_json_string()).unwrap();
        assert_eq!(back, a);
        let mut bad = a.to_json();
        bad["chunks"][0]["text"] = json!("rot = ");
        assert!(Recording::from_json(&bad).unwrap_err().contains("final_sha256"));
        let mut bad = a.to_json();
        bad["provenance"] = json!("model");
        assert!(Recording::from_json(&bad).is_err());
    }

    #[test]
    fn recorder_marks_live() {
        let mut r = Recorder::new();
        r.chunk("root = ");
        r.chunk("Text(\"a\")");
        let rec = r.finish("id", "t", Some("m"), "p", vec![], "2026-12-11", StreamEnd::Done);
        assert_eq!(rec.provenance, Provenance::Live);
        assert_eq!(rec.full_text(), "root = Text(\"a\")");
        rec.verify().unwrap();
    }
}
