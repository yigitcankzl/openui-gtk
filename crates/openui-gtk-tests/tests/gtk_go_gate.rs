//! M0 GO gate: real GTK widgets in a real window (run under `xvfb-run`).
//!
//! Checks, each reported PASS/FAIL (or SKIP with a reason) and written to
//! `artifacts/test-results/gtk-go-gate.json`:
//! 1. A Card with Title, Input, Button and Text streams in arbitrary chunks (several seeds,
//!    including one character per chunk) without panics, and the final widgets are native.
//! 2. Typing into the real `GtkEntry` (GtkText `insert-at-cursor`, the signal key bindings and
//!    input methods use) updates the bound `$name`.
//! 3. A later chunk that adds a sibling keeps the same entry instance, its text, its caret
//!    position and its focus.
//! 4. A host Query runs through a registered tool when the stream ends and its result renders.
//! 5. Clicking the real `GtkButton` runs a Mutation through a registered async tool; the rest of
//!    the plan (`@Set`) waits for the reply.
//! 6. A tool the host did not register never runs and is reported.
//! 7. Two views do not share state.
//! 8. Lifecycle: patch keeps identity, cancel rejects chunks, reset drops widgets and makes late
//!    tool replies stale, unknown components fall back visibly, a dropped view is inert.
//! 9. Real X11 keyboard events (xdotool) reach the entry and the state (SKIP when unavailable).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{ErrorKind, Library, OpenUiView, ToolCall, ToolResponder, ViewEvent, ViewOptions, sync_tool};
use serde_json::json;

const HEAD: &str = r#"$name = ""
$saved = "no"
root = Card([title, field, save, status, extra])
title = Title("Restock request")
field = Input($name, "Item name", "text", "e.g. bolts")
save = Button("Save", Action([@Run(saveItem), @Set($saved, "yes")]))
status = Text("In stock: " + @Count(items.rows) + ", saved: " + $saved)
items = Query("list_items", {}, {rows: []})
saveItem = Mutation("save_item", {name: $name})
"#;
const TAIL: &str = "extra = Text(\"Added by a later chunk\")\n";

const FIELD: &str = "@root/children/@field";
const SAVE: &str = "@root/children/@save";
const STATUS: &str = "@root/children/@status";
const EXTRA: &str = "@root/children/@extra";

/// The statement under `key` is mounted as its real widget, not as a streaming placeholder
/// (placeholders are on by default since 0.2.0 and take the key before the statement arrives).
fn real_widget(view: &OpenUiView, key: &str) -> bool {
    fn find(n: &openui_gtk::RenderNode, key: &str) -> Option<bool> {
        if n.key.to_string() == key {
            return Some(n.component != openui_gtk::PENDING_COMPONENT);
        }
        n.children().iter().find_map(|c| find(c.node, key))
    }
    view.widget_for_key(key).is_some() && view.render_tree().and_then(|t| find(&t, key)).unwrap_or(false)
}

/// Runs the main loop until nothing is pending.
fn pump() {
    // Streamed text renders at the frame cadence (M4 scheduler): also wait until no render
    // is scheduled, at most 2 s.
    let ctx = glib::MainContext::default();
    let start = std::time::Instant::now();
    loop {
        for _ in 0..3 {
            while ctx.iteration(false) {}
        }
        if openui_gtk::instrumentation::counters().scheduled_renders == 0 || start.elapsed().as_secs() >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Runs the main loop until `done()` or the timeout.
fn pump_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let ctx = glib::MainContext::default();
    let start = Instant::now();
    while start.elapsed() < timeout {
        while ctx.iteration(false) {}
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

/// Deterministic chunk sizes (xorshift), 1..=max.
fn split(text: &str, seed: u64, max: usize) -> Vec<String> {
    let mut s = seed.max(1);
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let n = 1 + (s as usize) % max;
        let end = (i + n).min(chars.len());
        out.push(chars[i..end].iter().collect());
        i = end;
    }
    out
}

/// The first descendant of type `T` (depth-first), the widget itself included.
fn find<T: IsA<gtk::Widget>>(w: &gtk::Widget) -> Option<T> {
    if let Some(t) = w.downcast_ref::<T>() {
        return Some(t.clone());
    }
    let mut c = w.first_child();
    while let Some(child) = c {
        if let Some(t) = find::<T>(&child) {
            return Some(t);
        }
        c = child.next_sibling();
    }
    None
}

fn entry_of(view: &OpenUiView) -> Option<gtk::Entry> {
    find::<gtk::Entry>(&view.widget_for_key(FIELD)?)
}

fn text_widget(entry: &gtk::Entry) -> gtk::Text {
    entry.delegate().and_downcast::<gtk::Text>().expect("GtkEntry delegates to GtkText")
}

fn label_text(view: &OpenUiView, key: &str) -> Option<String> {
    view.widget_for_key(key)?.downcast::<gtk::Label>().ok().map(|l| l.text().to_string())
}

struct Report {
    results: Vec<(String, &'static str, String)>,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        let status = if ok { "PASS" } else { "FAIL" };
        println!("{status} {name}{}", if detail.is_empty() { String::new() } else { format!(" -- {detail}") });
        self.results.push((name.to_string(), status, detail));
    }

    fn skip(&mut self, name: &str, why: &str) {
        println!("SKIP {name} -- {why}");
        self.results.push((name.to_string(), "SKIP", why.to_string()));
    }
}

fn library() -> Library {
    Library::intelligent_ui()
}

/// Check 1: arbitrary chunking never panics and ends in the same native tree.
fn streaming_sweep(r: &mut Report) {
    let full = format!("{HEAD}{TAIL}");
    let mut failures = Vec::new();
    for (seed, max) in [(0u64, 1usize), (1, 3), (7, 5), (42, 9), (1234, 17), (99, 40)] {
        let view = OpenUiView::new(library(), ViewOptions::default());
        let chunks = if max == 1 { full.chars().map(String::from).collect() } else { split(&full, seed, max) };
        for c in &chunks {
            view.push(c).unwrap();
            pump();
        }
        view.finish().unwrap();
        pump();
        let tree = view.render_tree();
        let kinds: Vec<String> =
            tree.as_ref().map(|t| t.children().iter().map(|c| c.node.component.clone()).collect()).unwrap_or_default();
        let natives = [
            view.widget_for_key("@root")
                .is_some_and(|w| w.type_().name() == "OpenUiLayout" && w.has_css_class("openui-card")),
            view.widget_for_key(FIELD).is_some_and(|w| find::<gtk::Entry>(&w).is_some()),
            view.widget_for_key(SAVE).is_some_and(|w| w.is::<gtk::Button>()),
            view.widget_for_key(STATUS).is_some_and(|w| w.is::<gtk::Label>()),
            view.widget_for_key(EXTRA).is_some_and(|w| w.is::<gtk::Label>()),
        ];
        if kinds != ["Title", "Input", "Button", "Text", "Text"] || natives.contains(&false) {
            failures.push(format!(
                "seed {seed}/max {max}: {} chunks, children {kinds:?}, natives {natives:?}",
                chunks.len()
            ));
        }
    }
    r.check(
        "streaming: Card/Title/Input/Button/Text in arbitrary chunks (6 splits incl. 1 char)",
        failures.is_empty(),
        failures.join("; "),
    );
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        // Xvfb has no GL; the Cairo renderer is the honest headless choice.
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    gtk::init().expect("GTK init (run under xvfb-run)");
    let mut r = Report { results: Vec::new() };

    streaming_sweep(&mut r);

    // Main scenario: one window, one view.
    let window = gtk::Window::builder().title("openui-go-gate").default_width(480).default_height(360).build();
    let view = OpenUiView::new(library(), ViewOptions::default());
    window.set_child(Some(&view.widget()));
    window.present();

    let calls: Rc<RefCell<Vec<ToolCall>>> = Rc::default();
    let c = calls.clone();
    view.register_tool(
        "list_items",
        sync_tool(move |call| {
            c.borrow_mut().push(call.clone());
            Ok(json!({ "rows": [{"id": 1}, {"id": 2}, {"id": 3}] }))
        }),
    )
    .unwrap();
    // The mutation answers later, from a main-loop timeout, like a real async host.
    let c = calls.clone();
    view.register_tool("save_item", move |call: ToolCall, responder: ToolResponder| {
        c.borrow_mut().push(call.clone());
        glib::timeout_add_local_once(Duration::from_millis(30), move || {
            responder.resolve(Ok(json!({ "ok": true, "saved": call.args["name"] })))
        });
    })
    .unwrap();
    let events: Rc<RefCell<Vec<ViewEvent>>> = Rc::default();
    let e = events.clone();
    view.on_event(move |ev| e.borrow_mut().push(ev.clone()));

    for chunk in split(HEAD, 5, 11) {
        view.push(&chunk).unwrap();
        pump();
    }
    let entry = entry_of(&view);
    r.check("native GtkEntry exists while streaming", entry.is_some(), "");
    let Some(entry) = entry else { return finish(r) };
    let entry_ptr = entry.clone();

    // Check 2: type into the real widget.
    entry.grab_focus();
    let text = text_widget(&entry);
    text.emit_insert_at_cursor("bolts");
    pump();
    let state = view.state_snapshot();
    r.check(
        "typing in GtkEntry writes bound $name",
        state.get("$name") == Some(&json!("bolts")),
        format!("$name = {:?}", state.get("$name")),
    );
    entry.set_position(2);
    let before_extra = real_widget(&view, EXTRA);

    // Check 3: a later chunk adds a sibling.
    for chunk in split(TAIL, 9, 6) {
        view.push(&chunk).unwrap();
        pump();
    }
    let after = entry_of(&view);
    let same = after.as_ref() == Some(&entry_ptr);
    let focus_in_entry = gtk::prelude::GtkWindowExt::focus(&window)
        .is_some_and(|f| f.is_ancestor(&entry_ptr) || f == entry_ptr.clone().upcast::<gtk::Widget>());
    r.check(
        "later sibling chunk: same GtkEntry instance",
        same && !before_extra && real_widget(&view, EXTRA),
        format!("same={same}, sibling before={before_extra}, after={}", real_widget(&view, EXTRA)),
    );
    r.check("later sibling chunk: text kept", entry_ptr.text() == "bolts", format!("text={:?}", entry_ptr.text()));
    r.check("later sibling chunk: caret kept", entry_ptr.position() == 2, format!("position={}", entry_ptr.position()));
    r.check(
        "later sibling chunk: focus kept",
        focus_in_entry,
        format!("focus={:?}", gtk::prelude::GtkWindowExt::focus(&window).map(|f| f.type_().name())),
    );

    // Check 4: the query runs when the stream ends.
    view.finish().unwrap();
    let ok =
        pump_until(Duration::from_secs(2), || label_text(&view, STATUS).is_some_and(|t| t.starts_with("In stock: 3")));
    let query_calls = calls.borrow().iter().filter(|c| c.tool == "list_items").count();
    r.check(
        "Query: registered tool ran once at stream end and its result rendered",
        ok && query_calls == 1,
        format!("status={:?}, list_items calls={query_calls}", label_text(&view, STATUS)),
    );
    r.check("stream end keeps the entry instance", entry_of(&view).as_ref() == Some(&entry_ptr), "");

    // Check 5: click the real button; the plan waits for the async mutation.
    let status_label = view.widget_for_key(STATUS);
    let button = view.widget_for_key(SAVE).and_downcast::<gtk::Button>().expect("button");
    button.emit_clicked();
    pump();
    let saved_before_reply = view.state_snapshot().get("$saved").cloned();
    let replied = pump_until(Duration::from_secs(2), || view.state_snapshot().get("$saved") == Some(&json!("yes")));
    let mutation_calls: Vec<serde_json::Value> =
        calls.borrow().iter().filter(|c| c.tool == "save_item").map(|c| c.args.clone()).collect();
    r.check(
        "Mutation: button click calls registered tool with bound args",
        mutation_calls == [json!({"name": "bolts"})],
        format!("save_item args={mutation_calls:?}"),
    );
    r.check(
        "Mutation: @Set after @Run waits for the async reply",
        saved_before_reply == Some(json!("no")) && replied,
        format!("$saved before reply={saved_before_reply:?}, after={:?}", view.state_snapshot().get("$saved")),
    );
    pump();
    r.check(
        "state change re-renders label in place",
        label_text(&view, STATUS).is_some_and(|t| t.ends_with("saved: yes"))
            && view.widget_for_key(STATUS) == status_label,
        format!("status={:?}", label_text(&view, STATUS)),
    );
    r.check("entry instance survives the whole session", entry_of(&view).as_ref() == Some(&entry_ptr), "");
    capture_screenshot(&window, "m0-go-gate.png");

    // Check 6: unregistered tool.
    let other = OpenUiView::new(library(), ViewOptions::default());
    let ran = Rc::new(RefCell::new(false));
    let ran2 = ran.clone();
    other
        .register_tool(
            "allowed",
            sync_tool(move |_| {
                *ran2.borrow_mut() = true;
                Ok(json!(null))
            }),
        )
        .unwrap();
    other.set_program("root = Text(\"n: \" + @Count(q.rows))\nq = Query(\"rm_rf\", {}, {rows: []})").unwrap();
    pump();
    let diags = other.diagnostics();
    r.check(
        "unregistered tool never runs and is reported",
        !*ran.borrow()
            && diags.iter().any(|d| d.code == "tool-not-registered")
            && diags.iter().any(|d| d.code == "tool-not-found"),
        format!("codes={:?}", diags.iter().map(|d| d.code.clone()).collect::<Vec<_>>()),
    );

    // Check 7: two views do not share state.
    let a = OpenUiView::new(library(), ViewOptions::default());
    let b = OpenUiView::new(library(), ViewOptions::default());
    let program = format!("{HEAD}{TAIL}");
    a.set_program(&program).unwrap();
    b.set_program(&program).unwrap();
    pump();
    let (ea, eb) = (entry_of(&a).expect("entry a"), entry_of(&b).expect("entry b"));
    text_widget(&ea).emit_insert_at_cursor("only-a");
    pump();
    r.check(
        "two views do not share state",
        a.state_snapshot().get("$name") == Some(&json!("only-a"))
            && b.state_snapshot().get("$name") == Some(&json!(""))
            && eb.text().is_empty()
            && ea != eb,
        format!(
            "a={:?} b={:?} b entry={:?}",
            a.state_snapshot().get("$name"),
            b.state_snapshot().get("$name"),
            eb.text()
        ),
    );

    // Check 8: lifecycle.
    a.apply_patch("title = Title(\"Patched title\")").unwrap();
    pump();
    r.check(
        "apply_patch updates a statement and keeps the entry",
        label_text(&a, "@root/children/@title").as_deref() == Some("Patched title")
            && entry_of(&a).as_ref() == Some(&ea)
            && ea.text() == "only-a",
        format!("title={:?}", label_text(&a, "@root/children/@title")),
    );
    let c2 = OpenUiView::new(library(), ViewOptions::default());
    c2.push("root = Card([Text(\"x\")])\n").unwrap();
    c2.cancel();
    let rejected = c2.push("more").map_err(|e| e.kind());
    r.check("cancel rejects later chunks", rejected == Err(ErrorKind::InvalidState), format!("{rejected:?}"));

    let pending: Rc<RefCell<Option<ToolResponder>>> = Rc::default();
    let p = pending.clone();
    let d = OpenUiView::new(library(), ViewOptions::default());
    d.register_tool("slow", move |_c: ToolCall, resp: ToolResponder| *p.borrow_mut() = Some(resp)).unwrap();
    d.set_program(
        "root = Col([Text(\"v: \" + q.v), HtmlView(\"<p>x</p>\")])\nq = Query(\"slow\", {}, {v: \"default\"})",
    )
    .unwrap();
    pump();
    // HtmlView never gets a factory (no HTML rendering, D-005): it falls back to a visible placeholder.
    let unknown_ok = d.diagnostics().iter().any(|x| x.code == "renderer-unknown-component")
        && d.widget_for_key("@root/children.1").is_some_and(|w| w.has_css_class("openui-unknown"));
    d.reset();
    pump();
    let mounted_after_reset = d.mounted_count();
    if let Some(resp) = pending.borrow_mut().take() {
        resp.resolve(Ok(json!({"v": "late"})));
    }
    pump();
    r.check(
        "reset drops widgets; late tool reply is stale",
        mounted_after_reset == 0
            && d.diagnostics().iter().any(|x| x.code == "tool-stale-reply")
            && d.render_tree().is_none(),
        format!(
            "mounted={mounted_after_reset}, codes={:?}",
            d.diagnostics().iter().map(|x| x.code.clone()).collect::<Vec<_>>()
        ),
    );
    r.check("component without a factory falls back visibly and is reported", unknown_ok, "");
    d.set_program("root = Text(\"after reset\")").unwrap();
    pump();
    r.check("set_program after reset renders", d.widget_for_key("@root").is_some(), "");

    // Destroy: dropping the last view handle ends the session; its widgets' signal handlers
    // hold only weak handles, so input on a widget that outlives the view is a no-op.
    let weak_probe = ea.clone();
    drop(a);
    text_widget(&weak_probe).emit_insert_at_cursor("!");
    pump();
    r.check(
        "destroy: input on a widget outliving its view is ignored safely",
        weak_probe.text() == "only-a!" && b.state_snapshot().get("$name") == Some(&json!("")),
        format!("text={:?}", weak_probe.text()),
    );

    // Check 9: real keyboard events through the X server.
    xdotool_typing(&mut r, &window, &view, &entry_ptr);

    let host_events = events.borrow().iter().filter(|e| matches!(e, ViewEvent::Host(_))).count();
    println!("info: host events seen by on_event: {host_events}");
    window.close();
    finish(r)
}

fn xdotool_typing(r: &mut Report, window: &gtk::Window, view: &OpenUiView, entry: &gtk::Entry) {
    let name = "real X11 key events (xdotool) reach GtkEntry and state";
    let is_x11 = gtk::gdk::Display::default().is_some_and(|d| d.type_().name() == "GdkX11Display");
    if !is_x11 || std::process::Command::new("xdotool").arg("version").output().is_err() {
        return r.skip(name, "needs an X11 display and xdotool");
    }
    entry.grab_focus();
    entry.set_position(-1);
    pump();
    let wid = std::process::Command::new("xdotool").args(["search", "--name", "^openui-go-gate$"]).output();
    let Some(wid) =
        wid.ok().and_then(|o| String::from_utf8(o.stdout).ok()).and_then(|s| s.lines().next().map(str::to_string))
    else {
        return r.skip(name, "window not found by xdotool");
    };
    let _ = window;
    let child = std::process::Command::new("xdotool")
        .args(["windowfocus", "--sync", &wid, "type", "--delay", "20", "XY"])
        .spawn();
    let Ok(mut child) = child else { return r.skip(name, "xdotool failed to start") };
    let ok = pump_until(Duration::from_secs(5), || view.state_snapshot().get("$name") == Some(&json!("boltsXY")));
    let _ = child.wait();
    r.check(name, ok, format!("entry={:?} $name={:?}", entry.text(), view.state_snapshot().get("$name")));
}

/// Saves the X display region of `window` (top-left, no window manager under Xvfb) as
/// evidence. Best effort: needs ffmpeg and an X11 display; never fails the gate.
fn capture_screenshot(window: &gtk::Window, file: &str) {
    let Ok(display) = std::env::var("DISPLAY") else { return };
    pump_until(Duration::from_millis(300), || false);
    let (w, h) = (window.width().max(1), window.height().max(1));
    let dir = openui_gtk_tests::fixtures::repo_root().join("artifacts/screenshots");
    let _ = std::fs::create_dir_all(&dir);
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-y",
            "-f",
            "x11grab",
            "-video_size",
            &format!("{w}x{h}"),
            "-i",
            &format!("{display}+0,0"),
        ])
        .args(["-frames:v", "1"])
        .arg(dir.join(file))
        .status();
    println!("info: screenshot {file}: {status:?}");
}

fn finish(r: Report) {
    let failed = r.results.iter().filter(|(_, s, _)| *s == "FAIL").count();
    let passed = r.results.iter().filter(|(_, s, _)| *s == "PASS").count();
    let skipped = r.results.iter().filter(|(_, s, _)| *s == "SKIP").count();
    let dir = openui_gtk_tests::fixtures::repo_root().join("artifacts/test-results");
    std::fs::create_dir_all(&dir).unwrap();
    let doc = json!({
        "suite": "gtk-go-gate",
        "display": std::env::var("DISPLAY").ok(),
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "gtk_runtime_version": format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()),
        "passed": passed, "failed": failed, "skipped": skipped,
        "checks": r.results.iter().map(|(n, s, d)| json!({"check": n, "status": s, "detail": d})).collect::<Vec<_>>(),
    });
    std::fs::write(dir.join("gtk-go-gate.json"), serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    println!("gtk-go-gate: {passed} passed, {failed} failed, {skipped} skipped");
    if failed > 0 {
        std::process::exit(1);
    }
}
