//! A minimal Model Context Protocol client over the stdio transport (no GTK, no async runtime).
//!
//! It speaks the subset a screen needs: `initialize` / `notifications/initialized`,
//! `tools/list` (paginated) and `tools/call`, plus `ping` answers, `notifications/cancelled`
//! for calls the caller gave up on, and a polite shutdown (stdin closed, then kill).
//! Everything else the server sends is answered with "method not found" (requests) or counted
//! and ignored (notifications). See `docs/DECISIONS.md` D-024 for why this is hand-written
//! rather than built on the official `rmcp` crate.
//!
//! Threads and limits:
//! - a writer thread owns the server's stdin and takes lines from a bounded channel
//!   ([`WRITE_QUEUE`] messages; a full queue fails the request with `mcp-busy` instead of
//!   blocking the caller);
//! - a reader thread reads newline-delimited JSON-RPC from stdout, at most
//!   [`ClientOptions::max_message_bytes`] per message (a longer message is discarded and the
//!   call it answers fails with `mcp-payload-too-large`), skips lines that are not JSON
//!   (`malformed_lines` in [`ClientStats`]) and completes requests through their callbacks;
//! - a stderr thread keeps the last lines the server logged (redacted, for error messages) and
//!   echoes them when asked to.
//!
//! When the server exits or closes stdout, every pending request fails with
//! `mcp-server-exited` and later requests fail at once.
//!
//! The child gets a cleared environment: only [`DEFAULT_ENV`] and the keys listed in
//! [`ClientOptions::env`] are passed through. The command is never run through a shell.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The protocol version this client asks for (structured tool output and tool annotations).
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Versions accepted in the server's `initialize` answer.
pub const SUPPORTED_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Environment variables passed to every server (the same default set the official MCP SDKs
/// inherit on Unix). Anything else must be listed explicitly ([`ClientOptions::env`]).
pub const DEFAULT_ENV: &[&str] = &["HOME", "LOGNAME", "PATH", "SHELL", "TERM", "USER"];

/// Messages that may wait for the writer thread before requests fail with `mcp-busy`.
pub const WRITE_QUEUE: usize = 64;

/// At most this many `tools/list` pages are read.
const MAX_LIST_PAGES: usize = 64;

/// Lines of the server's stderr kept for error messages.
const STDERR_TAIL: usize = 8;

/// A failed request or connection. `code` is one of the `mcp-*` codes below; `message` never
/// contains environment values (stderr excerpts are redacted).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpError {
    pub code: String,
    pub message: String,
}

impl McpError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for McpError {}

/// The server could not be started.
pub const SPAWN_FAILED: &str = "mcp-spawn-failed";
/// The server exited or closed its output.
pub const SERVER_EXITED: &str = "mcp-server-exited";
/// No answer in time.
pub const TIMEOUT: &str = "mcp-timeout";
/// The caller cancelled the request.
pub const CANCELLED: &str = "mcp-cancelled";
/// The server broke the protocol (bad `initialize` answer, unsupported version, no tools).
pub const PROTOCOL: &str = "mcp-protocol";
/// An answer was longer than [`ClientOptions::max_message_bytes`].
pub const TOO_LARGE: &str = "mcp-payload-too-large";
/// A JSON-RPC error answer.
pub const RPC_ERROR: &str = "mcp-error";
/// A `tools/call` result with `isError: true`.
pub const TOOL_ERROR: &str = "mcp-tool-error";
/// The write queue is full.
pub const BUSY: &str = "mcp-busy";

/// How to start and talk to one server.
#[derive(Clone, Debug)]
pub struct ClientOptions {
    /// A short name for messages (default: the program's file name).
    pub label: String,
    /// Extra environment variable names passed through from this process (values are never
    /// logged; they are registered with `openui_gtk::register_secret` so diagnostics redact
    /// them).
    pub env: Vec<String>,
    /// The longest message read from the server, in bytes. Default 8 MiB.
    pub max_message_bytes: usize,
    /// How long `initialize` may take. Default 10 s.
    pub connect_timeout: Duration,
    /// Echo the server's stderr lines (redacted, prefixed with the label) to this process's
    /// stderr. Default true.
    pub echo_stderr: bool,
}

impl Default for ClientOptions {
    fn default() -> Self {
        Self {
            label: String::new(),
            env: Vec::new(),
            max_message_bytes: 8 << 20,
            connect_timeout: Duration::from_secs(10),
            echo_stderr: true,
        }
    }
}

/// Splits a command line into words like a POSIX shell would, without running one: no
/// variables, globs, pipes or redirections. Single quotes are literal, double quotes allow
/// `\"` and `\\`, a backslash outside quotes escapes the next character.
pub fn split_command(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => cur.push(c),
                        None => return Err("unterminated single quote".into()),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\')) => cur.push(c),
                            Some(c) => {
                                cur.push('\\');
                                cur.push(c);
                            }
                            None => return Err("unterminated double quote".into()),
                        },
                        Some(c) => cur.push(c),
                        None => return Err("unterminated double quote".into()),
                    }
                }
            }
            '\\' => {
                in_word = true;
                cur.push(chars.next().ok_or("trailing backslash")?);
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    if words.is_empty() {
        return Err("empty command".into());
    }
    Ok(words)
}

/// A tool as the server lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct McpTool {
    pub name: String,
    pub description: Option<String>,
    /// `inputSchema` (a JSON Schema object), when given.
    pub input_schema: Option<Value>,
    /// `annotations.readOnlyHint`.
    pub read_only_hint: Option<bool>,
    /// `annotations.destructiveHint`.
    pub destructive_hint: Option<bool>,
}

impl McpTool {
    fn from_json(v: &Value) -> Option<Self> {
        let name = v.get("name")?.as_str()?.to_string();
        let hint = |k: &str| v.get("annotations").and_then(|a| a.get(k)).and_then(Value::as_bool);
        Some(Self {
            name,
            description: v.get("description").and_then(Value::as_str).map(String::from),
            input_schema: v.get("inputSchema").filter(|s| s.is_object()).cloned(),
            read_only_hint: hint("readOnlyHint"),
            destructive_hint: hint("destructiveHint"),
        })
    }
}

/// Counters for tests and diagnostics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClientStats {
    /// stdout lines that were not JSON-RPC messages.
    pub malformed_lines: usize,
    /// Messages longer than the limit (discarded).
    pub oversize_messages: usize,
    /// Notifications received (logging, progress, list changes ...).
    pub notifications: usize,
    /// Requests from the server (answered: `ping`, or "method not found").
    pub server_requests: usize,
    /// Answers to requests nobody waits for any more (cancelled, timed out).
    pub late_answers: usize,
}

/// The result of `tools/call` as a value for the screen: `structuredContent` when present,
/// else the single text content parsed as JSON, else the text (several text parts joined by
/// newlines). `isError: true` becomes a [`TOOL_ERROR`] with the text as message.
pub fn map_call_result(result: &Value) -> Result<Value, McpError> {
    let text = || -> String {
        result
            .get("content")
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    };
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        let t = text();
        let message = if t.is_empty() { "the tool reported an error".to_string() } else { t };
        return Err(McpError::new(TOOL_ERROR, message));
    }
    if let Some(s) = result.get("structuredContent")
        && !s.is_null()
    {
        return Ok(s.clone());
    }
    let parts = result.get("content").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    if let [only] = parts
        && only.get("type").and_then(Value::as_str) == Some("text")
        && let Some(t) = only.get("text").and_then(Value::as_str)
        && let Ok(v) = serde_json::from_str::<Value>(t)
    {
        return Ok(v);
    }
    Ok(Value::String(text()))
}

type Callback = Box<dyn FnOnce(Result<Value, McpError>) + Send>;

/// State shared by the client handle and its threads.
struct Shared {
    label: String,
    pending: Mutex<HashMap<u64, Callback>>,
    writer: Mutex<Option<SyncSender<String>>>,
    dead: Mutex<Option<String>>,
    stderr_tail: Mutex<VecDeque<String>>,
    malformed: AtomicUsize,
    oversize: AtomicUsize,
    notifications: AtomicUsize,
    server_requests: AtomicUsize,
    late: AtomicUsize,
}

impl Shared {
    fn send_line(&self, line: String) -> Result<(), McpError> {
        let writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let Some(tx) = writer.as_ref() else {
            return Err(self.exited_error());
        };
        match tx.try_send(line) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                Err(McpError::new(BUSY, format!("MCP server {} is not reading its input", self.label)))
            }
            Err(TrySendError::Disconnected(_)) => Err(self.exited_error()),
        }
    }

    fn exited_error(&self) -> McpError {
        let reason = self.dead.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut message =
            format!("MCP server {} {}", self.label, reason.unwrap_or_else(|| "is not running".to_string()));
        let tail = self.stderr_tail.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(last) = tail.back() {
            message.push_str(&format!(" (last stderr line: {last})"));
        }
        McpError::new(SERVER_EXITED, message)
    }

    fn take(&self, id: u64) -> Option<Callback> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&id)
    }

    /// Marks the connection dead and fails every pending request.
    fn die(&self, reason: &str) {
        {
            let mut dead = self.dead.lock().unwrap_or_else(|e| e.into_inner());
            if dead.is_none() {
                *dead = Some(reason.to_string());
            }
        }
        self.writer.lock().unwrap_or_else(|e| e.into_inner()).take();
        let pending: Vec<Callback> =
            self.pending.lock().unwrap_or_else(|e| e.into_inner()).drain().map(|(_, c)| c).collect();
        for cb in pending {
            cb(Err(self.exited_error()));
        }
    }

    fn handle(&self, msg: Value) {
        match msg {
            Value::Array(batch) => batch.into_iter().for_each(|m| self.handle(m)),
            Value::Object(ref o) if o.contains_key("method") => {
                let method = o.get("method").and_then(Value::as_str).unwrap_or("");
                match o.get("id") {
                    Some(id) if !id.is_null() => {
                        self.server_requests.fetch_add(1, Ordering::Relaxed);
                        let reply = if method == "ping" {
                            json!({"jsonrpc": "2.0", "id": id, "result": {}})
                        } else {
                            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}})
                        };
                        let _ = self.send_line(reply.to_string());
                    }
                    _ => {
                        self.notifications.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            Value::Object(ref o) if o.contains_key("id") && (o.contains_key("result") || o.contains_key("error")) => {
                let Some(id) = id_of(o.get("id")) else {
                    self.malformed.fetch_add(1, Ordering::Relaxed);
                    return;
                };
                let Some(cb) = self.take(id) else {
                    self.late.fetch_add(1, Ordering::Relaxed);
                    return;
                };
                if let Some(err) = o.get("error") {
                    let code = err.get("code").and_then(Value::as_i64).unwrap_or(0);
                    let text = err.get("message").and_then(Value::as_str).unwrap_or("error");
                    cb(Err(McpError::new(RPC_ERROR, format!("{text} (JSON-RPC {code})"))));
                } else {
                    cb(Ok(o.get("result").cloned().unwrap_or(Value::Null)));
                }
            }
            _ => {
                self.malformed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

fn id_of(v: Option<&Value>) -> Option<u64> {
    match v? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// One line read with a size limit.
enum Line {
    Data(Vec<u8>),
    /// The line was longer than the limit; the first bytes are kept to find its `id`.
    TooLong(Vec<u8>),
    Eof,
}

fn read_line_limited(r: &mut impl BufRead, max: usize) -> std::io::Result<Line> {
    let mut buf = Vec::new();
    let mut too_long = false;
    loop {
        let chunk = r.fill_buf()?;
        if chunk.is_empty() {
            return Ok(if buf.is_empty() && !too_long {
                Line::Eof
            } else if too_long {
                Line::TooLong(buf)
            } else {
                Line::Data(buf)
            });
        }
        let (part, done) = match chunk.iter().position(|b| *b == b'\n') {
            Some(i) => (&chunk[..i], Some(i + 1)),
            None => (chunk, None),
        };
        if !too_long {
            if buf.len() + part.len() > max {
                too_long = true;
                let keep = 256usize.saturating_sub(buf.len()).min(part.len());
                buf.extend_from_slice(&part[..keep]);
                buf.truncate(256);
            } else {
                buf.extend_from_slice(part);
            }
        }
        let used = done.unwrap_or(chunk.len());
        r.consume(used);
        if done.is_some() {
            return Ok(if too_long { Line::TooLong(buf) } else { Line::Data(buf) });
        }
    }
}

/// The `"id":N` of a (cut) JSON-RPC answer, read from its first bytes.
fn id_in_prefix(prefix: &[u8]) -> Option<u64> {
    let text = String::from_utf8_lossy(prefix);
    let at = text.find("\"id\"")?;
    let rest = text[at + 4..].trim_start().strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

struct Inner {
    shared: Arc<Shared>,
    child: Mutex<Child>,
    next_id: AtomicU64,
    closed: AtomicBool,
    server_info: Value,
    protocol_version: String,
}

impl Inner {
    fn shutdown(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        // Closing stdin asks a stdio server to exit; then wait briefly, then kill.
        self.shared.writer.lock().unwrap_or_else(|e| e.into_inner()).take();
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1500) {
            if let Ok(Some(_)) = child.try_wait() {
                self.shared.die("was shut down");
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = child.kill();
        let _ = child.wait();
        self.shared.die("was shut down");
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// A connected MCP server. Cheap to clone (all clones share the process); the server is shut
/// down when the last clone is dropped or on [`McpClient::shutdown`].
#[derive(Clone)]
pub struct McpClient {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for McpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpClient").field("label", &self.inner.shared.label).finish()
    }
}

impl McpClient {
    /// Starts `command` (program and arguments, no shell) and runs the `initialize` handshake.
    pub fn spawn(command: &[String], options: &ClientOptions) -> Result<Self, McpError> {
        let program = command.first().ok_or_else(|| McpError::new(SPAWN_FAILED, "empty command"))?;
        let label = if options.label.is_empty() {
            std::path::Path::new(program).file_name().and_then(|s| s.to_str()).unwrap_or(program).to_string()
        } else {
            options.label.clone()
        };
        let mut cmd = Command::new(program);
        cmd.args(&command[1..]).env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        for key in DEFAULT_ENV.iter().copied().chain(options.env.iter().map(String::as_str)) {
            if let Some(v) = std::env::var_os(key) {
                if options.env.iter().any(|k| k == key) {
                    openui_gtk::register_secret(&v.to_string_lossy());
                }
                cmd.env(key, v);
            }
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| McpError::new(SPAWN_FAILED, format!("cannot start MCP server {label} ({program}): {e}")))?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let (tx, rx) = mpsc::sync_channel::<String>(WRITE_QUEUE);
        let shared = Arc::new(Shared {
            label: label.clone(),
            pending: Mutex::default(),
            writer: Mutex::new(Some(tx)),
            dead: Mutex::default(),
            stderr_tail: Mutex::default(),
            malformed: AtomicUsize::new(0),
            oversize: AtomicUsize::new(0),
            notifications: AtomicUsize::new(0),
            server_requests: AtomicUsize::new(0),
            late: AtomicUsize::new(0),
        });
        spawn_writer(stdin, rx, shared.clone());
        spawn_reader(stdout, options.max_message_bytes, shared.clone());
        spawn_stderr(stderr, options.echo_stderr, shared.clone());

        let mut inner = Inner {
            shared,
            child: Mutex::new(child),
            next_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            server_info: Value::Null,
            protocol_version: String::new(),
        };
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {"name": "openui-gtk-run", "version": env!("CARGO_PKG_VERSION")},
        });
        let init = Self::blocking(&inner, "initialize", params, options.connect_timeout)?;
        let version = init.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
        if !SUPPORTED_VERSIONS.contains(&version) {
            return Err(McpError::new(
                PROTOCOL,
                format!("MCP server {label} answered protocol version {version:?}; supported: {SUPPORTED_VERSIONS:?}"),
            ));
        }
        if init.get("capabilities").and_then(|c| c.get("tools")).is_none() {
            return Err(McpError::new(PROTOCOL, format!("MCP server {label} offers no tools")));
        }
        inner.protocol_version = version.to_string();
        inner.server_info = init.get("serverInfo").cloned().unwrap_or(Value::Null);
        inner.shared.send_line(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string())?;
        Ok(Self { inner: Arc::new(inner) })
    }

    fn start_on(inner: &Inner, method: &str, params: Value, on_done: Callback) -> Result<u64, McpError> {
        let id = inner.next_id.fetch_add(1, Ordering::Relaxed);
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
        if inner.shared.dead.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            return Err(inner.shared.exited_error());
        }
        inner.shared.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(id, on_done);
        if let Err(e) = inner.shared.send_line(line) {
            // Either the callback is still ours (report the error here) or the connection died
            // in between and already called it with the error.
            if inner.shared.take(id).is_some() {
                return Err(e);
            }
        }
        Ok(id)
    }

    fn blocking(inner: &Inner, method: &str, params: Value, timeout: Duration) -> Result<Value, McpError> {
        let (tx, rx) = mpsc::sync_channel(1);
        let id = Self::start_on(
            inner,
            method,
            params,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        )?;
        match rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(_) => {
                Self::cancel_on(inner, id, "timed out");
                Err(McpError::new(
                    TIMEOUT,
                    format!("MCP server {} did not answer {method} within {timeout:?}", inner.shared.label),
                ))
            }
        }
    }

    fn cancel_on(inner: &Inner, id: u64, reason: &str) {
        if inner.shared.take(id).is_some() {
            let note = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id, "reason": reason}});
            let _ = inner.shared.send_line(note.to_string());
        }
    }

    /// Sends a request; `on_done` runs exactly once on a client thread with the `result` (or
    /// the error), unless the request is [`McpClient::cancel`]led first. Returns the request id.
    pub fn start_request(
        &self,
        method: &str,
        params: Value,
        on_done: impl FnOnce(Result<Value, McpError>) + Send + 'static,
    ) -> Result<u64, McpError> {
        Self::start_on(&self.inner, method, params, Box::new(on_done))
    }

    /// Sends a request and waits for the answer; on timeout the request is cancelled.
    pub fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, McpError> {
        Self::blocking(&self.inner, method, params, timeout)
    }

    /// `tools/call` without waiting: `on_done` gets the mapped result ([`map_call_result`]).
    pub fn start_call_tool(
        &self,
        name: &str,
        arguments: Value,
        on_done: impl FnOnce(Result<Value, McpError>) + Send + 'static,
    ) -> Result<u64, McpError> {
        let params = json!({"name": name, "arguments": arguments});
        self.start_request("tools/call", params, move |r| on_done(r.and_then(|v| map_call_result(&v))))
    }

    /// `tools/call` and wait (mapped result).
    pub fn call_tool(&self, name: &str, arguments: Value, timeout: Duration) -> Result<Value, McpError> {
        let v = self.request("tools/call", json!({"name": name, "arguments": arguments}), timeout)?;
        map_call_result(&v)
    }

    /// Every tool the server lists (follows `nextCursor`).
    pub fn list_tools(&self, timeout: Duration) -> Result<Vec<McpTool>, McpError> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_LIST_PAGES {
            let params = match &cursor {
                Some(c) => json!({"cursor": c}),
                None => json!({}),
            };
            let page = self.request("tools/list", params, timeout)?;
            let tools = page
                .get("tools")
                .and_then(Value::as_array)
                .ok_or_else(|| McpError::new(PROTOCOL, "tools/list answer has no tools array"))?;
            out.extend(tools.iter().filter_map(McpTool::from_json));
            match page.get("nextCursor").and_then(Value::as_str) {
                Some(c) if !c.is_empty() => cursor = Some(c.to_string()),
                _ => return Ok(out),
            }
        }
        Ok(out)
    }

    /// Gives up on a request: its callback is dropped without running and the server gets
    /// `notifications/cancelled`. No-op when it already finished.
    pub fn cancel(&self, id: u64, reason: &str) {
        Self::cancel_on(&self.inner, id, reason)
    }

    /// Requests sent and not answered yet.
    pub fn pending(&self) -> usize {
        self.inner.shared.pending.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Whether the connection is still usable.
    pub fn is_alive(&self) -> bool {
        self.inner.shared.dead.lock().unwrap_or_else(|e| e.into_inner()).is_none()
    }

    /// The label used in messages.
    pub fn label(&self) -> &str {
        &self.inner.shared.label
    }

    /// `serverInfo` from the `initialize` answer.
    pub fn server_info(&self) -> &Value {
        &self.inner.server_info
    }

    /// The negotiated protocol version.
    pub fn protocol_version(&self) -> &str {
        &self.inner.protocol_version
    }

    /// The last stderr lines of the server (redacted).
    pub fn stderr_tail(&self) -> Vec<String> {
        self.inner.shared.stderr_tail.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    pub fn stats(&self) -> ClientStats {
        let s = &self.inner.shared;
        ClientStats {
            malformed_lines: s.malformed.load(Ordering::Relaxed),
            oversize_messages: s.oversize.load(Ordering::Relaxed),
            notifications: s.notifications.load(Ordering::Relaxed),
            server_requests: s.server_requests.load(Ordering::Relaxed),
            late_answers: s.late.load(Ordering::Relaxed),
        }
    }

    /// Closes the server's stdin, waits up to 1.5 s for it to exit, then kills it. Pending
    /// requests fail with `mcp-server-exited`.
    pub fn shutdown(&self) {
        self.inner.shutdown()
    }
}

fn spawn_writer(mut stdin: ChildStdin, rx: mpsc::Receiver<String>, shared: Arc<Shared>) {
    std::thread::Builder::new()
        .name("mcp-writer".into())
        .spawn(move || {
            for line in rx {
                if stdin
                    .write_all(line.as_bytes())
                    .and_then(|_| stdin.write_all(b"\n"))
                    .and_then(|_| stdin.flush())
                    .is_err()
                {
                    shared.die("stopped reading its input");
                    return;
                }
            }
        })
        .expect("spawn mcp writer thread");
}

fn spawn_reader(stdout: impl Read + Send + 'static, max: usize, shared: Arc<Shared>) {
    std::thread::Builder::new()
        .name("mcp-reader".into())
        .spawn(move || {
            let mut r = BufReader::with_capacity(64 * 1024, stdout);
            loop {
                match read_line_limited(&mut r, max) {
                    Ok(Line::Data(bytes)) => {
                        if bytes.iter().all(u8::is_ascii_whitespace) {
                            continue;
                        }
                        match serde_json::from_slice::<Value>(&bytes) {
                            Ok(v) => shared.handle(v),
                            Err(_) => {
                                shared.malformed.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                    Ok(Line::TooLong(prefix)) => {
                        shared.oversize.fetch_add(1, Ordering::Relaxed);
                        if let Some(id) = id_in_prefix(&prefix)
                            && let Some(cb) = shared.take(id)
                        {
                            cb(Err(McpError::new(
                                TOO_LARGE,
                                format!("MCP server {} sent an answer over the {max}-byte limit", shared.label),
                            )));
                        }
                    }
                    Ok(Line::Eof) | Err(_) => {
                        shared.die("exited or closed its output");
                        return;
                    }
                }
            }
        })
        .expect("spawn mcp reader thread");
}

fn spawn_stderr(stderr: impl Read + Send + 'static, echo: bool, shared: Arc<Shared>) {
    std::thread::Builder::new()
        .name("mcp-stderr".into())
        .spawn(move || {
            let mut r = BufReader::new(stderr);
            loop {
                let bytes = match read_line_limited(&mut r, 4096) {
                    Ok(Line::Data(b)) | Ok(Line::TooLong(b)) => b,
                    Ok(Line::Eof) | Err(_) => return,
                };
                let line = String::from_utf8_lossy(&bytes);
                let line = openui_gtk::redact_secrets(line.trim_end()).into_owned();
                if echo {
                    eprintln!("[mcp {}] {line}", shared.label);
                }
                let mut tail = shared.stderr_tail.lock().unwrap_or_else(|e| e.into_inner());
                if tail.len() == STDERR_TAIL {
                    tail.pop_front();
                }
                tail.push_back(line);
            }
        })
        .expect("spawn mcp stderr thread");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_commands_without_a_shell() {
        assert_eq!(
            split_command("inventory-mcp --db /tmp/x.sqlite").unwrap(),
            ["inventory-mcp", "--db", "/tmp/x.sqlite"]
        );
        assert_eq!(split_command(r#"a 'b c' "d \"e\"" f\ g $HOME"#).unwrap(), ["a", "b c", "d \"e\"", "f g", "$HOME"]);
        assert_eq!(split_command("x ''").unwrap(), ["x", ""]);
        assert!(split_command("  ").is_err());
        assert!(split_command("a 'b").is_err());
        assert!(split_command("a \"b").is_err());
    }

    #[test]
    fn maps_call_results() {
        let structured = json!({"content": [{"type": "text", "text": "{\"a\":1}"}], "structuredContent": {"a": 2}});
        assert_eq!(map_call_result(&structured).unwrap(), json!({"a": 2}));
        let text_json = json!({"content": [{"type": "text", "text": "{\"rows\":[1,2]}"}]});
        assert_eq!(map_call_result(&text_json).unwrap(), json!({"rows": [1, 2]}));
        let plain = json!({"content": [{"type": "text", "text": "hello"}, {"type": "image", "data": "x"}, {"type": "text", "text": "world"}]});
        assert_eq!(map_call_result(&plain).unwrap(), json!("hello\nworld"));
        let err = json!({"content": [{"type": "text", "text": "no such sku"}], "isError": true});
        assert_eq!(map_call_result(&err).unwrap_err(), McpError::new(TOOL_ERROR, "no such sku"));
        assert_eq!(map_call_result(&json!({"isError": true})).unwrap_err().code, TOOL_ERROR);
        assert_eq!(map_call_result(&json!({})).unwrap(), json!(""));
    }

    #[test]
    fn limited_lines_and_ids() {
        let data = b"short\n0123456789abcdef\nlast".to_vec();
        let mut r = BufReader::with_capacity(4, &data[..]);
        assert!(matches!(read_line_limited(&mut r, 8).unwrap(), Line::Data(b) if b == b"short"));
        assert!(matches!(read_line_limited(&mut r, 8).unwrap(), Line::TooLong(b) if b.starts_with(b"0123")));
        assert!(matches!(read_line_limited(&mut r, 8).unwrap(), Line::Data(b) if b == b"last"));
        assert!(matches!(read_line_limited(&mut r, 8).unwrap(), Line::Eof));
        assert_eq!(id_in_prefix(br#"{"jsonrpc":"2.0","id":42,"result":{"#), Some(42));
        assert_eq!(id_in_prefix(br#"{"id" : "7","result""#), Some(7));
        assert_eq!(id_in_prefix(br#"{"result":"#), None);
    }
}
