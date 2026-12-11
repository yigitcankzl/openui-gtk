//! The MCP client against a scripted fake server (this test binary started again with
//! `--fake-mcp-server MODE`): handshake, paginated tools/list, tools/call result mapping,
//! JSON-RPC and tool errors, answers out of order, malformed lines, server notifications and
//! requests, a crash mid-call, timeouts and cancellation (with `notifications/cancelled`), the
//! message size limit, the environment allowlist and redaction, failed starts, shutdown, and
//! the `--mcp` bridge plan (allowlist, kinds, destructive hints, name collisions). No GTK.
//! Writes `artifacts/test-results/mcp-protocol.json`.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openui_gtk_run::mcp::{self, ClientOptions, McpClient};
use openui_gtk_run::mcp_bridge::{BridgeOptions, McpBridge, ServerConfig};
use serde_json::{Value, json};

const SECRET_KEY: &str = "OPENUI_MCP_TEST_TOKEN";
const SECRET_VALUE: &str = "tok-4f9a2c71e0b5d38a";
const HIDDEN_KEY: &str = "OPENUI_MCP_TEST_HIDDEN";

// ---------------------------------------------------------------- the fake server

fn tool(name: &str, annotations: Value) -> Value {
    json!({"name": name, "description": format!("fake {name}"),
           "inputSchema": {"type": "object", "properties": {"x": {"type": "integer"}, "ms": {"type": "integer"}}},
           "annotations": annotations})
}

fn fake_server(mode: &str, pid_file: Option<&str>) {
    if let Some(p) = pid_file {
        std::fs::write(p, std::process::id().to_string()).unwrap();
    }
    if mode == "exit_at_start" {
        eprintln!("fake: cannot open my database");
        std::process::exit(4);
    }
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let send = {
        let out = out.clone();
        move |v: &Value| {
            let mut o = out.lock().unwrap();
            let _ = writeln!(o, "{v}");
            let _ = o.flush();
        }
    };
    let cancelled: Arc<Mutex<Vec<Value>>> = Arc::default();
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    while let Some(Ok(line)) = lines.next() {
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let method = msg["method"].as_str().unwrap_or("").to_string();
        let id = msg["id"].clone();
        let ok = |result: Value| json!({"jsonrpc": "2.0", "id": id, "result": result});
        match method.as_str() {
            "initialize" => match mode {
                "silent" => {}
                "bad_version" => send(&ok(json!({"protocolVersion": "1999-01-01", "capabilities": {"tools": {}}}))),
                "no_tools" => send(&ok(json!({"protocolVersion": "2025-06-18", "capabilities": {}}))),
                _ => send(&ok(
                    json!({"protocolVersion": msg["params"]["protocolVersion"], "capabilities": {"tools": {}},
                                     "serverInfo": {"name": "fake", "version": "1"}}),
                )),
            },
            "notifications/cancelled" => cancelled.lock().unwrap().push(msg["params"]["requestId"].clone()),
            "tools/list" => {
                if msg["params"]["cursor"] == json!("p2") {
                    send(&ok(json!({"tools": [
                        tool("slow", json!({"readOnlyHint": true})), tool("crash", json!({})), tool("garbage", json!({})),
                        tool("huge", json!({})), tool("notify", json!({})), tool("env", json!({})),
                        tool("cancelled_ids", json!({"readOnlyHint": true})), tool("wipe_cache", json!({"readOnlyHint": false})),
                        tool("zap", json!({"destructiveHint": true})), tool("delete_thing", json!({"readOnlyHint": true})),
                        tool("refresh_feed", json!({"readOnlyHint": false, "destructiveHint": false})),
                    ]})));
                } else {
                    send(&ok(
                        json!({"tools": [tool("echo", json!({"readOnlyHint": true})), tool("text_json", json!({})),
                        tool("plain", json!({})), tool("fail", json!({})), tool("rpc_error", json!({}))], "nextCursor": "p2"}),
                    ));
                }
            }
            "tools/call" => {
                let args = msg["params"]["arguments"].clone();
                match msg["params"]["name"].as_str().unwrap_or("") {
                    "echo" => send(&ok(
                        json!({"content": [{"type": "text", "text": "ignored"}], "structuredContent": {"echo": args}}),
                    )),
                    "text_json" => send(&ok(json!({"content": [{"type": "text", "text": "{\"rows\":[1,2,3]}"}]}))),
                    "plain" => send(&ok(json!({"content": [{"type": "text", "text": "just words"}]}))),
                    "fail" => send(&ok(
                        json!({"content": [{"type": "text", "text": "quantity out of range"}], "isError": true}),
                    )),
                    "rpc_error" => send(
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": "Unknown tool: rpc_error"}}),
                    ),
                    "slow" => {
                        let (send, ms) = (send.clone(), args["ms"].as_u64().unwrap_or(500));
                        let answer = ok(json!({"structuredContent": {"slept": ms}}));
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(ms));
                            send(&answer);
                        });
                    }
                    "crash" => {
                        eprintln!("fake: crashing mid-call");
                        std::process::exit(3);
                    }
                    "garbage" => {
                        let mut o = out.lock().unwrap();
                        let _ = writeln!(o, "this is not json");
                        let _ = writeln!(o, "{{\"truncated\": ");
                        let _ = writeln!(o, "{{\"not\": \"rpc\"}}");
                        drop(o);
                        send(&ok(json!({"structuredContent": {"after_garbage": true}})));
                    }
                    "huge" => {
                        let text = "x".repeat(2 << 20);
                        send(&ok(json!({"content": [{"type": "text", "text": text}]})));
                    }
                    "notify" => {
                        send(
                            &json!({"jsonrpc": "2.0", "method": "notifications/message", "params": {"level": "info", "data": "hello"}}),
                        );
                        send(&json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}));
                        send(&json!({"jsonrpc": "2.0", "id": "srv-1", "method": "ping"}));
                        send(&json!({"jsonrpc": "2.0", "id": "srv-2", "method": "roots/list"}));
                        let (mut ping_ok, mut roots_code) = (false, Value::Null);
                        while !(ping_ok && !roots_code.is_null()) {
                            let Some(Ok(l)) = lines.next() else { break };
                            let r: Value = serde_json::from_str(&l).unwrap_or_default();
                            if r["id"] == json!("srv-1") {
                                ping_ok = r["result"] == json!({});
                            }
                            if r["id"] == json!("srv-2") {
                                roots_code = r["error"]["code"].clone();
                            }
                        }
                        send(&ok(json!({"structuredContent": {"ping_ok": ping_ok, "roots_error": roots_code}})));
                    }
                    "env" => {
                        let mut keys: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
                        keys.sort();
                        eprintln!("fake: my token is {}", std::env::var(SECRET_KEY).unwrap_or_default());
                        send(&ok(
                            json!({"structuredContent": {"keys": keys, "token_ok": std::env::var(SECRET_KEY).as_deref() == Ok(SECRET_VALUE)}}),
                        ));
                    }
                    "cancelled_ids" => send(&ok(json!({"structuredContent": {"ids": *cancelled.lock().unwrap()}}))),
                    other => send(
                        &json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": format!("Unknown tool: {other}")}}),
                    ),
                }
            }
            _ if !id.is_null() => {
                send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}}))
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- the tests

struct Report(Vec<(String, bool, String)>);

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        println!(
            "{} {name}{}",
            if ok { "PASS" } else { "FAIL" },
            if detail.is_empty() { String::new() } else { format!(" -- {detail}") }
        );
        self.0.push((name.into(), ok, detail));
    }
}

fn command(mode: &str) -> Vec<String> {
    vec![std::env::current_exe().unwrap().to_string_lossy().into_owned(), "--fake-mcp-server".into(), mode.into()]
}

fn options() -> ClientOptions {
    ClientOptions { echo_stderr: false, connect_timeout: Duration::from_secs(5), ..Default::default() }
}

const T: Duration = Duration::from_secs(5);

fn wait_until(timeout: Duration, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    f()
}

/// Whether process `pid` still exists (and is not a zombie).
fn running(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--fake-mcp-server") {
        fake_server(&args[2], args.get(3).map(String::as_str));
        return;
    }
    // Before any thread starts.
    unsafe {
        std::env::set_var(SECRET_KEY, SECRET_VALUE);
        std::env::set_var(HIDDEN_KEY, "must-not-reach-the-server");
    }
    let mut r = Report(Vec::new());
    let tmp = std::env::temp_dir().join(format!("openui-mcp-protocol-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();

    // Handshake and listing.
    let pid_file = tmp.join("ok.pid");
    let mut cmd = command("ok");
    cmd.push(pid_file.to_string_lossy().into_owned());
    let mut opts = options();
    opts.env = vec![SECRET_KEY.into()];
    let client = McpClient::spawn(&cmd, &opts);
    r.check(
        "initialize: handshake with a fake server, version negotiated, serverInfo kept",
        client
            .as_ref()
            .is_ok_and(|c| c.protocol_version() == mcp::PROTOCOL_VERSION && c.server_info()["name"] == "fake"),
        format!("{:?}", client.as_ref().err()),
    );
    let client = client.expect("fake server");
    let tools = client.list_tools(T).unwrap_or_default();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    r.check(
        "tools/list follows nextCursor (two pages) and keeps schemas and annotations",
        names.len() == 16
            && names[0] == "echo"
            && names.contains(&"zap")
            && tools[0].input_schema.as_ref().is_some_and(|s| s["type"] == "object")
            && tools[0].read_only_hint == Some(true)
            && tools.iter().find(|t| t.name == "zap").is_some_and(|t| t.destructive_hint == Some(true)),
        format!("{names:?}"),
    );

    // Calls and result mapping.
    let echo = client.call_tool("echo", json!({"x": 7}), T);
    r.check(
        "tools/call: structuredContent is preferred over text",
        echo == Ok(json!({"echo": {"x": 7}})),
        format!("{echo:?}"),
    );
    let tj = client.call_tool("text_json", json!({}), T);
    r.check(
        "tools/call: a single JSON text content is parsed",
        tj == Ok(json!({"rows": [1, 2, 3]})),
        format!("{tj:?}"),
    );
    let plain = client.call_tool("plain", json!({}), T);
    r.check("tools/call: other text is passed as a string", plain == Ok(json!("just words")), format!("{plain:?}"));
    let fail = client.call_tool("fail", json!({}), T);
    r.check(
        "tools/call: isError becomes an mcp-tool-error with the tool's message",
        fail.as_ref().is_err_and(|e| e.code == mcp::TOOL_ERROR && e.message == "quantity out of range"),
        format!("{fail:?}"),
    );
    let rpc = client.call_tool("rpc_error", json!({}), T);
    r.check(
        "a JSON-RPC error answer becomes mcp-error with code and message",
        rpc.as_ref().is_err_and(|e| {
            e.code == mcp::RPC_ERROR && e.message.contains("Unknown tool") && e.message.contains("-32602")
        }),
        format!("{rpc:?}"),
    );

    // Out-of-order answers.
    let (tx, rx) = std::sync::mpsc::channel();
    let tx2 = tx.clone();
    client.start_call_tool("slow", json!({"ms": 300}), move |v| tx.send(("slow", v)).unwrap()).unwrap();
    client.start_call_tool("echo", json!({"x": 1}), move |v| tx2.send(("echo", v)).unwrap()).unwrap();
    let first = rx.recv_timeout(T).map(|x| x.0);
    let second = rx.recv_timeout(T).map(|x| (x.0, x.1));
    r.check(
        "answers out of order are matched to their requests by id",
        first == Ok("echo") && second == Ok(("slow", Ok(json!({"slept": 300})))),
        format!("{first:?} {second:?}"),
    );

    // Malformed lines.
    let before = client.stats();
    let g = client.call_tool("garbage", json!({}), T);
    let after = client.stats();
    r.check(
        "malformed stdout lines are skipped and counted; the next answer still arrives",
        g == Ok(json!({"after_garbage": true})) && after.malformed_lines >= before.malformed_lines + 3,
        format!("{g:?} {before:?} -> {after:?}"),
    );

    // Server notifications and requests.
    let n = client.call_tool("notify", json!({}), T);
    let stats = client.stats();
    r.check(
        "server notifications are counted; server ping is answered and other requests get method-not-found",
        n == Ok(json!({"ping_ok": true, "roots_error": -32601}))
            && stats.notifications >= 2
            && stats.server_requests >= 2,
        format!("{n:?} {stats:?}"),
    );

    // Timeout: the request is cancelled on the server and the late answer dropped.
    let started = Instant::now();
    let t = client.call_tool("slow", json!({"ms": 600}), Duration::from_millis(150));
    let took = started.elapsed();
    let late = wait_until(Duration::from_secs(3), || client.stats().late_answers >= 1);
    let ids = client.call_tool("cancelled_ids", json!({}), T).unwrap_or_default();
    r.check(
        "a timed-out call fails with mcp-timeout, notifications/cancelled reaches the server, the late answer is dropped",
        t.as_ref().is_err_and(|e| e.code == mcp::TIMEOUT)
            && took < Duration::from_millis(500)
            && late
            && ids["ids"].as_array().is_some_and(|a| !a.is_empty())
            && client.pending() == 0,
        format!("{t:?} after {took:?}; late {late}; cancelled ids {ids}"),
    );

    // Cancellation by the caller.
    let ran = Arc::new(Mutex::new(false));
    let flag = ran.clone();
    let id = client.start_call_tool("slow", json!({"ms": 200}), move |_| *flag.lock().unwrap() = true).unwrap();
    client.cancel(id, "test");
    std::thread::sleep(Duration::from_millis(450));
    let ids = client.call_tool("cancelled_ids", json!({}), T).unwrap_or_default();
    r.check(
        "cancel(): the callback never runs and the server is told which request was cancelled",
        !*ran.lock().unwrap() && ids["ids"].as_array().is_some_and(|a| a.contains(&json!(id))),
        format!("id {id}; server saw {ids}"),
    );

    // Environment allowlist and redaction.
    let env = client.call_tool("env", json!({}), T).unwrap_or_default();
    let keys: Vec<&str> =
        env["keys"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let allowed = |k: &str| mcp::DEFAULT_ENV.contains(&k) || k == SECRET_KEY;
    std::thread::sleep(Duration::from_millis(100));
    let tail = client.stderr_tail().join("\n");
    r.check(
        "the server gets a cleared environment: the default set plus --mcp-env keys only",
        env["token_ok"] == json!(true) && !keys.contains(&HIDDEN_KEY) && keys.iter().all(|k| allowed(k)),
        format!("{keys:?}"),
    );
    r.check(
        "values of passed variables are redacted in the kept stderr lines and in SDK redaction",
        tail.contains("fake: my token is")
            && !tail.contains(SECRET_VALUE)
            && !openui_gtk::redact_secrets(SECRET_VALUE).contains(SECRET_VALUE),
        tail.clone(),
    );

    // Shutdown leaves nothing running.
    let pid: u32 = std::fs::read_to_string(&pid_file).ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let was_running = running(pid);
    client.shutdown();
    let gone = wait_until(Duration::from_secs(3), || !running(pid));
    r.check(
        "shutdown closes stdin and the server process exits; later calls fail at once",
        pid > 0
            && was_running
            && gone
            && !client.is_alive()
            && client.call_tool("echo", json!({}), T).is_err_and(|e| e.code == mcp::SERVER_EXITED),
        format!("pid {pid}"),
    );

    // Crash mid-call.
    let client = McpClient::spawn(&command("ok"), &options()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    client.start_call_tool("slow", json!({"ms": 2000}), move |v| tx.send(v).unwrap()).unwrap();
    let started = Instant::now();
    let crash = client.call_tool("crash", json!({}), T);
    let pending = rx.recv_timeout(T);
    r.check(
        "a server crash mid-call fails that call and every pending one with mcp-server-exited, quickly",
        crash.as_ref().is_err_and(|e| e.code == mcp::SERVER_EXITED)
            && pending.as_ref().is_ok_and(|p| p.as_ref().is_err_and(|e| e.code == mcp::SERVER_EXITED))
            && started.elapsed() < Duration::from_secs(1)
            && !client.is_alive(),
        format!("{crash:?} / {pending:?}"),
    );
    let after = client.call_tool("echo", json!({}), T);
    r.check(
        "after a crash new calls fail immediately",
        after.as_ref().is_err_and(|e| e.code == mcp::SERVER_EXITED),
        format!("{after:?}"),
    );

    // Message size limit.
    let small = ClientOptions { max_message_bytes: 1 << 20, ..options() };
    let client = McpClient::spawn(&command("ok"), &small).unwrap();
    let huge = client.call_tool("huge", json!({}), T);
    let next = client.call_tool("echo", json!({"x": 2}), T);
    r.check(
        "an answer over the size limit fails its call with mcp-payload-too-large; the connection keeps working",
        huge.as_ref().is_err_and(|e| e.code == mcp::TOO_LARGE)
            && client.stats().oversize_messages == 1
            && next == Ok(json!({"echo": {"x": 2}})),
        format!("{huge:?} then {next:?}"),
    );
    drop(client);

    // Failed starts.
    let missing = McpClient::spawn(&["/nonexistent/mcp-server".to_string()], &options());
    r.check(
        "a missing server program fails with mcp-spawn-failed",
        missing.as_ref().is_err_and(|e| e.code == mcp::SPAWN_FAILED && e.message.contains("/nonexistent/mcp-server")),
        format!("{:?}", missing.err()),
    );
    let exits = McpClient::spawn(&command("exit_at_start"), &options());
    r.check(
        "a server that exits at start fails the handshake with mcp-server-exited",
        exits.as_ref().is_err_and(|e| e.code == mcp::SERVER_EXITED),
        format!("{:?}", exits.err()),
    );
    let silent_pid = tmp.join("silent.pid");
    let mut cmd = command("silent");
    cmd.push(silent_pid.to_string_lossy().into_owned());
    let started = Instant::now();
    let silent = McpClient::spawn(&cmd, &ClientOptions { connect_timeout: Duration::from_millis(300), ..options() });
    let took = started.elapsed();
    let pid: u32 = std::fs::read_to_string(&silent_pid).ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    r.check(
        "a server that never answers initialize times out (connect timeout) and is stopped",
        silent.as_ref().is_err_and(|e| e.code == mcp::TIMEOUT)
            && took < Duration::from_secs(3)
            && pid > 0
            && wait_until(Duration::from_secs(3), || !running(pid)),
        format!("{:?} after {took:?}", silent.err()),
    );
    let bad = McpClient::spawn(&command("bad_version"), &options());
    let none = McpClient::spawn(&command("no_tools"), &options());
    r.check(
        "an unsupported protocol version or a server without tools fails with mcp-protocol",
        bad.as_ref().is_err_and(|e| e.code == mcp::PROTOCOL && e.message.contains("1999-01-01"))
            && none.as_ref().is_err_and(|e| e.code == mcp::PROTOCOL),
        format!("{:?} / {:?}", bad.err(), none.err()),
    );

    // The --mcp bridge plan.
    let program = r#"root = Text("x")
a = Query("echo", {x: 1}, {})
e = Mutation("echo", {x: 2})
b = Mutation("wipe_cache", {})
c = Mutation("zap", {})
d = Query("delete_thing", {}, {})
f = Mutation("refresh_feed", {})
g = Query("not_offered", {}, {})
"#;
    let one = BridgeOptions {
        servers: vec![ServerConfig { command: command("ok") }],
        client: options(),
        ..Default::default()
    };
    let bridge = McpBridge::connect(&one).unwrap();
    let plan = bridge.plan(program).unwrap();
    let find = |n: &str| plan.iter().find(|b| b.name == n);
    r.check(
        "plan: only referenced tools that a server offers are bound (not_offered stays not provided)",
        plan.iter().map(|b| b.name.as_str()).collect::<Vec<_>>()
            == ["echo", "wipe_cache", "zap", "delete_thing", "refresh_feed"],
        format!("{:?}", plan.iter().map(|b| &b.name).collect::<Vec<_>>()),
    );
    r.check(
        "plan: kinds follow the call sites and the server's inputSchema becomes the argument schema",
        find("echo")
            .is_some_and(|b| b.options.allow_query && b.options.allow_mutation && b.options.input_schema.is_some())
            && find("delete_thing").is_some_and(|b| b.options.allow_query && !b.options.allow_mutation)
            && find("refresh_feed").is_some_and(|b| !b.options.allow_query && b.options.allow_mutation)
            && plan.iter().all(|b| b.options.timeout == Some(Duration::from_secs(30))),
        "",
    );
    r.check(
        "plan: destructiveHint, or a destructive-looking name not marked read-only, needs confirmation",
        find("zap").is_some_and(|b| b.destructive && b.options.destructive)
            && find("wipe_cache").is_some_and(|b| b.destructive && b.options.destructive)
            && find("delete_thing").is_some_and(|b| !b.destructive)
            && find("refresh_feed").is_some_and(|b| !b.destructive)
            && find("echo").is_some_and(|b| !b.destructive),
        "",
    );
    drop(bridge);
    let narrowed = BridgeOptions { allow: Some(vec!["zap".into(), "not_offered".into()]), ..one.clone() };
    let bridge = McpBridge::connect(&narrowed).unwrap();
    let plan = bridge.plan(program).unwrap();
    r.check(
        "plan: --mcp-allow narrows the bound tools further",
        plan.iter().map(|b| b.name.as_str()).collect::<Vec<_>>() == ["zap"],
        format!("{:?}", plan.iter().map(|b| &b.name).collect::<Vec<_>>()),
    );
    drop(bridge);
    let two = BridgeOptions {
        servers: vec![ServerConfig { command: command("ok") }, ServerConfig { command: command("ok") }],
        ..one.clone()
    };
    let bridge = McpBridge::connect(&two).unwrap();
    let clash = bridge.plan(program);
    let unrelated = bridge.plan("root = Text(\"no tools\")\n");
    r.check(
        "plan: two servers offering a referenced tool is an error naming it; unreferenced overlaps are fine",
        clash.as_ref().is_err_and(|e| e.contains("\"echo\" is offered by more than one MCP server"))
            && unrelated.is_ok(),
        format!("{clash:?}"),
    );
    drop(bridge);
    let failing = BridgeOptions {
        servers: vec![ServerConfig { command: command("ok") }, ServerConfig { command: command("no_tools") }],
        ..one
    };
    r.check(
        "connect: one failing server fails the whole --mcp setup with its error",
        McpBridge::connect(&failing).is_err_and(|e| e.code == mcp::PROTOCOL),
        "",
    );

    let _ = std::fs::remove_dir_all(&tmp);
    let passed = r.0.iter().filter(|c| c.1).count();
    let failed = r.0.len() - passed;
    let doc = json!({
        "suite": "mcp-protocol", "passed": passed, "failed": failed, "skipped": 0,
        "checks": r.0.iter().map(|(n, ok, d)| json!({"check": n, "status": if *ok {"PASS"} else {"FAIL"}, "detail": d})).collect::<Vec<_>>(),
    });
    let root = std::env::var("OPENUI_REPO_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    std::fs::write(
        root.join("artifacts/test-results/mcp-protocol.json"),
        serde_json::to_string_pretty(&doc).unwrap() + "\n",
    )
    .unwrap();
    println!("mcp-protocol: {passed} passed, {failed} failed");
    if failed > 0 {
        std::process::exit(1);
    }
}
