//! Server-sent events decoding (WHATWG `text/event-stream`) and the OpenAI-compatible
//! chat-completion chunk format. Pure functions over bytes; no I/O.

/// One server-sent event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SseEvent {
    /// The `event:` field; empty means the default `message`.
    pub event: String,
    /// The `data:` lines joined with `\n`.
    pub data: String,
    /// The last `id:` field seen, if any.
    pub id: Option<String>,
}

/// Incremental `text/event-stream` decoder. Feed it bytes split anywhere (inside a line, a
/// field name, a CRLF pair or a multibyte UTF-8 character); it returns complete events.
#[derive(Debug, Default)]
pub struct SseDecoder {
    /// Bytes of the current, unfinished line.
    line: Vec<u8>,
    /// The previous byte was a CR (a following LF belongs to the same line end).
    after_cr: bool,
    /// The stream start: a leading UTF-8 BOM is dropped.
    started: bool,
    event: String,
    data: Option<String>,
    id: Option<String>,
}

impl SseDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds bytes; returns the events they completed.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<SseEvent> {
        let mut out = Vec::new();
        for &b in bytes {
            if !self.started {
                self.line.push(b);
                if self.line.len() < 3 && [0xEF, 0xBB, 0xBF].starts_with(&self.line) {
                    continue;
                }
                self.started = true;
                let pending = std::mem::take(&mut self.line);
                let pending = if pending == [0xEF, 0xBB, 0xBF] { Vec::new() } else { pending };
                for b in pending {
                    self.byte(b, &mut out);
                }
                continue;
            }
            self.byte(b, &mut out);
        }
        out
    }

    /// Ends the stream. An event without its terminating blank line is dropped (per the SSE
    /// rules), so a truncated stream never produces half an event.
    pub fn finish(&mut self) -> Vec<SseEvent> {
        self.line.clear();
        self.data = None;
        self.event.clear();
        Vec::new()
    }

    fn byte(&mut self, b: u8, out: &mut Vec<SseEvent>) {
        match b {
            b'\n' if self.after_cr => self.after_cr = false,
            b'\n' | b'\r' => {
                self.after_cr = b == b'\r';
                let line = std::mem::take(&mut self.line);
                self.line_done(&line, out);
            }
            _ => {
                self.after_cr = false;
                self.line.push(b);
            }
        }
    }

    fn line_done(&mut self, line: &[u8], out: &mut Vec<SseEvent>) {
        let line = String::from_utf8_lossy(line);
        if line.is_empty() {
            if let Some(data) = self.data.take() {
                out.push(SseEvent { event: std::mem::take(&mut self.event), data, id: self.id.clone() });
            }
            self.event.clear();
            return;
        }
        if line.starts_with(':') {
            return; // comment / keep-alive
        }
        let (field, value) = match line.split_once(':') {
            Some((f, v)) => (f.to_string(), v.strip_prefix(' ').unwrap_or(v).to_string()),
            None => (line.to_string(), String::new()),
        };
        match field.as_str() {
            "data" => match &mut self.data {
                Some(d) => {
                    d.push('\n');
                    d.push_str(&value);
                }
                None => self.data = Some(value),
            },
            "event" => self.event = value,
            "id" if !value.contains('\0') => self.id = Some(value),
            _ => {}
        }
    }
}

/// One parsed chat-completion stream chunk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatDelta {
    /// `choices[0].delta.content` (or `.text` for completion-style servers).
    pub content: String,
    /// `choices[0].finish_reason` when present.
    pub finish_reason: Option<String>,
    /// The `model` field when present.
    pub model: Option<String>,
    /// `true` for the `[DONE]` sentinel.
    pub done: bool,
    /// A provider error message carried in the stream (`{"error": {...}}`).
    pub error: Option<String>,
}

/// Parses the `data` of one SSE event from an OpenAI-compatible `/chat/completions` stream.
pub fn parse_chat_delta(data: &str) -> Result<ChatDelta, String> {
    let data = data.trim();
    if data == "[DONE]" {
        return Ok(ChatDelta { done: true, ..Default::default() });
    }
    let v: serde_json::Value = serde_json::from_str(data).map_err(|e| format!("not JSON: {e}"))?;
    let mut d = ChatDelta { model: v.get("model").and_then(|m| m.as_str()).map(String::from), ..Default::default() };
    if let Some(err) = v.get("error") {
        let msg = err.get("message").and_then(|m| m.as_str()).map(String::from).unwrap_or_else(|| err.to_string());
        d.error = Some(msg);
        return Ok(d);
    }
    if let Some(choice) = v.get("choices").and_then(|c| c.get(0)) {
        let content = choice
            .get("delta")
            .and_then(|d| d.get("content"))
            .or_else(|| choice.get("text"))
            .and_then(|c| c.as_str())
            .unwrap_or("");
        d.content = content.to_string();
        d.finish_reason = choice.get("finish_reason").and_then(|f| f.as_str()).map(String::from);
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STREAM: &str = ": keep-alive\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"root = Card([\"}}]}\r\n\r\nevent: message\ndata: {\"choices\":[{\"delta\":{\"content\":\"Text(\\\"Grüße 🌍\\\")])\"},\"finish_reason\":null}]}\n\ndata: first\ndata: second\n\ndata: [DONE]\n\n";

    fn decode_all(parts: &[&[u8]]) -> Vec<SseEvent> {
        let mut d = SseDecoder::new();
        let mut out = Vec::new();
        for p in parts {
            out.extend(d.feed(p));
        }
        out
    }

    #[test]
    fn every_two_way_split_gives_the_same_events() {
        let bytes = STREAM.as_bytes();
        let whole = decode_all(&[bytes]);
        assert_eq!(whole.len(), 4);
        assert_eq!(whole[2].data, "first\nsecond");
        assert_eq!(whole[3].data, "[DONE]");
        let text: String = whole[..2].iter().map(|e| parse_chat_delta(&e.data).unwrap().content).collect();
        assert_eq!(text, "root = Card([Text(\"Grüße 🌍\")])");
        for i in 0..bytes.len() {
            assert_eq!(decode_all(&[&bytes[..i], &bytes[i..]]), whole, "split at {i}");
        }
        // Byte at a time (splits inside every multibyte character and CRLF pair).
        let singles: Vec<&[u8]> = bytes.chunks(1).collect();
        assert_eq!(decode_all(&singles), whole);
    }

    #[test]
    fn bom_comments_and_missing_blank_line() {
        let mut d = SseDecoder::new();
        let ev = d.feed(b"\xEF\xBB\xBFdata: a\n\ndata: tail-without-end");
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].data, "a");
        assert!(d.finish().is_empty());
    }

    #[test]
    fn chat_delta_shapes() {
        assert!(parse_chat_delta("[DONE]").unwrap().done);
        let e = parse_chat_delta(r#"{"error":{"message":"rate limited"}}"#).unwrap();
        assert_eq!(e.error.as_deref(), Some("rate limited"));
        let f = parse_chat_delta(r#"{"model":"m","choices":[{"delta":{},"finish_reason":"stop"}]}"#).unwrap();
        assert_eq!((f.content.as_str(), f.finish_reason.as_deref(), f.model.as_deref()), ("", Some("stop"), Some("m")));
        assert!(parse_chat_delta("{oops").is_err());
    }
}
