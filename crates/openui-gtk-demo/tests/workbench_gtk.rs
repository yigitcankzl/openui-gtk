//! The Workbench end to end under Xvfb: recordings, replay controls (pause, speed, cancel),
//! the inspector's data against the SDK, selection highlight, theme identity, copy/reset,
//! database reset, and a live stream from a local mock OpenAI-compatible SSE server (no real
//! model call). Writes `artifacts/test-results/workbench-gtk.json`.

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use adw::prelude::*;
use openui_gtk::transport::{PlayerState, Provenance, Recording};
use openui_gtk::{RenderStats, Theme, ViewEvent};
use openui_gtk_demo::studio::StreamState;
use openui_gtk_demo::{pump_until, recordings, workbench};
use serde_json::json;

const KEY: &str = "sk-workbench-test-SECRET-42";
const LIVE_PROGRAM: &str = "root = Card([title, note])\ntitle = Title(\"Live from the mock\", \"lg\")\nnote = Text(\"Streamed over SSE, chunk by chunk.\")\n";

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

/// One-shot mock `/chat/completions` server streaming `LIVE_PROGRAM` in small SSE chunks.
fn mock_server() -> (String, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let request = Arc::new(Mutex::new(String::new()));
    let req = request.clone();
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
        out.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n")
            .unwrap();
        let chars: Vec<char> = LIVE_PROGRAM.chars().collect();
        let mut events: Vec<String> = chars
            .chunks(9)
            .map(|c| {
                let text: String = c.iter().collect();
                format!("data: {}\n\n", json!({"model": "mock-model", "choices": [{"delta": {"content": text}}]}))
            })
            .collect();
        events.push("data: [DONE]\n\n".into());
        for e in events {
            let _ = out.write_all(format!("{:x}\r\n{e}\r\n", e.len()).as_bytes());
            let _ = out.flush();
            std::thread::sleep(Duration::from_millis(8));
        }
        let _ = out.write_all(b"0\r\n\r\n");
    });
    (base, request)
}

/// A mock of the hosted demo's gate (`packaging/demo-live/gate.py`): `GET /v1/quota` answers
/// one answer left, then none; `POST /v1/chat/completions` answers 429 as the gate does when
/// the visitor's hourly allowance is used up.
fn mock_gate() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut used = false;
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let mut len = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; len];
            let _ = reader.read_exact(&mut body);
            let (status, text) = if first.starts_with("GET /v1/quota") {
                let left = if used { 0 } else { 1 };
                let reset = if used { 37 } else { 0 };
                ("200 OK", json!({"enabled": true, "hourLeft": left, "hourLimit": 5, "dayLeft": 150, "dayLimit": 200, "resetMinutes": reset}).to_string())
            } else {
                used = true;
                ("429 Too Many Requests", json!({"error": {"message": "Hourly limit reached: 0 of 5 live answers left for you. More in 37 min; recorded answers are in Recordings.", "type": "rate_limit"}}).to_string())
            };
            let mut out = stream;
            let _ = out.write_all(
                format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len())
                    .as_bytes(),
            );
        }
    });
    base
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    let (base, request) = mock_server();
    let db = std::env::temp_dir().join(format!("openui-workbench-test-{}.sqlite", std::process::id()));
    let user_dir = std::env::temp_dir().join(format!("openui-workbench-test-{}-data", std::process::id()));
    // Live configuration comes from the environment only; the test points it at the mock.
    unsafe {
        std::env::set_var("OPENUI_MODEL", "mock-model");
        std::env::set_var("OPENAI_BASE_URL", &base);
        std::env::set_var("OPENAI_API_KEY", KEY);
        std::env::set_var("XDG_DATA_HOME", &user_dir);
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    adw::init().expect("libadwaita init (run under xvfb-run)");
    let mut r = Report(Vec::new());

    // Recordings on disk: valid, labelled, and the authored ones reproduce exactly.
    let entries = recordings::load(&[recordings::repo_dir()]);
    let authored = recordings::authored();
    r.check(
        "recordings: every file verifies (format, timing, SHA-256) and is labelled",
        entries.len() == authored.len() && entries.iter().all(|e| e.recording.verify().is_ok()),
        format!("{} files", entries.len()),
    );
    // Live model recordings (recordings/live/): verified, labelled live with a model id, both
    // libraries present, no key or endpoint in the file.
    let live = recordings::load(&[recordings::live_dir()]);
    r.check(
        "recordings: live model recordings verify, name their model and library, hold no endpoint",
        live.len() >= 4
            && live.iter().all(|e| {
                let text = std::fs::read_to_string(&e.path).unwrap_or_default();
                e.recording.verify().is_ok()
                    && e.recording.provenance == Provenance::Live
                    && e.recording.model.as_deref().is_some_and(|m| !m.is_empty())
                    && !text.contains("http://")
                    && !text.contains("https://")
            })
            && live.iter().filter(|e| e.recording.library == "openui-default").count() >= 2
            && live.iter().filter(|e| e.recording.library == "intelligent-ui").count() >= 2,
        format!("{} files", live.len()),
    );
    r.check(
        "recordings: authored fixtures are labelled authored and regenerate byte for byte",
        authored.iter().all(|a| {
            entries.iter().any(|e| {
                e.recording == *a
                    && e.recording.provenance == Provenance::AuthoredFixture
                    && std::fs::read_to_string(&e.path).ok().as_deref() == Some(a.to_json_string().as_str())
            })
        }),
        "",
    );

    let wb = workbench::build(&db).expect("workbench");
    let window = adw::Window::builder().default_width(1480).default_height(920).content(&wb.root).build();
    window.present();
    pump_until(Duration::from_secs(2), || window.width() > 0);
    let view = wb.replay.view.clone();
    let stats_sum = Rc::new(RefCell::new(RenderStats::default()));
    let s = stats_sum.clone();
    view.on_event(move |e| {
        if let ViewEvent::Rendered(st) = e {
            let mut t = s.borrow_mut();
            t.created += st.created;
            t.updated += st.updated;
            t.reused += st.reused;
            t.replaced += st.replaced;
            t.disposed += st.disposed;
        }
    });

    // Replay with recorded timing, pause mid-stream.
    let index = wb.entries.borrow().iter().position(|e| e.recording.id == "inventory-restock").unwrap();
    let rec: Recording = wb.entries.borrow()[index].recording.clone();
    wb.set_speed(4.0);
    wb.play_recording(index);
    let total = rec.chunks.len();
    pump_until(Duration::from_secs(20), || wb.player.borrow().as_ref().is_some_and(|p| p.position() * 2 >= total));
    wb.toggle_pause();
    let pos = wb.player.borrow().as_ref().map_or(0, |p| p.position());
    pump_until(Duration::from_millis(300), || false);
    let pos_after = wb.player.borrow().as_ref().map_or(0, |p| p.position());
    let prefix: String = rec.chunks[..pos].iter().map(|c| c.text.as_str()).collect();
    r.check(
        "replay: pause stops delivery; the view holds exactly the delivered chunks",
        pos == pos_after
            && wb.replay.stream_state() == StreamState::Paused
            && wb.player.borrow().as_ref().map(|p| p.state()) == Some(PlayerState::Paused)
            && view.source() == prefix,
        format!("{pos}/{total} chunks"),
    );
    view.flush();
    let nodes = wb.replay.inspector.nodes();
    let tree_ok = !nodes.is_empty()
        && nodes.iter().all(|n| {
            let w = view.widget_for_key(&n.key);
            w.as_ref().map(|w| w.type_().name().to_string()) == n.native_type
        });
    r.check(
        "inspector: every tree node's native type is the mounted widget's GType",
        tree_ok,
        format!("{} nodes, e.g. {:?}", nodes.len(), nodes.get(1).map(|n| (&n.component, &n.native_type))),
    );
    let t = wb.replay.inspector.totals();
    let sdk = *stats_sum.borrow();
    r.check(
        "inspector: per-node outcomes add up to the SDK's RenderStats",
        t.created + t.replaced == sdk.created
            && t.updated == sdk.updated
            && t.reused == sdk.reused
            && t.replaced == sdk.replaced
            && t.disposed == sdk.disposed,
        format!("inspector {t:?} vs sdk {sdk:?}"),
    );
    let first_key = nodes.iter().find(|n| n.statement.as_deref() == Some("searchBox")).map(|n| n.key.clone());
    wb.replay.select(first_key.clone());
    let w1 = first_key.as_ref().and_then(|k| view.widget_for_key(k));
    let lit = w1.as_ref().is_some_and(|w| w.has_css_class("wb-highlight"));
    let other = nodes.iter().find(|n| n.statement.as_deref() == Some("header")).map(|n| n.key.clone());
    wb.replay.select(other.clone());
    let moved = !w1.as_ref().is_some_and(|w| w.has_css_class("wb-highlight"))
        && other.and_then(|k| view.widget_for_key(&k)).is_some_and(|w| w.has_css_class("wb-highlight"));
    r.check("inspector: selecting a node highlights its native widget (and only it)", lit && moved, "");

    // Resume at instant speed: same pipeline to the end, queries hit the demo DB.
    wb.set_speed(0.0);
    wb.toggle_pause();
    pump_until(Duration::from_secs(10), || wb.replay.stream_state() == StreamState::Done);
    pump_until(Duration::from_secs(5), || view.query_status("items").is_some_and(|s| s.has_result));
    r.check(
        "replay: finished text equals the recording (hash) and renders with no problems",
        openui_gtk::transport::sha256_hex(&view.source()) == rec.final_sha256 && view.diagnostics().is_empty(),
        format!("{:?}", view.diagnostics().iter().map(|d| &d.code).collect::<Vec<_>>()),
    );
    let activity = wb.replay.inspector.activity();
    r.check(
        "inspector: effect history records the real tool calls",
        activity.iter().any(|a| a.tool == "list_items" && a.phase == "started")
            && activity.iter().any(|a| a.tool == "list_items" && a.phase == "succeeded" && a.duration.is_some()),
        format!("{} records", activity.len()),
    );

    // Theme switch keeps widget identity and state.
    let key = nodes.iter().find(|n| n.component == "Input").map(|n| n.key.clone()).unwrap_or_default();
    let before = view.widget_for_key(&key);
    let state_before = view.state_snapshot();
    wb.set_theme(Theme::Dark);
    pump_until(Duration::from_millis(200), || false);
    wb.set_theme(Theme::HighContrast);
    pump_until(Duration::from_millis(200), || false);
    r.check(
        "theme: dark/high contrast keep the same widgets and state",
        before.is_some() && view.widget_for_key(&key) == before && view.state_snapshot() == state_before,
        key.clone(),
    );
    wb.set_theme(Theme::Light);

    // Inspector toggle.
    wb.set_inspector_visible(false);
    let hidden = !wb.replay.inspector_visible() && !wb.live.inspector_visible();
    wb.set_inspector_visible(true);
    r.check("inspector toggle hides and shows the panel", hidden && wb.replay.inspector_visible(), "");

    // Copy source goes to the clipboard.
    wb.copy_source();
    let clip: Rc<RefCell<Option<String>>> = Rc::default();
    let c = clip.clone();
    if let Some(d) = gtk::gdk::Display::default() {
        d.clipboard().read_text_async(gtk::gio::Cancellable::NONE, move |res| {
            *c.borrow_mut() = res.ok().flatten().map(|s| s.to_string());
        });
    }
    pump_until(Duration::from_secs(2), || clip.borrow().is_some());
    r.check(
        "copy source puts the program on the clipboard",
        clip.borrow().as_deref() == Some(view.source().as_str()),
        "",
    );

    // Demo DB reset only restores the demo data.
    let sku = "ELE-103";
    let seeded = wb.db.borrow().on_hand(sku).unwrap();
    wb.db.borrow_mut().restock(sku, 10, "test").unwrap();
    wb.reset_database();
    r.check("reset demo database restores the seed", wb.db.borrow().on_hand(sku).unwrap() == seeded, "");

    // The third host: triage recordings replay against the triage tracker (its own tools),
    // and the reset restores that tracker too.
    let mut triage_ok = Vec::new();
    for (id, query) in [("triage-board", "summary"), ("triage-issue", "issue"), ("triage-workload", "summary")] {
        let Some(i) = wb.entries.borrow().iter().position(|e| e.recording.id == id) else {
            triage_ok.push(format!("{id}: missing"));
            continue;
        };
        wb.set_speed(0.0);
        wb.play_recording(i);
        let done = pump_until(Duration::from_secs(10), || {
            wb.replay.stream_state() == StreamState::Done
                && view.pending_tool_calls() == 0
                && view.query_status(query).is_some_and(|s| s.has_result)
        });
        let diags: Vec<String> = view.diagnostics().iter().map(|d| d.code.clone()).collect();
        if !done || !diags.is_empty() {
            triage_ok.push(format!("{id}: done={done} {diags:?}"));
        }
    }
    r.check(
        "triage: the three triage recordings replay with real tool results and no problems",
        triage_ok.is_empty(),
        triage_ok.join("; "),
    );
    let seeded = wb.triage.borrow().status("ISS-110").unwrap();
    wb.triage.borrow_mut().close("ISS-110", "fixed").ok();
    wb.reset_database();
    r.check(
        "reset demo database also restores the triage tracker",
        wb.triage.borrow().status("ISS-110").unwrap() == seeded,
        seeded,
    );

    // A default-library live recording replays against the default library (the replay
    // studio switches), with Export off; then an Intelligent UI one switches back.
    let pick = |lib: &str| {
        wb.entries
            .borrow()
            .iter()
            .position(|e| e.recording.library == lib && e.recording.provenance == Provenance::Live)
    };
    if let (Some(d), Some(i)) = (pick("openui-default"), pick("intelligent-ui")) {
        wb.set_speed(0.0);
        wb.play_recording(d);
        pump_until(Duration::from_secs(30), || wb.replay.stream_state() == StreamState::Done);
        let on_default = wb.replay.view.library().is_openui_default() && wb.replay.view.mounted_count() > 3;
        let export_off = !wb.export_enabled();
        wb.play_recording(i);
        pump_until(Duration::from_secs(30), || wb.replay.stream_state() == StreamState::Done);
        let back = !wb.replay.view.library().is_openui_default() && wb.replay.view.mounted_count() > 3;
        r.check(
            "live recordings replay with their own library (default, then Intelligent UI); Export off on default",
            on_default && export_off && back,
            format!("{on_default} {export_off} {back}"),
        );
    } else {
        r.check("live recordings of both libraries are listed", false, "");
    }
    // The Live tab's library switch swaps the system prompt.
    let iui_prompt = wb.live_system_prompt();
    wb.set_live_library(1);
    let default_prompt = wb.live_system_prompt();
    let switched = wb.live.view.library().is_openui_default()
        && default_prompt != iui_prompt
        && default_prompt.contains("SnippetCardBlock");
    wb.set_live_library(0);
    r.check(
        "Live tab library switch: default library view and its system prompt, then back",
        switched && wb.live_system_prompt() == iui_prompt && !wb.live.view.library().is_openui_default(),
        "",
    );

    // Cancel mid-stream.
    wb.set_speed(1.0);
    wb.play_recording(index);
    pump_until(Duration::from_secs(10), || wb.player.borrow().as_ref().is_some_and(|p| p.position() >= 10));
    wb.cancel_stream();
    let src = view.source();
    pump_until(Duration::from_millis(400), || false);
    r.check(
        "cancel stops the replay where it is",
        wb.replay.stream_state() == StreamState::Cancelled && view.source() == src && !src.is_empty(),
        format!("{} bytes kept", src.len()),
    );

    // Reset view.
    wb.reset_view();
    view.flush();
    r.check(
        "reset view drops program, widgets and records",
        view.mounted_count() == 0 && view.source().is_empty() && wb.replay.inspector.nodes().is_empty(),
        "",
    );

    // Live: environment-configured endpoint (the mock), same pipeline, recorded with provenance.
    wb.stack.set_visible_child_name("live");
    wb.set_live_prompt("Show a greeting card.");
    wb.generate();
    pump_until(Duration::from_secs(10), || wb.live.stream_state() == StreamState::Done);
    let live_view = &wb.live.view;
    live_view.flush();
    let req = request.lock().unwrap().clone();
    let body: serde_json::Value =
        req.split("\r\n\r\n").nth(1).and_then(|b| serde_json::from_str(b).ok()).unwrap_or_default();
    r.check(
        "live: mock SSE stream renders through the same pipeline",
        live_view.source() == LIVE_PROGRAM && live_view.diagnostics().is_empty() && live_view.mounted_count() >= 3,
        format!("{} bytes", live_view.source().len()),
    );
    r.check(
        "live: request carries the generated system prompt, the user prompt and the key header",
        body["messages"][0]["content"] == wb.live_system_prompt()
            && body["messages"][1]["content"] == "Show a greeting card."
            && body["model"] == "mock-model"
            && req.contains(&format!("Authorization: Bearer {KEY}")),
        "",
    );
    let live_rec = wb.last_live_recording();
    let json_text = live_rec.as_ref().map(|r| r.to_json_string()).unwrap_or_default();
    r.check(
        "live: recording is labelled live with the model id, verifies, and never contains the key",
        live_rec.as_ref().is_some_and(|r| {
            r.provenance == Provenance::Live && r.model.as_deref() == Some("mock-model") && r.verify().is_ok()
        }) && !json_text.contains(KEY)
            && !json_text.contains("SECRET"),
        "",
    );
    wb.save_live_recording();
    let saved = recordings::load(&[recordings::user_dir()]);
    r.check(
        "live: saved recording appears in the Recordings list",
        saved.len() == 1 && wb.entries.borrow().iter().any(|e| e.recording.provenance == Provenance::Live),
        "",
    );

    window.destroy();
    drop(wb);

    // Hosted demo limits: a second Workbench behind a mock gate. The quota line shows what is
    // left; a 429 shows why live answers stopped and offers the recorded ones.
    let gate = mock_gate();
    unsafe {
        std::env::set_var("OPENAI_BASE_URL", &gate);
        std::env::remove_var("OPENAI_API_KEY");
        std::env::set_var("OPENUI_QUOTA_URL", format!("{gate}/quota"));
    }
    let wb = workbench::build(&db).expect("workbench behind the gate");
    let window = adw::Window::builder().default_width(1480).default_height(920).content(&wb.root).build();
    window.present();
    let shown = pump_until(Duration::from_secs(5), || wb.quota_label.is_visible());
    r.check(
        "demo gate: the Live tab shows the live answers left",
        shown && wb.quota_label.text() == "Live answers left: 1 of 5 this hour for you, 150 of 200 today for everyone.",
        wb.quota_label.text().to_string(),
    );
    wb.stack.set_visible_child_name("live");
    wb.set_live_prompt("Show a greeting card.");
    wb.generate();
    let limited = pump_until(Duration::from_secs(10), || wb.limit_box.is_visible());
    pump_until(Duration::from_secs(5), || wb.quota_label.text().contains("used"));
    r.check(
        "demo gate: a 429 shows why and the quota line says the hour is used",
        limited
            && wb.limit_label.text().contains("Hourly limit reached")
            && wb.quota_label.text().contains("more in 37 min"),
        format!("{:?} / {:?}", wb.limit_label.text(), wb.quota_label.text()),
    );
    wb.open_recorded_answers();
    pump_until(Duration::from_millis(300), || false);
    let selected_live = wb
        .recording_list
        .selected_row()
        .and_then(|row| {
            wb.entries.borrow().get(row.index() as usize).map(|e| e.recording.provenance == Provenance::Live)
        })
        .unwrap_or(false);
    r.check(
        "demo gate: \"Open recorded answers\" opens Recordings on a live-model recording",
        wb.stack.visible_child_name().as_deref() == Some("recordings") && selected_live,
        "",
    );
    let before = wb.live.view.source().len();
    wb.stack.set_visible_child_name("live");
    wb.generate();
    pump_until(Duration::from_millis(300), || false);
    r.check(
        "demo gate: with nothing left, Generate does not call the model again",
        wb.limit_box.is_visible() && wb.live.view.source().len() == before,
        "",
    );
    unsafe { std::env::remove_var("OPENUI_QUOTA_URL") };
    window.destroy();
    drop(wb);
    for file in [db.clone(), workbench::triage_path(&db), workbench::sales_path(&db)] {
        for s in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{s}", file.display()));
        }
    }
    let _ = std::fs::remove_dir_all(&user_dir);

    let passed = r.0.iter().filter(|c| c.1).count();
    let failed = r.0.len() - passed;
    let doc = json!({
        "suite": "workbench-gtk", "passed": passed, "failed": failed, "skipped": 0,
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "note": "live checks use a local mock SSE server; no real model was called",
        "checks": r.0.iter().map(|(n, ok, d)| json!({"check": n, "status": if *ok {"PASS"} else {"FAIL"}, "detail": d})).collect::<Vec<_>>(),
    });
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/test-results/workbench-gtk.json");
    std::fs::write(&out, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    println!("workbench-gtk: {passed} passed, {failed} failed");
    if failed > 0 {
        std::process::exit(1);
    }
}
