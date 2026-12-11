//! M5 security suite through real GTK views under `xvfb-run`: destructive-mutation
//! confirmation, cancelled and dropped sessions, stale callbacks, the view-wide tool limit,
//! resource limits with diagnostics, the URI/path policy, markup and CSS injection, image
//! limits and cache isolation, secret redaction, cross-view isolation and a seeded fuzz of
//! hostile program text.
//!
//! Gaps only: the M2 checks (timeout, per-tool concurrency, argument schema, query-only tool
//! used by a Mutation, unregistered tool, duplicate clicks on a pending mutation, re-entrant
//! handlers, two views with the same tool) stay in `gtk_forms` and are not repeated here.
//! Results: `artifacts/test-results/gtk-security.json`.

#[path = "common/mod.rs"]
mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use common::*;
use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{
    ComponentFactory, ConfirmRequest, ConfirmResponder, ErrorKind, HostEvent, ImageFactory, ImageFetchDone,
    ImagePolicy, Library, Limits, NodeContext, NodeHandle, OpenUiView, RenderNode, ToolCall, ToolError, ToolOptions,
    ToolResponder, UpdateOutcome, ViewEvent, ViewOptions, sync_tool,
};
use serde_json::{Value as J, json};

fn lib() -> Library {
    Library::intelligent_ui()
}

fn view_with(win: &gtk::Window, options: ViewOptions) -> (OpenUiView, Rc<RefCell<Vec<HostEvent>>>) {
    let view = OpenUiView::new(lib(), options);
    host(win, &view.widget());
    let events: Rc<RefCell<Vec<HostEvent>>> = Rc::default();
    let e = events.clone();
    view.on_event(move |ev| {
        if let ViewEvent::Host(h) = ev {
            e.borrow_mut().push(h.clone());
        }
    });
    (view, events)
}

/// Puts `widget` in the window inside a scroller, as hosts do: a GtkWindow grows to its
/// content's natural height, and an X11 window taller than 32767 px fails with BadAlloc.
fn host(win: &gtk::Window, widget: &gtk::Widget) {
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(widget).build();
    win.set_child(Some(&scroller));
}

fn codes(view: &OpenUiView) -> Vec<String> {
    view.diagnostics().into_iter().map(|d| d.code).collect()
}

fn has(view: &OpenUiView, code: &str) -> bool {
    codes(view).iter().any(|c| c == code)
}

fn state(view: &OpenUiView, k: &str) -> J {
    view.state_snapshot().get(k).cloned().unwrap_or(J::Null)
}

fn click(view: &OpenUiView, id: &str) {
    widget_of(view, id).and_then(|w| w.downcast::<gtk::Button>().ok()).expect("button").emit_clicked();
    pump();
}

type Held = Rc<RefCell<Vec<(ToolCall, ToolResponder)>>>;

fn holding_tool(view: &OpenUiView, name: &str, options: ToolOptions) -> Held {
    let held: Held = Rc::default();
    let h = held.clone();
    view.register_tool_with(name, move |c: ToolCall, resp: ToolResponder| h.borrow_mut().push((c, resp)), options)
        .unwrap();
    held
}

fn counting_tool(view: &OpenUiView, name: &str, options: ToolOptions) -> Rc<Cell<usize>> {
    let n = Rc::new(Cell::new(0));
    let c = n.clone();
    view.register_tool_with(
        name,
        sync_tool(move |_| {
            c.set(c.get() + 1);
            Ok(json!({"ok": true}))
        }),
        options,
    )
    .unwrap();
    n
}

type Asks = Rc<RefCell<Vec<(ConfirmRequest, ConfirmResponder)>>>;

fn holding_confirm(view: &OpenUiView) -> Asks {
    let asks: Asks = Rc::default();
    let a = asks.clone();
    view.set_confirm_handler(move |req: ConfirmRequest, resp: ConfirmResponder| a.borrow_mut().push((req, resp)));
    asks
}

const DELETE_PROGRAM: &str = r#"$done = "no"
root = Col([go, Text("done=" + $done)])
go = Button("Delete", Action([@Run(del), @Set($done, "yes")]))
del = Mutation("delete_item", {id: 7})
"#;

// ---------------------------------------------------------------------------------------------

fn confirmation(r: &mut Report, win: &gtk::Window) {
    // Default deny: a destructive tool with no confirm handler never runs.
    let (view, _) = view_with(win, ViewOptions::default());
    let runs = counting_tool(&view, "delete_item", ToolOptions::default().destructive());
    view.set_program(DELETE_PROGRAM).unwrap();
    pump();
    click(&view, "go");
    pump();
    r.check(
        "Confirm: a destructive tool without a confirm handler is refused (deny by default) and its plan stops",
        runs.get() == 0 && has(&view, "tool-confirmation-required") && state(&view, "$done") == json!("no"),
        format!("runs={} codes={:?} $done={}", runs.get(), codes(&view), state(&view, "$done")),
    );

    // The user declines.
    let (view, _) = view_with(win, ViewOptions::default());
    let runs = counting_tool(&view, "delete_item", ToolOptions::default().destructive());
    let asks = holding_confirm(&view);
    view.set_program(DELETE_PROGRAM).unwrap();
    pump();
    click(&view, "go");
    let asked = asks.borrow().len();
    let request = asks.borrow().first().map(|(q, _)| q.clone());
    let pending = view.pending_tool_calls();
    if let Some((_, resp)) = asks.borrow_mut().pop() {
        resp.deny();
    }
    pump();
    r.check(
        "Confirm: the host sees tool, args and statement; a declined call never runs and its plan stops",
        asked == 1
            && request
                .as_ref()
                .is_some_and(|q| q.tool == "delete_item" && q.args == json!({"id": 7}) && q.statement == "del")
            && pending == 1
            && runs.get() == 0
            && has(&view, "tool-confirmation-denied")
            && state(&view, "$done") == json!("no"),
        format!("asked={asked} req={request:?} pending={pending} runs={} codes={:?}", runs.get(), codes(&view)),
    );

    // Approved later; duplicate clicks while the dialog is open ask once and run once.
    let (view, _) = view_with(win, ViewOptions::default());
    let runs = counting_tool(&view, "delete_item", ToolOptions::default().destructive());
    let asks = holding_confirm(&view);
    view.set_program(DELETE_PROGRAM).unwrap();
    pump();
    click(&view, "go");
    click(&view, "go");
    click(&view, "go");
    let asked = asks.borrow().len();
    let resp = asks.borrow_mut().pop().map(|(_, r)| r);
    if let Some(resp) = resp {
        glib::timeout_add_local_once(Duration::from_millis(30), move || resp.approve());
    }
    pump_until(Duration::from_secs(2), || runs.get() > 0);
    pump();
    r.check(
        "Confirm: approved asynchronously it runs exactly once (three clicks while asking) and the plan continues",
        asked == 1 && runs.get() == 1 && state(&view, "$done") == json!("yes") && view.pending_tool_calls() == 0,
        format!("asked={asked} runs={} $done={}", runs.get(), state(&view, "$done")),
    );

    // A dropped responder is a "no".
    let (view, _) = view_with(win, ViewOptions::default());
    let runs = counting_tool(&view, "delete_item", ToolOptions::default().destructive());
    view.set_confirm_handler(|_req: ConfirmRequest, _resp: ConfirmResponder| {});
    view.set_program(DELETE_PROGRAM).unwrap();
    pump();
    click(&view, "go");
    pump();
    r.check(
        "Confirm: a confirm handler that drops the responder unanswered denies the call",
        runs.get() == 0 && has(&view, "tool-confirmation-denied") && view.pending_tool_calls() == 0,
        format!("runs={} codes={:?}", runs.get(), codes(&view)),
    );

    // Reset while asking: a late approval does nothing.
    let (view, _) = view_with(win, ViewOptions::default());
    let runs = counting_tool(&view, "delete_item", ToolOptions::default().destructive());
    let asks = holding_confirm(&view);
    view.set_program(DELETE_PROGRAM).unwrap();
    pump();
    click(&view, "go");
    view.reset();
    let resp = asks.borrow_mut().pop().map(|(_, r)| r);
    let cancelled = resp.as_ref().is_some_and(ConfirmResponder::is_cancelled);
    if let Some(resp) = resp {
        resp.approve();
    }
    pump();
    r.check(
        "Confirm: reset while the user decides cancels the request; a late approval never runs the tool",
        cancelled && runs.get() == 0 && view.pending_tool_calls() == 0,
        format!("cancelled={cancelled} runs={}", runs.get()),
    );

    // A destructive tool can never be called from a Query (queries run without a click).
    let (view, _) = view_with(win, ViewOptions::default());
    let runs = counting_tool(&view, "wipe", ToolOptions::default().destructive());
    let asks = holding_confirm(&view);
    view.set_program("root = Text(\"v=\" + q.v)\nq = Query(\"wipe\", {}, {v: 0})").unwrap();
    pump();
    r.check(
        "Confirm: a destructive tool used by a Query is refused before any confirmation (destructive implies mutations only)",
        runs.get() == 0 && asks.borrow().is_empty() && has(&view, "tool-not-allowed"),
        format!("runs={} asks={} codes={:?}", runs.get(), asks.borrow().len(), codes(&view)),
    );

    // Failed validation stops a destructive mutation before it is even asked for.
    let (view, _) = view_with(win, ViewOptions::default());
    let runs = counting_tool(&view, "delete_item", ToolOptions::default().destructive());
    let asks = holding_confirm(&view);
    view.set_program(
        r#"$why = ""
root = Form([Input($why, "Reason", "text", null, {required: true}), go])
go = Button("Delete", Action([@Run(del)]))
del = Mutation("delete_item", {why: $why})
"#,
    )
    .unwrap();
    pump();
    click(&view, "go");
    r.check(
        "Confirm: a form with a failing rule never asks and never runs the destructive mutation",
        runs.get() == 0 && asks.borrow().is_empty(),
        format!("runs={} asks={}", runs.get(), asks.borrow().len()),
    );
}

fn sessions(r: &mut Report, win: &gtk::Window) {
    // cancel() with a call in flight.
    let (view, _) = view_with(win, ViewOptions::default());
    let held = holding_tool(&view, "slow", ToolOptions::default());
    view.set_program("root = Text(\"v=\" + q.v)\nq = Query(\"slow\", {}, {v: \"default\"})").unwrap();
    pump();
    view.cancel();
    let call = held.borrow_mut().pop();
    let cancelled = call.as_ref().is_some_and(|(_, r)| r.is_cancelled());
    if let Some((_, resp)) = call {
        resp.resolve(Ok(json!({"v": "late"})));
    }
    pump();
    r.check(
        "Sessions: cancel() marks in-flight calls cancelled and ignores their replies",
        cancelled
            && has(&view, "tool-stale-reply")
            && visible_texts(&view.widget()).join("") == "v=default"
            && view.pending_tool_calls() == 0,
        format!("cancelled={cancelled} codes={:?} text={:?}", codes(&view), visible_texts(&view.widget())),
    );

    // The view is dropped with a call in flight.
    let (view, _) = view_with(win, ViewOptions::default());
    let held = holding_tool(&view, "slow", ToolOptions::default());
    view.set_program("root = Text(\"v=\" + q.v)\nq = Query(\"slow\", {}, {v: 0})").unwrap();
    pump();
    win.set_child(None::<&gtk::Widget>);
    drop(view);
    pump();
    let call = held.borrow_mut().pop();
    let cancelled = call.as_ref().is_some_and(|(_, r)| r.is_cancelled());
    if let Some((_, resp)) = call {
        resp.resolve(Ok(json!({"v": 1})));
    }
    pump();
    r.check("Sessions: a reply after the view was dropped is ignored without a crash", cancelled, "");

    // Stale widget callbacks: a handle kept by a host widget outlives its view.
    let kept: Rc<RefCell<Option<NodeHandle>>> = Rc::default();
    struct Capture(Rc<RefCell<Option<NodeHandle>>>);
    impl ComponentFactory for Capture {
        fn create(&self, _node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
            *self.0.borrow_mut() = Some(ctx.handle().clone());
            gtk::Button::with_label("captured").upcast()
        }
        fn update(&self, _w: &gtk::Widget, _o: &RenderNode, _n: &RenderNode, _c: &NodeContext) -> UpdateOutcome {
            UpdateOutcome::Updated
        }
    }
    let (view, _) = view_with(win, ViewOptions::default());
    let runs = counting_tool(&view, "save", ToolOptions::default());
    view.register_component("Button", Capture(kept.clone())).unwrap();
    view.set_program("root = Col([b])\nb = Button(\"Save\", Action([@Run(m)]))\nm = Mutation(\"save\", {})").unwrap();
    pump();
    let alive_before = kept.borrow().as_ref().is_some_and(NodeHandle::is_alive);
    win.set_child(None::<&gtk::Widget>);
    drop(view);
    pump();
    let handle = kept.borrow().clone();
    let mut accepted = true;
    if let Some(h) = &handle {
        h.activate("action");
        h.user_input("value", "input", json!("x"));
        h.validate();
        h.submit();
        accepted = h.open_url("https://example.com/");
    }
    pump();
    r.check(
        "Sessions: a widget handle used after its view was dropped does nothing (no tool call, no URL, no crash)",
        alive_before && handle.as_ref().is_some_and(|h| !h.is_alive()) && runs.get() == 0 && !accepted,
        format!("alive_before={alive_before} runs={} open_url accepted={accepted}", runs.get()),
    );

    // The view-wide tool limit across different tools.
    let (view, _) =
        view_with(win, ViewOptions::default().with_limits(Limits::default().with_max_tool_calls_in_flight(2)));
    let in_flight = Rc::new(Cell::new(0usize));
    let max_seen = Rc::new(Cell::new(0usize));
    let done = Rc::new(Cell::new(0usize));
    for name in ["t1", "t2", "t3", "t4", "t5"] {
        let (f, m, d) = (in_flight.clone(), max_seen.clone(), done.clone());
        view.register_tool(name, move |_c: ToolCall, resp: ToolResponder| {
            f.set(f.get() + 1);
            m.set(m.get().max(f.get()));
            let (f, d) = (f.clone(), d.clone());
            glib::timeout_add_local_once(Duration::from_millis(30), move || {
                f.set(f.get() - 1);
                d.set(d.get() + 1);
                resp.resolve(Ok(json!({"v": 1})));
            });
        })
        .unwrap();
    }
    view.set_program(
        "root = Text(\"\" + (a.v + b.v + c.v + d.v + e.v))\na = Query(\"t1\", {}, {v: 0})\nb = Query(\"t2\", {}, {v: 0})\nc = Query(\"t3\", {}, {v: 0})\nd = Query(\"t4\", {}, {v: 0})\ne = Query(\"t5\", {}, {v: 0})",
    )
    .unwrap();
    let all = pump_until(Duration::from_secs(3), || done.get() == 5);
    pump();
    r.check(
        "Sessions: Limits::max_tool_calls_in_flight = 2 holds across five different tools; all answer",
        all && max_seen.get() == 2 && visible_texts(&view.widget()).join("") == "5",
        format!("max in flight={} done={} text={:?}", max_seen.get(), done.get(), visible_texts(&view.widget())),
    );
}

// ---------------------------------------------------------------------------------------------

fn limits(r: &mut Report, win: &gtk::Window) {
    // Source bytes while streaming: the stream stops, what rendered stays.
    let (view, _) = view_with(win, ViewOptions::default().with_max_source_bytes(64));
    view.push("root = Col([Text(\"kept\")])\n").unwrap();
    pump();
    view.flush();
    let over = view.push(&format!("t = Text(\"{}\")\n", "x".repeat(100))).map_err(|e| e.kind());
    let after = view.push("u = Text(\"y\")\n").map_err(|e| e.kind());
    pump();
    r.check(
        "Limits: a chunk over max_source_bytes is refused, the stream stops, the rendered part stays, diagnostic limit-source-bytes",
        over == Err(ErrorKind::LimitExceeded)
            && after == Err(ErrorKind::InvalidState)
            && has(&view, "limit-source-bytes")
            && visible_texts(&view.widget()) == ["kept"],
        format!("over={over:?} after={after:?} codes={:?} text={:?}", codes(&view), visible_texts(&view.widget())),
    );

    // Bracket nesting (parser stack) and statement count (whole programs).
    let (view, _) = view_with(win, ViewOptions::default());
    view.set_program("root = Text(\"previous\")").unwrap();
    pump();
    let deep = format!("root = Col([{}Text(\"x\"){}])", "Col([".repeat(80), "])".repeat(80));
    let deep_err = view.set_program(&deep).map_err(|e| e.kind());
    let many: String = (0..30).map(|i| format!("s{i} = {i}\n")).collect::<String>() + "root = Text(\"x\")\n";
    let limited = OpenUiView::new(lib(), ViewOptions::default().with_limits(Limits::default().with_max_statements(20)));
    let many_err = limited.set_program(&many).map_err(|e| e.kind());
    pump();
    r.check(
        "Limits: programs over the nesting or statement limit are refused before parsing; the previous program stays",
        deep_err == Err(ErrorKind::LimitExceeded)
            && has(&view, "limit-source-depth")
            && visible_texts(&view.widget()) == ["previous"]
            && many_err == Err(ErrorKind::LimitExceeded)
            && has(&limited, "limit-statements"),
        format!("deep={deep_err:?} many={many_err:?} codes={:?}", codes(&view)),
    );

    // Streaming the same deep text chunk by chunk stops at the limit too.
    let (view, _) = view_with(win, ViewOptions::default());
    let mut refused = None;
    for (i, ch) in deep.as_bytes().chunks(7).enumerate() {
        if let Err(e) = view.push(std::str::from_utf8(ch).unwrap()) {
            refused = Some((i, e.kind()));
            break;
        }
    }
    pump();
    r.check(
        "Limits: a stream that nests too deep is stopped at the chunk that crosses the limit",
        refused.is_some_and(|(_, k)| k == ErrorKind::LimitExceeded) && has(&view, "limit-source-depth"),
        format!("refused={refused:?}"),
    );

    // Render-tree limits: a reference chain nests deeper than its text.
    let (view, _) = view_with(win, ViewOptions::default().with_limits(Limits::default().with_max_depth(12)));
    let mut chain = String::from("root = Col([s0])\n");
    for i in 0..400 {
        chain.push_str(&format!("s{i} = Card([s{}])\n", i + 1));
    }
    chain.push_str("s400 = Text(\"bottom\")\n");
    view.set_program(&chain).unwrap();
    pump();
    let mounted = view.mounted_count();
    r.check(
        "Limits: a 400-deep reference chain renders only max_depth (12) levels, diagnostic limit-depth",
        (10..=12).contains(&mounted) && has(&view, "limit-depth"),
        format!("mounted={mounted} codes={:?}", codes(&view)),
    );

    let (view, _) = view_with(win, ViewOptions::default().with_limits(Limits::default().with_max_nodes(300)));
    view.set_program("root = Col(@Each(@Range(0, 5000), \"i\", Text(\"row \" + i)))").unwrap();
    pump();
    let mounted = view.mounted_count();
    r.check(
        "Limits: 5,000 generated components are cut at max_nodes (300), diagnostic limit-nodes",
        mounted <= 300 && mounted > 200 && has(&view, "limit-nodes"),
        format!("mounted={mounted} codes={:?}", codes(&view)),
    );

    let (view, _) = view_with(win, ViewOptions::default().with_limits(Limits::default().with_max_list_items(50)));
    view.set_program("root = Col([Table([\"n\"], @Each(@Range(0, 2000), \"i\", [i]))])").unwrap();
    pump();
    let rows = widget_of(&view, "root")
        .and_then(|w| find_all::<gtk::Widget>(&w).into_iter().find_map(|c| openui_gtk::__data_testing::table_stats(&c)))
        .map(|(rows, _, _)| rows);
    r.check(
        "Limits: a 2,000-row table is cut to max_list_items (50), diagnostic limit-list-size",
        rows == Some(50) && has(&view, "limit-list-size"),
        format!("rows={rows:?} codes={:?}", codes(&view)),
    );

    let (view, _) = view_with(win, ViewOptions::default().with_limits(Limits::default().with_max_eval_steps(50_000)));
    let started = std::time::Instant::now();
    view.set_program("root = Col(@Each(@Range(0, 2000), \"i\", Col(@Each(@Range(0, 2000), \"j\", Text(\"\" + j)))))")
        .unwrap();
    pump();
    let took = started.elapsed();
    r.check(
        "Limits: nested @Each over 4,000,000 items stops at the evaluation step budget, diagnostic too-large, view responsive",
        has(&view, "too-large") && took < Duration::from_secs(10),
        format!("took={took:?} mounted={} codes={:?}", view.mounted_count(), codes(&view)),
    );
}

// ---------------------------------------------------------------------------------------------

/// A PNG header claiming `w`×`h` pixels (no pixel data): a decompression-bomb probe.
fn png_header(w: u32, h: u32) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        let mut body = kind.to_vec();
        body.extend(data);
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(&body);
        out.extend(crc32(&body).to_be_bytes());
    };
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    // A few compressed zero bytes: real pixel data would follow in a bomb.
    chunk(b"IDAT", &[0x78, 0x9c, 0x63, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01]);
    chunk(b"IEND", &[]);
    out
}

/// A GIF whose screen and frame claim 65535×65535 pixels.
fn gif_header() -> Vec<u8> {
    let mut g = b"GIF89a".to_vec();
    g.extend([0xff, 0xff, 0xff, 0xff, 0x80, 0, 0]); // screen 65535x65535, 2-color table
    g.extend([0, 0, 0, 255, 255, 255]);
    g.extend([0x2c, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0]); // frame 65535x65535
    g.extend([2, 2, 0x4c, 0x01, 0, 0x3b]);
    g
}

fn image_phase(view: &OpenUiView) -> Vec<String> {
    find_all::<gtk::Widget>(&view.widget())
        .iter()
        .filter_map(openui_gtk::__data_testing::image_info)
        .map(|(phase, _, _)| phase)
        .collect()
}

fn images(r: &mut Report, win: &gtk::Window) {
    // Pixel bomb in a data: URI.
    let (view, _) = view_with(win, ViewOptions::default());
    let png = glib::base64_encode(&png_header(60_000, 60_000));
    let gif = glib::base64_encode(&gif_header());
    view.set_program(&format!(
        "root = Col([Image(\"data:image/png;base64,{png}\", \"PNG bomb\"), Image(\"data:image/gif;base64,{gif}\", \"GIF bomb\")])"
    ))
    .unwrap();
    pump();
    let phase = image_phase(&view);
    r.check(
        "Images: PNG (60000x60000) and GIF (65535x65535) pixel bombs are refused before any pixel buffer is allocated",
        phase.len() == 2 && phase.iter().all(|p| p.contains("too many pixels")),
        format!("{phase:?}"),
    );

    // Cache isolation: a file one view may load is not shown by a view without file access.
    let dir = std::env::temp_dir().join(format!("openui-sec-img-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pb = gtk::gdk_pixbuf::Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 8, 8).unwrap();
    pb.fill(0x3366ccff);
    pb.savev(dir.join("photo.png"), "png", &[]).unwrap();
    let (a, _) = view_with(win, ViewOptions::default());
    a.register_component("Image", ImageFactory::new(ImagePolicy::default().with_asset_dir(&dir))).unwrap();
    a.set_program("root = Col([Image(\"photo.png\", \"Photo\")])").unwrap();
    pump();
    let phase_a = image_phase(&a);
    let (b, _) = view_with(win, ViewOptions::default());
    b.set_program("root = Col([Image(\"photo.png\", \"Photo\")])").unwrap();
    pump();
    let phase_b = image_phase(&b);
    let (c, _) = view_with(win, ViewOptions::default());
    c.register_component("Image", ImageFactory::new(ImagePolicy::default().with_asset_dir(&dir).with_max_pixels(10)))
        .unwrap();
    c.set_program("root = Col([Image(\"photo.png\", \"Photo\")])").unwrap();
    pump();
    let phase_c = image_phase(&c);
    let _ = std::fs::remove_dir_all(&dir);
    r.check(
        "Images: the shared decode cache never bypasses a view's own policy (no file access, smaller pixel limit)",
        phase_a == ["Loaded"]
            && phase_b.len() == 1
            && phase_b[0].contains("local files are off")
            && phase_c.len() == 1
            && phase_c[0] != "Loaded",
        format!("a={phase_a:?} b={phase_b:?} c={phase_c:?}"),
    );

    // Host fetch concurrency.
    type Calls = Rc<RefCell<Vec<(String, ImageFetchDone)>>>;
    let calls: Calls = Rc::default();
    let cl = calls.clone();
    let policy = ImagePolicy::default()
        .with_http_fetcher(move |url: &str, done: ImageFetchDone| cl.borrow_mut().push((url.to_string(), done)))
        .with_max_concurrent_fetches(2);
    let (view, _) = view_with(win, ViewOptions::default());
    view.register_component("Image", ImageFactory::new(policy.clone())).unwrap();
    let imgs: Vec<String> = (0..5).map(|i| format!("Image(\"https://img.example/{i}.png\", \"P{i}\")")).collect();
    view.set_program(&format!("root = Col([{}])", imgs.join(", "))).unwrap();
    pump();
    let first = calls.borrow().len();
    let in_flight = policy.fetches_in_flight();
    let mut answered = 0;
    while answered < 5 {
        let next = { if calls.borrow().is_empty() { None } else { Some(calls.borrow_mut().remove(0)) } };
        let Some((_, done)) = next else { break };
        done(Err("offline".into()));
        answered += 1;
        pump();
    }
    r.check(
        "Images: at most 2 host fetches run at once (with_max_concurrent_fetches); the rest start as slots free",
        first == 2 && in_flight == 2 && answered == 5 && policy.fetches_in_flight() == 0,
        format!("first={first} in_flight={in_flight} answered={answered}"),
    );
}

// ---------------------------------------------------------------------------------------------

fn uri_markup_css(r: &mut Report, win: &gtk::Window) {
    let (view, events) = view_with(win, ViewOptions::default());
    view.set_program(
        r#"root = Col([a, b, c, d, ok])
a = Button("A", Action([@OpenUrl("javascript:alert(1)")]))
b = Button("B", Action([@OpenUrl("file:///etc/passwd")]))
c = Button("C", Action([@OpenUrl("data:text/html,<script>x</script>")]))
d = Button("D", Action([@OpenUrl("/relative/path")]))
ok = Button("OK", Action([@OpenUrl("https://example.com/ok")]))
"#,
    )
    .unwrap();
    pump();
    for id in ["a", "b", "c", "d", "ok"] {
        click(&view, id);
    }
    let urls: Vec<J> =
        events.borrow().iter().filter(|e| e.kind == "open_url").map(|e| e.params["url"].clone()).collect();
    let unsafe_count = codes(&view).iter().filter(|c| *c == "unsafe-url").count();
    r.check(
        "URI policy: @OpenUrl reaches the host only with http(s); javascript:, file:, data: and relative URLs are dropped with unsafe-url",
        urls == [json!("https://example.com/ok")] && unsafe_count == 4,
        format!("urls={urls:?} unsafe-url={unsafe_count}"),
    );

    // Markup injection: every text prop is shown as text, never as Pango markup.
    let (view, events) = view_with(win, ViewOptions::default());
    view.set_program(
        r#"root = Col([Title("<b>T1</b>"), Text("<span foreground='red'>T2</span> & [js](javascript:alert(1))"), Caption("<i>T3</i>"), Badge("<u>T4</u>"), Button("<s>T5</s>"), Label("<tt>T6</tt>"), Quote("<big>T7</big>"), Code("<b>T8</b>"), Markdown("<script>alert('T9')</script>\n\n[x](javascript:alert(1)) <img src=x onerror=alert(1)>"), List(["<sub>T10</sub>"]), Link("<b>T11</b>", "javascript:alert(1)")])"#,
    )
    .unwrap();
    pump();
    let labels = find_all::<gtk::Label>(&view.widget());
    let text = labels.iter().map(|l| l.text().to_string()).collect::<Vec<_>>().join("\n");
    let literal = [
        "<b>T1</b>",
        "<span foreground='red'>T2</span>",
        "<i>T3</i>",
        "<u>T4</u>",
        "<s>T5</s>",
        "<tt>T6</tt>",
        "<big>T7</big>",
        "<b>T8</b>",
        "<script>alert('T9')</script>",
        "<sub>T10</sub>",
        "<b>T11</b>",
    ];
    let missing: Vec<&str> = literal.iter().copied().filter(|t| !text.contains(t)).collect();
    let js_links: Vec<String> = labels
        .iter()
        .map(|l| l.label().to_string())
        .filter(|m| m.to_ascii_lowercase().contains("href=\"javascript") || m.contains("href='javascript"))
        .collect();
    let link_buttons = find_all::<gtk::LinkButton>(&view.widget()).len();
    for l in &labels {
        l.emit_by_name::<bool>("activate-link", &[&"javascript:alert(1)"]);
    }
    pump();
    let opened = events.borrow().iter().filter(|e| e.kind == "open_url").count();
    r.check(
        "Markup: tags in every text prop render literally (Title, Text, Caption, Badge, Button, Label, Quote, Code, Markdown, List, Link); no javascript: link exists or opens",
        missing.is_empty() && js_links.is_empty() && link_buttons == 0 && opened == 0,
        format!("missing={missing:?} js_links={js_links:?} link_buttons={link_buttons} opened={opened}"),
    );

    // CSS: model values never become CSS text or arbitrary class names.
    let (view, _) = view_with(win, ViewOptions::default());
    view.set_program(
        r##"root = Col([Text("a", null, "red; } * { background-image: url('https://evil.example/x') } x {"), Title("b", null, "#fff}*{color:red"), Box([Text("c")], null, null, null, "url(file:///etc/passwd)", "0;}*{border:9px solid red"), Icon("x\"; background: url(evil)", null, "red;}"), Svg([Rect(0, 0, 10, 10, "red; stroke: url(#x)")], "0 0 10 10")])"##,
    )
    .unwrap();
    pump();
    let class_ok = regex_free_class_check(&view.widget());
    r.check(
        "CSS: injected color/background/radius strings never become CSS classes or rules (only renderer-generated class names)",
        class_ok.is_empty(),
        format!("bad classes: {class_ok:?}"),
    );
}

/// Classes that are not plain renderer identifiers (`[a-z0-9_-]`).
fn regex_free_class_check(root: &gtk::Widget) -> Vec<String> {
    find_all::<gtk::Widget>(root)
        .iter()
        .flat_map(|w| w.css_classes())
        .map(|c| c.to_string())
        .filter(|c| {
            c.is_empty()
                || !c.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------

fn redaction(r: &mut Report, win: &gtk::Window) {
    let (view, _) = view_with(win, ViewOptions::default());
    let host_key = "host-loaded-key-0123456789";
    openui_gtk::register_secret(host_key);
    view.register_tool("fail", move |_c: ToolCall, resp: ToolResponder| {
        resp.reject(ToolError::new(
            "upstream-auth",
            format!("401 for key sk-proj-AbCdEfGhIjKlMnOpQrStUvWxYz and {host_key}; Authorization: Bearer abcdefghijklmnopqrstuv"),
        ));
    })
    .unwrap();
    view.set_program("root = Text(\"v\" + q.v)\nq = Query(\"fail\", {}, {v: 0})").unwrap();
    pump();
    let diags = view.diagnostics();
    let all = diags.iter().map(|d| d.message.clone()).collect::<Vec<_>>().join("\n");
    let debug = format!("{view:?} {diags:?}");
    let leaked = ["sk-proj-AbCdEfGhIjKlMnOpQrStUvWxYz", host_key, "abcdefghijklmnopqrstuv"]
        .iter()
        .any(|s| all.contains(s) || debug.contains(s));
    r.check(
        "Redaction: provider keys, host-registered secrets and bearer tokens never appear in diagnostics or Debug output",
        !leaked && all.contains(openui_gtk::REDACTED) && diags.iter().any(|d| d.code == "upstream-auth"),
        all,
    );
}

fn isolation(r: &mut Report, win: &gtk::Window) {
    let a = OpenUiView::new(lib(), ViewOptions::default());
    let b = OpenUiView::new(lib(), ViewOptions::default());
    let boxed = gtk::Box::new(gtk::Orientation::Vertical, 0);
    boxed.append(&a.widget());
    boxed.append(&b.widget());
    host(win, boxed.upcast_ref());
    let runs_a = counting_tool(&a, "delete_item", ToolOptions::default().destructive());
    let runs_b = counting_tool(&b, "delete_item", ToolOptions::default().destructive());
    a.set_confirm_handler(|_q: ConfirmRequest, resp: ConfirmResponder| resp.approve());
    a.set_program(DELETE_PROGRAM).unwrap();
    b.set_program(DELETE_PROGRAM).unwrap();
    pump();
    click(&a, "go");
    click(&b, "go");
    a.set_theme(openui_gtk::Theme::Dark).unwrap();
    pump();
    let b_dark = b.widget().css_classes().iter().any(|c| c.contains("dark"));
    let a_dark = a.widget().css_classes().iter().any(|c| c.contains("dark"));
    let a_codes = codes(&a);
    a.reset();
    pump();
    r.check(
        "Isolation: one view's confirm handler, theme, state, diagnostics and reset never reach another view",
        runs_a.get() == 1
            && runs_b.get() == 0
            && has(&b, "tool-confirmation-required")
            && !a_codes.iter().any(|c| c == "tool-confirmation-required")
            && state(&b, "$done") == json!("no")
            && a_dark
            && !b_dark
            && b.widget_for_key("@root").is_some(),
        format!("runs a={} b={} a_dark={a_dark} b_dark={b_dark}", runs_a.get(), runs_b.get()),
    );
    win.set_child(None::<&gtk::Widget>);
}

// ---------------------------------------------------------------------------------------------

/// A tiny deterministic generator (xorshift64*), so the fuzz is reproducible from its seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const FUZZ_SEED: u64 = 0x5eed_0005;
const FUZZ_CASES: usize = 240;

fn fuzz(r: &mut Report, win: &gtk::Window) {
    let base = r#"$q = "a"
root = Card([Title("Fuzz"), Row([Input($q, "Q"), Button("Go", Action([@Run(m), @Set($q, "b")]))]), Table(["a", "b"], [[1, "x"], [2, Badge("y")]]), Chart("bar", [{k: "a", v: 1}], "k", ["v"]), Markdown("**m**"), Svg([Rect(0, 0, 4, 4)], "0 0 4 4"), t])
t = Text("q=" + $q + " " + @Join(@Range(0, 5), ","))
m = Mutation("save", {q: $q})
"#;
    let nasty: [&str; 14] = [
        "\u{0}",
        "\u{202e}",
        "\u{fffd}",
        "\"",
        "'",
        "((((",
        "]]]]",
        "@Each(@Range(0, 9999), \"i\", Text(i))",
        "$",
        "= = =",
        "\n\n",
        "Col([",
        "\u{1F600}\u{0301}",
        "\\",
    ];
    let mut rng = Rng(FUZZ_SEED);
    let mut panics = 0;
    let mut rendered = 0;
    let mut refused = 0;
    let started = std::time::Instant::now();
    for case in 0..FUZZ_CASES {
        let mut text: Vec<char> = base.chars().collect();
        for _ in 0..1 + rng.below(6) {
            let at = rng.below(text.len() + 1);
            match rng.below(4) {
                0 if !text.is_empty() => {
                    let n = rng.below(8).min(text.len() - at.min(text.len()));
                    text.drain(at.min(text.len())..at.min(text.len()) + n);
                }
                1 => {
                    let piece = nasty[rng.below(nasty.len())];
                    for (i, c) in piece.chars().enumerate() {
                        text.insert(at.min(text.len()) + i, c);
                    }
                }
                2 => {
                    let c = char::from_u32(rng.below(0x3000) as u32).unwrap_or('?');
                    text.insert(at.min(text.len()), c);
                }
                _ => {
                    // Duplicate a slice (repeated statements, long strings).
                    let from = rng.below(text.len().max(1));
                    let len = rng.below(40).min(text.len() - from);
                    let dup: Vec<char> = text[from..from + len].to_vec();
                    for (i, c) in dup.into_iter().enumerate() {
                        text.insert(at.min(text.len()) + i, c);
                    }
                }
            }
        }
        let text: String = text.into_iter().collect();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let view = OpenUiView::new(lib(), ViewOptions::default());
            host(win, &view.widget());
            view.register_tool("save", sync_tool(|_| Ok(json!({})))).unwrap();
            // Random chunking, the way a network stream splits text.
            let chars: Vec<char> = text.chars().collect();
            let mut i = 0;
            let mut ok = true;
            while i < chars.len() {
                let n = 1 + rng.below(24);
                let chunk: String = chars[i..(i + n).min(chars.len())].iter().collect();
                if view.push(&chunk).is_err() {
                    ok = false;
                    break;
                }
                i += n;
                if rng.below(4) == 0 {
                    view.flush();
                }
            }
            if ok {
                let _ = view.finish();
            }
            view.flush();
            pump();
            for b in find_all::<gtk::Button>(&view.widget()).into_iter().take(2) {
                b.emit_clicked();
            }
            pump();
            (ok, view.mounted_count())
        }));
        match outcome {
            Ok((true, n)) => rendered += usize::from(n > 0),
            Ok((false, _)) => refused += 1,
            Err(_) => {
                panics += 1;
                println!("fuzz case {case} panicked: {text:?}");
            }
        }
    }
    win.set_child(None::<&gtk::Widget>);
    pump();
    r.check(
        &format!("Fuzz: {FUZZ_CASES} mutated programs (seed {FUZZ_SEED:#x}) with nasty fragments, random chunking and clicks never panic"),
        panics == 0 && rendered > FUZZ_CASES / 2,
        format!("panics={panics} rendered={rendered} refused={refused} took={:?}", started.elapsed()),
    );
}

fn main() {
    init_gtk();
    let mut r = Report::new("gtk-security");
    let window = gtk::Window::builder().title("openui-gtk-security").default_width(640).default_height(720).build();
    window.present();
    pump();
    type Section = fn(&mut Report, &gtk::Window);
    let sections: [(&str, Section); 8] = [
        ("confirm", confirmation),
        ("sessions", sessions),
        ("limits", limits),
        ("images", images),
        ("uri", uri_markup_css),
        ("redaction", redaction),
        ("isolation", isolation),
        ("fuzz", fuzz),
    ];
    let only = std::env::var("OPENUI_SECURITY_ONLY").ok();
    for (name, run) in sections {
        if only.as_deref().is_none_or(|o| o.split(',').any(|x| x == name)) {
            run(&mut r, &window);
        }
    }
    window.set_child(None::<&gtk::Widget>);
    pump();
    window.close();
    r.finish(json!({"fuzz_seed": format!("{FUZZ_SEED:#x}"), "fuzz_cases": FUZZ_CASES}));
}
