//! The live SSE transport against a local mock HTTP server (no real model calls).
//!
//! The mock listens on 127.0.0.1, records each request and answers with a scripted list of
//! writes (bytes + delay), so the tests control chunk boundaries, timing, disconnects and
//! status codes exactly.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openui_gtk::transport::{
    ChatMessage, LiveConfig, LiveStream, Provenance, Recorder, Secret, StreamEnd, StreamEvent, TransportErrorKind,
};

const KEY: &str = "sk-mock-SECRET-0123456789abcdef";

#[derive(Clone)]
enum Step {
    Write(Vec<u8>),
    Sleep(Duration),
    Close,
}

struct Mock {
    base: String,
    request: Arc<Mutex<String>>,
    /// Set when the server saw the client close the connection.
    client_closed: Arc<Mutex<Option<Instant>>>,
}

fn mock(script: Vec<Step>) -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let request = Arc::new(Mutex::new(String::new()));
    let client_closed = Arc::new(Mutex::new(None));
    let (req, closed) = (request.clone(), client_closed.clone());
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut head = String::new();
        let mut len = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse().unwrap();
            }
            head.push_str(&line);
            if line == "\r\n" {
                break;
            }
        }
        let mut body = vec![0; len];
        reader.read_exact(&mut body).unwrap();
        head.push_str(&String::from_utf8_lossy(&body));
        *req.lock().unwrap() = head;
        let mut out = stream;
        for step in script {
            match step {
                Step::Write(b) => {
                    if out.write_all(&b).and_then(|_| out.flush()).is_err() {
                        *closed.lock().unwrap() = Some(Instant::now());
                        return;
                    }
                }
                Step::Sleep(d) => std::thread::sleep(d),
                Step::Close => return,
            }
        }
        // Wait for the client to go away.
        let mut buf = [0u8; 16];
        let _ = out.set_read_timeout(Some(Duration::from_secs(5)));
        if let Ok(0) = out.read(&mut buf) {
            *closed.lock().unwrap() = Some(Instant::now());
        }
    });
    Mock { base, request, client_closed }
}

fn delta(text: &str) -> String {
    format!("data: {}\n\n", serde_json::json!({"model": "mock-1", "choices": [{"delta": {"content": text}}]}))
}

fn chunked(parts: &[&[u8]]) -> Vec<Step> {
    let mut steps = vec![Step::Write(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec(),
    )];
    for p in parts {
        let mut b = format!("{:x}\r\n", p.len()).into_bytes();
        b.extend_from_slice(p);
        b.extend_from_slice(b"\r\n");
        steps.push(Step::Write(b));
        steps.push(Step::Sleep(Duration::from_millis(3)));
    }
    steps
}

fn config(base: &str) -> LiveConfig {
    LiveConfig::new(base, "mock-1").with_api_key(Secret::new(KEY)).with_timeouts(
        Duration::from_secs(2),
        Duration::from_millis(600),
        Duration::from_secs(10),
    )
}

/// Drains a stream until it finishes (or 10 s pass).
fn collect(stream: &mut LiveStream) -> Vec<StreamEvent> {
    let start = Instant::now();
    let mut out = Vec::new();
    while start.elapsed() < Duration::from_secs(10) {
        match stream.try_next() {
            Some(ev) => {
                let end = !matches!(ev, StreamEvent::Chunk(_));
                out.push(ev);
                if end {
                    break;
                }
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    out
}

fn text_of(events: &[StreamEvent]) -> String {
    events.iter().filter_map(|e| if let StreamEvent::Chunk(t) = e { Some(t.as_str()) } else { None }).collect()
}

#[test]
fn chunked_sse_with_arbitrary_splits_and_done() {
    let program = "root = Card([title])\ntitle = Title(\"Grüße 🌍 stock\")\n";
    let mut sse = String::from(": hello\r\n\r\n");
    for piece in ["root = Card([", "title])\ntitle = Title(\"Gr", "üße 🌍 stock\")\n"] {
        sse.push_str(&delta(piece));
    }
    sse.push_str("data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n");
    let bytes = sse.as_bytes();
    // Network chunks cut at odd places: inside "data:", inside a multibyte char, inside CRLF.
    let cuts = [3usize, 9, 10, 57, 58, 120, 121, 122, 180, bytes.len()];
    let mut parts: Vec<&[u8]> = Vec::new();
    let mut at = 0;
    for c in cuts {
        let c = c.min(bytes.len());
        if c > at {
            parts.push(&bytes[at..c]);
            at = c;
        }
    }
    let mut steps = chunked(&parts);
    steps.push(Step::Write(b"0\r\n\r\n".to_vec()));
    let m = mock(steps);
    let mut s = LiveStream::start(
        &config(&m.base),
        &[ChatMessage::system("You write OpenUI Lang."), ChatMessage::user("A stock card")],
    );
    let events = collect(&mut s);
    assert_eq!(events.last(), Some(&StreamEvent::Done), "{events:?}");
    assert_eq!(text_of(&events), program);
    let req = m.request.lock().unwrap().clone();
    assert!(req.starts_with("POST /v1/chat/completions HTTP/1.1\r\n"), "{req}");
    assert!(req.contains(&format!("Authorization: Bearer {KEY}")));
    let body: serde_json::Value = serde_json::from_str(req.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body["model"], "mock-1");
    assert_eq!(body["stream"], true);
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][1]["content"], "A stock card");
    assert!(s.try_next().is_none(), "nothing after Done");
}

#[test]
fn content_length_body_without_chunking() {
    let sse = format!("{}{}data: [DONE]\n\n", delta("root = "), delta("Text(\"ok\")"));
    let m = mock(vec![
        Step::Write(
            format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n", sse.len())
                .into_bytes(),
        ),
        Step::Write(sse.into_bytes()),
    ]);
    let mut s = LiveStream::start(&config(&m.base), &[ChatMessage::user("x")]);
    let events = collect(&mut s);
    assert_eq!(text_of(&events), "root = Text(\"ok\")");
    assert_eq!(events.last(), Some(&StreamEvent::Done));
}

#[test]
fn http_error_status_is_reported_without_the_key() {
    let body = format!("{{\"error\":{{\"message\":\"Incorrect API key provided: {KEY}\"}}}}");
    let m = mock(vec![Step::Write(
        format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes(),
    )]);
    let mut s = LiveStream::start(&config(&m.base), &[ChatMessage::user("x")]);
    let events = collect(&mut s);
    match events.last() {
        Some(StreamEvent::Error(e)) => {
            assert_eq!(e.kind, TransportErrorKind::Http(401));
            assert!(e.message.contains("Incorrect API key"), "{}", e.message);
            assert!(!e.message.contains("SECRET"), "key leaked: {}", e.message);
            assert!(!e.to_string().contains("SECRET"));
        }
        other => panic!("expected an error, got {other:?}"),
    }
}

#[test]
fn disconnect_before_done_is_an_error() {
    let mut steps = chunked(&[delta("root = Card([").as_bytes()]);
    steps.push(Step::Close);
    let m = mock(steps);
    let mut s = LiveStream::start(&config(&m.base), &[ChatMessage::user("x")]);
    let events = collect(&mut s);
    assert_eq!(text_of(&events), "root = Card([");
    match events.last() {
        Some(StreamEvent::Error(e)) => assert_eq!(e.kind, TransportErrorKind::Disconnected, "{e}"),
        other => panic!("expected Disconnected, got {other:?}"),
    }
}

#[test]
fn provider_error_inside_the_stream() {
    let mut steps = chunked(&[delta("root = ").as_bytes(), b"data: {\"error\":{\"message\":\"overloaded\"}}\n\n"]);
    steps.push(Step::Write(b"0\r\n\r\n".to_vec()));
    let m = mock(steps);
    let mut s = LiveStream::start(&config(&m.base), &[ChatMessage::user("x")]);
    let events = collect(&mut s);
    match events.last() {
        Some(StreamEvent::Error(e)) => {
            assert_eq!(e.kind, TransportErrorKind::Provider);
            assert_eq!(e.message, "overloaded");
        }
        other => panic!("expected a provider error, got {other:?}"),
    }
}

#[test]
fn idle_timeout_fires() {
    let mut steps = chunked(&[delta("root = ").as_bytes()]);
    steps.push(Step::Sleep(Duration::from_secs(3)));
    let m = mock(steps);
    let t0 = Instant::now();
    let mut s = LiveStream::start(&config(&m.base), &[ChatMessage::user("x")]);
    let events = collect(&mut s);
    match events.last() {
        Some(StreamEvent::Error(e)) => assert_eq!(e.kind, TransportErrorKind::Timeout, "{e}"),
        other => panic!("expected Timeout, got {other:?}"),
    }
    let took = t0.elapsed();
    assert!(took >= Duration::from_millis(550) && took < Duration::from_millis(2500), "{took:?}");
}

#[test]
fn non_sse_content_type_is_a_protocol_error() {
    let m = mock(vec![Step::Write(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 6\r\n\r\n<html>".to_vec(),
    )]);
    let mut s = LiveStream::start(&config(&m.base), &[ChatMessage::user("x")]);
    let events = collect(&mut s);
    assert!(matches!(events.last(), Some(StreamEvent::Error(e)) if e.kind == TransportErrorKind::Protocol));
}

#[test]
fn cancel_closes_the_connection_at_once_and_stops_events() {
    let mut parts: Vec<String> = Vec::new();
    for i in 0..200 {
        parts.push(delta(&format!("t{i} = Text(\"{i}\")\n")));
    }
    let mut steps = vec![Step::Write(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec(),
    )];
    for p in &parts {
        steps.push(Step::Write(format!("{:x}\r\n{p}\r\n", p.len()).into_bytes()));
        steps.push(Step::Sleep(Duration::from_millis(20)));
    }
    let m = mock(steps);
    // A tiny channel: the worker must block on it (bounded) and still stop on cancel.
    let mut s = LiveStream::start(&config(&m.base).with_channel_capacity(1), &[ChatMessage::user("x")]);
    let start = Instant::now();
    let mut got = 0;
    while got < 3 && start.elapsed() < Duration::from_secs(5) {
        if let Some(StreamEvent::Chunk(_)) = s.try_next() {
            got += 1;
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    assert_eq!(got, 3);
    let t_cancel = Instant::now();
    s.cancel();
    assert!(s.try_next().is_none(), "no event after cancel");
    s.join();
    assert!(t_cancel.elapsed() < Duration::from_millis(500), "worker ended in {:?}", t_cancel.elapsed());
    // The server notices the closed connection on its next write.
    let wait = Instant::now();
    while m.client_closed.lock().unwrap().is_none() && wait.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(m.client_closed.lock().unwrap().is_some(), "server saw the connection close");
}

#[test]
fn connect_refused_is_a_connect_error() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let mut s = LiveStream::start(&config(&format!("http://127.0.0.1:{port}/v1")), &[ChatMessage::user("x")]);
    let events = collect(&mut s);
    assert!(
        matches!(events.last(), Some(StreamEvent::Error(e)) if e.kind == TransportErrorKind::Connect),
        "{events:?}"
    );
}

#[test]
fn a_live_recording_never_contains_the_key() {
    let mut steps = chunked(&[delta("root = Text(\"recorded\")\n").as_bytes(), b"data: [DONE]\n\n"]);
    steps.push(Step::Write(b"0\r\n\r\n".to_vec()));
    let m = mock(steps);
    let cfg = config(&m.base);
    let mut s = LiveStream::start(&cfg, &[ChatMessage::user("x")]);
    let mut rec = Recorder::new();
    for ev in collect(&mut s) {
        if let StreamEvent::Chunk(t) = ev {
            rec.chunk(&t);
        }
    }
    let r = rec.finish("mock", "Mock", Some(&cfg.model), "x", vec![], "2026-12-11", StreamEnd::Done);
    assert_eq!(r.provenance, Provenance::Live);
    let json = r.to_json_string();
    assert!(!json.contains(KEY) && !json.contains("SECRET"));
    assert!(!format!("{cfg:?}").contains("SECRET"));
    r.verify().unwrap();
}
