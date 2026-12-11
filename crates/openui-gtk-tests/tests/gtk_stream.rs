//! M4 streaming suite with real GTK widgets under Xvfb: the frame scheduler, change analysis
//! in the reconciler, state preservation across partial updates / finish / patch / theme,
//! a 2,000-statement stress case, a GTK-integrated stream fuzz subset and the memory
//! lifecycle (instance counts, not only RSS). Results: `artifacts/test-results/gtk-stream.json`.
//!
//! The 10,000-run stream fuzz is headless (`scripts/fuzz.sh`); the fuzz subset here is the
//! only one that drives real widgets, and is labelled as such.

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use common::*;
use gtk::glib;
use gtk::prelude::*;
use openui_gtk::instrumentation::counters;
use openui_gtk::{
    Library, OpenUiView, RenderNode, RenderStats, Theme, ToolCall, ToolResponder, ViewEvent, ViewOptions,
};
use serde_json::json;

fn lib() -> Library {
    Library::intelligent_ui()
}

/// Render passes of a view, with the time each was reported.
#[derive(Clone, Default)]
struct Renders(Rc<RefCell<Vec<(Instant, RenderStats)>>>);

impl Renders {
    fn attach(view: &OpenUiView) -> Self {
        let r = Self::default();
        let inner = r.0.clone();
        view.on_event(move |ev| {
            if let ViewEvent::Rendered(s) = ev {
                inner.borrow_mut().push((Instant::now(), *s));
            }
        });
        r
    }
    fn len(&self) -> usize {
        self.0.borrow().len()
    }
    fn all(&self) -> Vec<(Instant, RenderStats)> {
        self.0.borrow().clone()
    }
    fn last(&self) -> RenderStats {
        self.0.borrow().last().map(|(_, s)| *s).unwrap_or_default()
    }
}

fn window(title: &str, w: i32, h: i32) -> gtk::Window {
    let win = gtk::Window::builder().title(title).default_width(w).default_height(h).build();
    win.present();
    win
}

fn keys(tree: &RenderNode, out: &mut Vec<String>) {
    out.push(tree.key.as_str().to_string());
    for c in tree.children() {
        keys(c.node, out);
    }
}

/// Key → widget type name for every mounted node of `view`'s tree.
fn widget_types(view: &OpenUiView) -> BTreeMap<String, String> {
    let mut ks = Vec::new();
    if let Some(t) = view.render_tree() {
        keys(&t, &mut ks);
    }
    ks.into_iter()
        .map(|k| {
            let ty = view.widget_for_key(&k).map_or("-".to_string(), |w| w.type_().name().to_string());
            (k, ty)
        })
        .collect()
}

fn weak_widgets(view: &OpenUiView) -> Vec<glib::WeakRef<gtk::Widget>> {
    let mut ks = Vec::new();
    if let Some(t) = view.render_tree() {
        keys(&t, &mut ks);
    }
    ks.iter().filter_map(|k| view.widget_for_key(k)).map(|w| w.downgrade()).collect()
}

fn alive(refs: &[glib::WeakRef<gtk::Widget>]) -> usize {
    refs.iter().filter(|w| w.upgrade().is_some()).count()
}

fn rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("VmRSS:"))
        .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        .unwrap_or(0)
}

/// Deterministic chunking (SplitMix64), 1..=max characters per chunk.
fn chunks(text: &str, seed: u64, max: usize) -> Vec<String> {
    let mut s = seed;
    let mut next = move || {
        s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = s;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let n = 1 + (next() % max as u64) as usize;
        let end = (i + n).min(chars.len());
        out.push(chars[i..end].iter().collect());
        i = end;
    }
    out
}

// ---------------------------------------------------------------------------------------
// Frame scheduler
// ---------------------------------------------------------------------------------------

fn scheduler(r: &mut Report) {
    let win = window("openui-gtk stream scheduler", 480, 400);
    let program = "root = Col([a, b, c])\na = Title(\"Coalescing\", \"md\")\nb = Text(\"one two three four five six seven eight nine ten\")\nc = Badge(\"done\", \"success\")\n";

    // Coalescing: 50 chunks pushed in one main-loop turn → one scheduled render, one apply.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let renders = Renders::attach(&view);
    let mut max_scheduled = 0;
    for c in chunks(program, 7, 4).iter().take(50) {
        view.push(c).unwrap();
        max_scheduled = max_scheduled.max(counters().scheduled_renders);
    }
    r.check(
        "scheduler: at most one scheduled apply while 50 chunks arrive",
        max_scheduled == 1 && view.render_scheduled(),
        format!("max scheduled {max_scheduled}"),
    );
    pump();
    r.check(
        "scheduler: one main-loop turn of chunks gives exactly one render",
        renders.len() == 1,
        format!("renders {}", renders.len()),
    );

    // Pacing: chunks arriving faster than a frame render at most once per frame interval,
    // and the sequence numbers only grow.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let renders = Renders::attach(&view);
    let start = Instant::now();
    let parts = chunks(program, 11, 2);
    for c in &parts {
        view.push(c).unwrap();
        // 2 ms between chunks: ~8 chunks per 16.7 ms frame.
        pump_for(Duration::from_millis(2));
    }
    pump();
    let elapsed = start.elapsed();
    let all = renders.all();
    let gaps: Vec<f64> = all.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f64() * 1e3).collect();
    let min_gap = gaps.iter().copied().fold(f64::INFINITY, f64::min);
    let seqs: Vec<u64> = all.iter().map(|(_, s)| s.sequence).collect();
    let ordered = seqs.windows(2).all(|w| w[0] <= w[1]);
    let max_renders = (elapsed.as_secs_f64() * 1e3 / 16.667).ceil() as usize + 1;
    r.check(
        "scheduler: fast chunks render at most once per 16.7 ms frame",
        all.len() <= max_renders && all.len() < parts.len() && min_gap >= 15.0,
        format!(
            "{} chunks over {:.0} ms → {} renders (bound {max_renders}), min gap {min_gap:.1} ms",
            parts.len(),
            elapsed.as_secs_f64() * 1e3,
            all.len()
        ),
    );
    r.check(
        "scheduler: ordered stream generations (sequence never decreases, last = all chunks)",
        ordered && seqs.last() == Some(&view.stream_sequence()),
        format!("sequences {seqs:?}, stream {}", view.stream_sequence()),
    );
    // The first render after which the root and at least one child are mounted.
    let mut mounted_now: isize = 0;
    let first_useful = all.iter().position(|(_, s)| {
        mounted_now += s.created as isize - s.disposed as isize - s.replaced as isize;
        mounted_now > 1
    });
    r.check(
        "scheduler: the first useful widget does not wait for the stream to end",
        first_useful.is_some_and(|i| i + 1 < all.len()),
        format!("first render creating content: {first_useful:?} of {}", all.len()),
    );

    // Finish flush: finish right after a paced chunk renders the final tree at the next idle.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let renders = Renders::attach(&view);
    view.push(&program[..40]).unwrap();
    pump();
    view.push(&program[40..]).unwrap(); // paced: due one frame after the first render
    view.finish().unwrap(); // not paced: replaces the paced flush with an idle one
    let ctx = glib::MainContext::default();
    while ctx.iteration(false) {}
    let done = view.render_tree().is_some_and(|t| t.children().len() == 3 && !t.partial);
    r.check(
        "scheduler: finish flushes at the next idle (no frame wait) with every chunk",
        done && !view.render_scheduled() && renders.len() == 2,
        format!("complete {done}, scheduled {}, renders {}", view.render_scheduled(), renders.len()),
    );

    // Backpressure: a tiny unparsed budget parses inside push; nothing is lost.
    let view = OpenUiView::new(lib(), ViewOptions::default().with_max_unparsed_bytes(32));
    win.set_child(Some(&view.widget()));
    let mut max_backlog = 0;
    for c in chunks(program, 3, 6) {
        view.push(&c).unwrap();
        max_backlog = max_backlog.max(view.unparsed_bytes());
    }
    view.finish().unwrap();
    pump();
    let batch = OpenUiView::new(lib(), ViewOptions::default());
    batch.set_program(program).unwrap();
    batch.flush();
    r.check(
        "scheduler: backpressure bounds the unparsed backlog and drops no delta",
        max_backlog <= 32 + 6 * 4 && view.render_tree() == batch.render_tree(),
        format!("max backlog {max_backlog} bytes (budget 32 + one chunk)"),
    );

    // Cancellation: chunks accepted before cancel are rendered; later chunks are rejected.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    view.push("root = Col([a])\na = Text(\"kept").unwrap();
    view.cancel();
    let rejected = view.push("\")\n").is_err();
    pump();
    let kept =
        view.render_tree().is_some_and(|t| t.children().first().and_then(|c| c.node.str_prop("text")) == Some("kept"));
    r.check(
        "scheduler: cancel keeps accepted text, rejects later chunks, leaves nothing scheduled",
        kept && rejected && !view.render_scheduled(),
        format!("kept {kept}, rejected {rejected}"),
    );

    // No stale redraw: a render scheduled before reset never shows the old program.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let renders = Renders::attach(&view);
    view.push("root = Col([Text(\"old\")])\n").unwrap();
    let scheduled_before = view.render_scheduled();
    view.reset();
    pump_for(Duration::from_millis(60));
    r.check(
        "scheduler: reset cancels the scheduled render (no stale redraw)",
        scheduled_before && !view.render_scheduled() && renders.len() == 0 && view.render_tree().is_none(),
        format!("renders after reset {}", renders.len()),
    );

    // Byte input: a multibyte character split across push_bytes calls.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let bytes = "root = Text(\"Çay ☕ 😀\")\n".as_bytes();
    for b in bytes.chunks(1) {
        view.push_bytes(b).unwrap();
    }
    view.finish().unwrap();
    pump();
    let text = view.widget_for_key("@root").and_then(|w| find::<gtk::Label>(&w)).map(|l| l.text().to_string());
    r.check(
        "push_bytes: a byte-at-a-time stream shows the exact multibyte text",
        text.as_deref() == Some("Çay ☕ 😀"),
        format!("{text:?}"),
    );
    win.close();
    pump();
}

// ---------------------------------------------------------------------------------------
// Reconciler: change analysis, moves, replacement and cleanup
// ---------------------------------------------------------------------------------------

fn reconcile(r: &mut Report) {
    let win = window("openui-gtk stream reconcile", 480, 500);
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let renders = Renders::attach(&view);
    let two = |second: &str| {
        format!(
            "root = Col([left, right])\nleft = Card([Title(\"Left\", \"md\"), Text(\"a\"), Text(\"b\"), Badge(\"c\")])\nright = Card([Title(\"Right\", \"md\"), Text(\"{second}\")])\n"
        )
    };
    view.set_program(&two("first")).unwrap();
    pump();
    let left = view.widget_for_key("@root/children/@left");
    view.set_program(&two("second")).unwrap();
    pump();
    let s = renders.last();
    r.check(
        "change analysis: an unchanged sibling subtree is skipped as a whole",
        s.skipped >= 5 && s.created == 0 && s.updated == 1 && view.widget_for_key("@root/children/@left") == left,
        format!("{s:?}"),
    );
    view.set_program(&two("second")).unwrap();
    pump();
    let s = renders.last();
    r.check(
        "change analysis: an identical program touches no widget",
        s.skipped == view.mounted_count() && s.updated == 0 && s.created == 0,
        format!("{s:?}, mounted {}", view.mounted_count()),
    );

    // Minimal moves: [a b c d e] → [b c d e a] is one move.
    let list = |order: &[&str]| {
        let mut p = format!("root = Col([{}])\n", order.join(", "));
        for id in ["a", "b", "c", "d", "e"] {
            p.push_str(&format!("{id} = Text(\"{id}\")\n"));
        }
        p
    };
    view.set_program(&list(&["a", "b", "c", "d", "e"])).unwrap();
    pump();
    let before: Vec<_> = ["a", "b", "c", "d", "e"].iter().map(|id| widget_of(&view, id)).collect();
    let m0 = counters().child_moves;
    view.set_program(&list(&["b", "c", "d", "e", "a"])).unwrap();
    pump();
    let moved = counters().child_moves - m0;
    let after: Vec<_> = ["a", "b", "c", "d", "e"].iter().map(|id| widget_of(&view, id)).collect();
    let order: Vec<String> = {
        let root = view.widget_for_key("@root").unwrap();
        let mut v = Vec::new();
        let mut c = root.first_child();
        while let Some(w) = c {
            v.push(find::<gtk::Label>(&w).map(|l| l.text().to_string()).unwrap_or_default());
            c = w.next_sibling();
        }
        v
    };
    r.check(
        "reorder: rotating five children moves exactly one widget and keeps all instances",
        moved == 1 && before == after && order == ["b", "c", "d", "e", "a"],
        format!("moves {moved}, order {order:?}"),
    );
    // From [b c d e a] to [e d c b a]: the longest run already in order has two widgets
    // (e, a), so three move.
    let m0 = counters().child_moves;
    view.set_program(&list(&["e", "d", "c", "b", "a"])).unwrap();
    pump();
    let moved = counters().child_moves - m0;
    r.check(
        "reorder: [b c d e a] → [e d c b a] moves three (n minus the longest ordered run)",
        moved == 3,
        format!("moves {moved}"),
    );

    // Type replacement with cleanup: a running Timer replaced by a Text under the same key.
    let timer_prog = "$s = 30\nroot = Col([t])\nt = Timer($s, \"T\")\n";
    view.set_program(timer_prog).unwrap();
    pump();
    let tw = widget_of(&view, "t").unwrap();
    let toggle = find_all::<gtk::Button>(&tw).into_iter().next().unwrap();
    toggle.emit_clicked();
    pump();
    let running = counters().timer_sources;
    let weak_timer = tw.downgrade();
    drop((tw, toggle));
    view.set_program("$s = 30\nroot = Col([t])\nt = Text(\"replaced\")\n").unwrap();
    pump();
    let new_w = widget_of(&view, "t");
    r.check(
        "type replacement: Timer → Text disposes the Timer, stops its source, never reuses it",
        running == 1
            && counters().timer_sources == 0
            && weak_timer.upgrade().is_none()
            && new_w.as_ref().is_some_and(|w| w.is::<gtk::Label>()),
        format!(
            "timer sources {running} → {}, old widget finalized {}, new {:?}",
            counters().timer_sources,
            weak_timer.upgrade().is_none(),
            new_w.map(|w| w.type_().name())
        ),
    );

    // Key collision: model-written map keys can collide; both render, with a diagnostic.
    view.set_program("root = Col([{\"0.1\": Text(\"first\"), \"0\": {\"1\": Text(\"second\")}}])\n").unwrap();
    pump();
    let diags = view.diagnostics();
    let collision = diags.iter().any(|d| d.code == "renderer-key-collision");
    let mut ks = Vec::new();
    if let Some(t) = view.render_tree() {
        keys(&t, &mut ks);
    }
    let unique = {
        let mut k2 = ks.clone();
        k2.sort();
        k2.dedup();
        k2.len() == ks.len()
    };
    r.check(
        "key collision: duplicate keys are renamed with a renderer-key-collision diagnostic",
        collision && unique && ks.len() == 3 && view.mounted_count() == 3,
        format!("keys {ks:?}, codes {:?}", diags.iter().map(|d| d.code.clone()).collect::<Vec<_>>()),
    );
    win.close();
    pump();
}

// ---------------------------------------------------------------------------------------
// Preservation of user state across partial updates, finish, patch and theme change
// ---------------------------------------------------------------------------------------

const PRESERVE: &str = r#"$q = ""
$choice = "b"
$pick = "y"
root = Col([title, field, choice, pick, list, more])
title = Title("Preservation", "md")
field = Input($q, "Query", "text", "Type")
choice = RadioGroup($choice, ["a", "b", "c"], "Choice")
pick = Select($pick, ["x", "y", "z"], "Pick")
list = Col([i0, i1, i2, i3, i4, i5, i6, i7, i8, i9, i10, i11, i12, i13, i14, i15])
i0 = Card([Text("row 0")])
i1 = Card([Text("row 1")])
i2 = Card([Text("row 2")])
i3 = Card([Text("row 3")])
i4 = Card([Text("row 4")])
i5 = Card([Text("row 5")])
i6 = Card([Text("row 6")])
i7 = Card([Text("row 7")])
i8 = Card([Text("row 8")])
i9 = Card([Text("row 9")])
i10 = Card([Text("row 10")])
i11 = Card([Text("row 11")])
i12 = Card([Text("row 12")])
i13 = Card([Text("row 13")])
i14 = Card([Text("row 14")])
i15 = Card([Text("row 15")])
more = Text("the last statement, streamed slowly")
"#;

fn preservation(r: &mut Report) {
    let win = window("openui-gtk stream preserve", 520, 360);
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let scroller = gtk::ScrolledWindow::builder().child(&view.widget()).vexpand(true).build();
    win.set_child(Some(&scroller));
    // Stream up to the middle of the list, then interact.
    let cut = PRESERVE.find("i8 = ").unwrap();
    for c in chunks(&PRESERVE[..cut], 5, 24) {
        view.push(&c).unwrap();
        pump();
    }
    let entry = widget_of(&view, "field").and_then(|w| find::<gtk::Entry>(&w)).expect("entry while streaming");
    type_into(&entry, "hello world");
    entry.select_region(2, 7);
    pump();
    let radios = find_all::<gtk::CheckButton>(&widget_of(&view, "choice").unwrap());
    radios[2].set_active(true); // user picks "c"
    let dd = find::<gtk::DropDown>(&widget_of(&view, "pick").unwrap()).unwrap();
    dd.set_selected(2); // user picks "z"
    entry.grab_focus();
    entry.select_region(2, 7);
    pump();
    let vadj = scroller.vadjustment();
    pump_until(Duration::from_secs(2), || vadj.upper() > vadj.page_size() + 120.0);
    vadj.set_value(100.0);
    pump();
    let state0 = view.state_snapshot();

    let snapshot = |stage: &str, r: &mut Report| {
        let same_entry = widget_of(&view, "field").and_then(|w| find::<gtk::Entry>(&w)).as_ref() == Some(&entry);
        let focus = gtk::prelude::GtkWindowExt::focus(&win).is_some_and(|f| f.is_ancestor(&entry));
        let sel = entry.selection_bounds();
        let radio_ok = find_all::<gtk::CheckButton>(&widget_of(&view, "choice").unwrap())
            .iter()
            .map(|b| b.is_active())
            .collect::<Vec<_>>()
            == [false, false, true];
        let dd_now = find::<gtk::DropDown>(&widget_of(&view, "pick").unwrap());
        let select_ok = dd_now.as_ref() == Some(&dd) && dd.selected() == 2;
        let scroll = vadj.value();
        r.check(
            &format!("preserve [{stage}]: GtkEntry instance, text, selection and focus"),
            same_entry && entry.text() == "hello world" && sel == Some((2, 7)) && focus,
            format!("same {same_entry}, text {:?}, selection {sel:?}, focus {focus}", entry.text()),
        );
        r.check(
            &format!("preserve [{stage}]: radio and dropdown selections"),
            radio_ok && select_ok,
            format!("radio {radio_ok}, dropdown {select_ok} ({})", dd.selected()),
        );
        r.check(
            &format!("preserve [{stage}]: scroll position"),
            (scroll - 100.0).abs() < 1.0,
            format!("vadjustment {scroll:.1}"),
        );
    };
    // Partial updates: the rest of the program in small chunks (adds rows below, updates the
    // last statement's text many times while it streams).
    for c in chunks(&PRESERVE[cut..], 9, 6) {
        view.push(&c).unwrap();
        pump();
    }
    snapshot("partial updates", r);
    view.finish().unwrap();
    pump();
    snapshot("finish", r);
    view.apply_patch("title = Title(\"Preservation (patched)\", \"md\")\ni3 = Card([Text(\"row 3 patched\")])\n")
        .unwrap();
    pump();
    snapshot("patch", r);
    view.set_theme(Theme::Dark).unwrap();
    pump();
    snapshot("theme change", r);
    let state1 = view.state_snapshot();
    r.check(
        "preserve: user state survives all four stages unchanged",
        state0 == state1
            && state1.get("$q") == Some(&json!("hello world"))
            && state1.get("$choice") == Some(&json!("c")),
        format!("{state1:?}"),
    );

    // Unrelated update vs explicit state change.
    view.apply_patch("$q = \"declared by the model\"\n").unwrap();
    pump();
    let kept = entry.text() == "hello world";
    view.apply_patch("root = Col([title, field, choice, pick, list, more, clear])\nclear = Button(\"Clear\", @Set($q, \"explicit\"))\n").unwrap();
    pump();
    let button = widget_of(&view, "clear").and_then(|w| w.downcast::<gtk::Button>().ok());
    if let Some(b) = &button {
        b.emit_clicked();
    }
    pump();
    r.check(
        "unrelated patch (new default for $q) keeps the user's value; explicit @Set changes it",
        kept && entry.text() == "explicit"
            && widget_of(&view, "field").and_then(|w| find::<gtk::Entry>(&w)) == Some(entry.clone()),
        format!("kept {kept}, after @Set {:?}", entry.text()),
    );
    win.close();
    pump();
}

// Table row selection (M3 `Table`) across partial updates (rows appended while streaming),
// finish, a patch to another row and a theme change.
fn table_selection(r: &mut Report) {
    let win = window("openui-gtk stream table", 520, 420);
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let rows: Vec<String> = (0..12).map(|i| format!("[\"item {i}\", {}]", i * 3)).collect();
    let program = format!(
        "root = Col([title, tbl])\ntitle = Title(\"Rows\", \"md\")\ntbl = Table([\"Name\", \"Qty\"], rows)\nrows = [{}]\n",
        rows.join(", ")
    );
    let cut = program.find("[\"item 4\"").unwrap();
    for c in chunks(&program[..cut], 7, 16) {
        view.push(&c).unwrap();
        pump();
    }
    let table = widget_of(&view, "tbl").expect("table while streaming");
    let selection = openui_gtk::__data_testing::table_view(&table)
        .and_then(|v| v.model())
        .and_downcast::<gtk::SingleSelection>()
        .expect("table selection model");
    selection.set_selected(2); // user selects "item 2"
    pump();
    let picked = selection.selected_item().expect("selected row");
    let check = |stage: &str, r: &mut Report| {
        let same_widget = widget_of(&view, "tbl").as_ref() == Some(&table);
        let now = selection.selected_item();
        let names = openui_gtk::__data_testing::table_column(&table, 0).unwrap_or_default();
        let at = selection.selected() as usize;
        r.check(
            &format!("preserve [{stage}]: Table row selection (same widget, same row object, same row)"),
            same_widget && now.as_ref() == Some(&picked) && names.get(at).map(String::as_str) == Some("item 2"),
            format!("same widget {same_widget}, position {at}, row {:?}, {} rows", names.get(at), names.len()),
        );
    };
    for c in chunks(&program[cut..], 8, 12) {
        view.push(&c).unwrap();
        pump();
    }
    check("partial updates", r);
    view.finish().unwrap();
    pump();
    check("finish", r);
    let patched = program.replace("[\"item 5\", 15]", "[\"item 5\", 99]");
    let rows_stmt = patched.lines().find(|l| l.starts_with("rows = ")).unwrap();
    view.apply_patch(&format!("{rows_stmt}\n")).unwrap();
    pump();
    check("patch", r);
    view.set_theme(Theme::Dark).unwrap();
    pump();
    check("theme change", r);
    win.close();
    pump();
}

// Open popover and dropdown popup across partial updates, finish, patch and theme.
fn popups(r: &mut Report) {
    let win = window("openui-gtk stream popups", 520, 420);
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let program = "$p = \"x\"\nroot = Col([pop, pick, tail])\npop = Popover(\"Details\", [Text(\"inside the popover\")])\npick = Select($p, [\"x\", \"y\", \"z\"], \"Pick\")\ntail = Text(\"streaming text that keeps growing\")\n";
    let cut = program.find("tail = ").unwrap() + 12;
    for c in chunks(&program[..cut], 3, 16) {
        view.push(&c).unwrap();
        pump();
    }
    let button = find::<gtk::MenuButton>(&widget_of(&view, "pop").unwrap()).unwrap();
    button.popup();
    pump_for(Duration::from_millis(100));
    let popover = button.popover().unwrap();
    let check = |stage: &str, r: &mut Report| {
        let same = find::<gtk::MenuButton>(&widget_of(&view, "pop").unwrap()).as_ref() == Some(&button);
        r.check(
            &format!("open popover stays open [{stage}]"),
            same && popover.is_visible(),
            format!("same button {same}, visible {}", popover.is_visible()),
        );
    };
    check("opened while streaming", r);
    for c in chunks(&program[cut..], 4, 3) {
        view.push(&c).unwrap();
        pump();
    }
    check("partial updates", r);
    view.finish().unwrap();
    pump();
    check("finish", r);
    view.apply_patch("tail = Text(\"patched tail\")\n").unwrap();
    pump();
    check("patch", r);
    view.set_theme(Theme::Dark).unwrap();
    pump();
    check("theme change", r);
    popover.popdown();
    pump_for(Duration::from_millis(100));

    // The dropdown's popup (GtkDropDown's own popover).
    let dd = find::<gtk::DropDown>(&widget_of(&view, "pick").unwrap()).unwrap();
    // GtkDropDown's own toggle button opens its popup (as a click does).
    if let Some(t) = find::<gtk::ToggleButton>(dd.upcast_ref()) {
        t.set_active(true);
    }
    pump_for(Duration::from_millis(150));
    let dd_popover = find::<gtk::Popover>(dd.upcast_ref());
    let open0 = dd_popover.as_ref().is_some_and(|p| p.is_visible());
    view.apply_patch("tail = Text(\"patched again\")\n").unwrap();
    pump();
    view.set_theme(Theme::Light).unwrap();
    pump();
    let same = find::<gtk::DropDown>(&widget_of(&view, "pick").unwrap()).as_ref() == Some(&dd);
    let open1 = dd_popover.as_ref().is_some_and(|p| p.is_visible());
    r.check(
        "open dropdown popup stays open across a patch and a theme change",
        open0 && open1 && same,
        format!("open before {open0}, after {open1}, same dropdown {same}"),
    );
    if let Some(p) = dd_popover {
        p.popdown();
    }
    pump_for(Duration::from_millis(100));
    win.close();
    pump();
}

// Slider drag with real X11 pointer events while chunks stream in.
fn slider_drag(r: &mut Report) {
    const TITLE: &str = "openui-gtk stream slider";
    let name = "slider drag (real X11 pointer via xdotool) survives chunks streamed mid-drag";
    let is_x11 = gtk::gdk::Display::default().is_some_and(|d| d.type_().name() == "GdkX11Display");
    if !is_x11 || Command::new("xdotool").arg("version").output().is_err() {
        r.skip(name, "needs an X11 display and xdotool");
        return;
    }
    let win = window(TITLE, 520, 300);
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let program = "$v = 0\nroot = Col([s, tail])\ns = Slider($v, 0, 100, 1, \"Volume\")\ntail = Text(\"streaming while you drag\")\n";
    let cut = program.find("tail = ").unwrap() + 10;
    view.push(&program[..cut]).unwrap();
    pump_for(Duration::from_millis(400));
    let wid = Command::new("xdotool")
        .args(["search", "--name", &format!("^{TITLE}$")])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.lines().next().map(str::to_string));
    let scale = find::<gtk::Scale>(&widget_of(&view, "s").unwrap()).unwrap();
    let (Some(wid), Some(b)) = (wid, scale.compute_bounds(&win)) else {
        r.skip(name, "window or slider bounds not found");
        win.close();
        return;
    };
    let (sx, sy) = win.surface_transform();
    let y = (b.y() + b.height() / 2.0) as f64 + sy;
    let x_at = |f: f32| (b.x() + b.width() * f) as f64 + sx;
    let xdo = |args: &[String]| {
        let Ok(mut child) = Command::new("xdotool").args(args).spawn() else { return false };
        let mut status = None;
        pump_until(Duration::from_secs(10), || {
            status = child.try_wait().ok().flatten();
            status.is_some()
        });
        pump_for(Duration::from_millis(120));
        status.is_some_and(|s| s.success())
    };
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let ok1 =
        xdo(&s(&["mousemove", "--window", &wid, &format!("{:.0}", x_at(0.1)), &format!("{y:.0}"), "mousedown", "1"]));
    xdo(&s(&["mousemove", "--window", &wid, &format!("{:.0}", x_at(0.35)), &format!("{y:.0}")]));
    // Chunks arrive mid-drag.
    for c in chunks(&program[cut..], 2, 4) {
        view.push(&c).unwrap();
        pump();
    }
    let mid_same = find::<gtk::Scale>(&widget_of(&view, "s").unwrap()).as_ref() == Some(&scale);
    xdo(&s(&["mousemove", "--window", &wid, &format!("{:.0}", x_at(0.8)), &format!("{y:.0}")]));
    let ok2 = xdo(&s(&["mouseup", "1"]));
    pump();
    let v = view.state_snapshot().get("$v").and_then(|v| v.as_f64()).unwrap_or(-1.0);
    let same = find::<gtk::Scale>(&widget_of(&view, "s").unwrap()).as_ref() == Some(&scale);
    r.check(
        name,
        ok1 && ok2 && mid_same && same && v > 60.0 && (scale.value() - v).abs() < 1.0,
        format!("drag ended at {v} (scale {:.0}), same widget mid-drag {mid_same}, after {same}", scale.value()),
    );
    view.finish().unwrap();
    pump();
    win.close();
    pump();
}

// Timer state across partial updates, finish, patch and theme change.
fn timer_state(r: &mut Report) {
    let win = window("openui-gtk stream timer", 480, 300);
    let view = OpenUiView::new(lib(), ViewOptions::default());
    win.set_child(Some(&view.widget()));
    let program = "$s = 90\nroot = Col([t, note])\nt = Timer($s, \"Countdown\")\nnote = Text(\"a long note that streams in slowly\")\n";
    let cut = program.find("note = ").unwrap() + 9;
    view.push(&program[..cut]).unwrap();
    pump();
    let tw = widget_of(&view, "t").unwrap();
    let toggle = find_all::<gtk::Button>(&tw).into_iter().next().unwrap();
    let insensitive_while_streaming = !toggle.is_sensitive();
    for c in chunks(&program[cut..], 6, 4) {
        view.push(&c).unwrap();
        pump();
    }
    let same_partial = widget_of(&view, "t").as_ref() == Some(&tw);
    view.finish().unwrap();
    pump();
    toggle.emit_clicked();
    pump();
    let started = counters().timer_sources == 1 && tw.has_css_class("openui-timer-running");
    view.apply_patch("note = Text(\"patched note\")\n").unwrap();
    pump();
    view.set_theme(Theme::HighContrast).unwrap();
    pump();
    pump_for(Duration::from_millis(2300));
    let s = view.state_snapshot().get("$s").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let same = widget_of(&view, "t").as_ref() == Some(&tw);
    r.check(
        "Timer: same widget across partial updates; insensitive while streaming",
        same_partial && insensitive_while_streaming,
        format!("same {same_partial}, insensitive {insensitive_while_streaming}"),
    );
    r.check(
        "Timer: keeps running across finish, patch and theme change (one source, counting down)",
        started && same && counters().timer_sources == 1 && (86.0..=89.0).contains(&s),
        format!("started {started}, same {same}, sources {}, $s {s}", counters().timer_sources),
    );
    view.reset();
    pump();
    r.check("Timer: reset stops its source", counters().timer_sources == 0, format!("{}", counters().timer_sources));
    win.close();
    pump();
}

// ---------------------------------------------------------------------------------------
// 2,000-statement stress: main-thread stall, finish profile, finish == batch
// ---------------------------------------------------------------------------------------

fn big_program(n: usize) -> String {
    let ids: Vec<String> = (1..n).map(|i| format!("s{i}")).collect();
    let mut p = format!("root = Col([{}])\n", ids.join(", "));
    for (i, id) in ids.iter().enumerate() {
        p.push_str(&match i % 4 {
            0 => format!("{id} = Text(\"item {i} with some words\")\n"),
            1 => format!("{id} = Badge(\"badge {i}\", \"info\")\n"),
            2 => format!("{id} = Card([Title(\"card {i}\", \"sm\"), Caption(\"caption {i}\")])\n"),
            _ => format!("{id} = Row([Label(\"label {i}\"), Text(\"value {i}\")])\n"),
        });
    }
    p
}

fn stress(r: &mut Report) -> serde_json::Value {
    let n = 2000;
    let program = big_program(n);
    let win = window("openui-gtk stream stress", 640, 800);
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let scroller = gtk::ScrolledWindow::builder().child(&view.widget()).build();
    win.set_child(Some(&scroller));
    let renders = Renders::attach(&view);
    let t0 = Instant::now();
    // ~4 KB network chunks, a 2 ms gap each (≈ 2 MB/s, a fast model).
    let parts: Vec<&str> = {
        let mut v = Vec::new();
        let mut at = 0;
        while at < program.len() {
            let end = (at + 4096).min(program.len());
            v.push(&program[at..end]);
            at = end;
        }
        v
    };
    for p in &parts {
        view.push(p).unwrap();
        pump_for(Duration::from_millis(2));
    }
    pump();
    let streamed_until = renders.len();
    view.finish().unwrap();
    pump();
    let settle = t0.elapsed();
    let all = renders.all();
    let flush_ms: Vec<f64> = all.iter().map(|(_, s)| (s.parse_us + s.build_us + s.apply_us) as f64 / 1e3).collect();
    let max_stall = flush_ms.iter().copied().fold(0.0, f64::max);
    let fin = renders.last();
    let batch = OpenUiView::new(lib(), ViewOptions::default());
    let t1 = Instant::now();
    batch.set_program(&program).unwrap();
    batch.flush();
    let batch_ms = t1.elapsed().as_secs_f64() * 1e3;
    let same_tree = view.render_tree() == batch.render_tree();
    let same_widgets = widget_types(&view) == widget_types(&batch);
    r.check(
        "stress 2000 statements: finish result equals batch render (tree and widget type per key)",
        same_tree && same_widgets && view.mounted_count() == batch.mounted_count(),
        format!("mounted {} vs {}", view.mounted_count(), batch.mounted_count()),
    );
    r.check(
        "stress 2000 statements: finish reuses the streamed widgets (no full rebuild)",
        fin.created < 10 && fin.disposed == 0,
        format!("finish pass {fin:?}"),
    );
    let report = json!({
        "statements": n,
        "bytes": program.len(),
        "chunks": parts.len(),
        "renders_while_streaming": streamed_until,
        "max_main_thread_flush_ms": max_stall,
        "flush_ms_all": flush_ms,
        "finish": {
            "runtime_finalize_ms": fin.parse_us as f64 / 1e3,
            "tree_build_ms": fin.build_us as f64 / 1e3,
            "gtk_apply_ms": fin.apply_us as f64 / 1e3,
            "created": fin.created, "updated": fin.updated, "reused": fin.reused, "skipped": fin.skipped,
        },
        "total_settle_ms": settle.as_secs_f64() * 1e3,
        "batch_set_program_and_flush_ms": batch_ms,
        "label": "debug build (test profile), Xvfb + Cairo renderer; release numbers are in docs/BENCH.md",
    });
    println!("info: stress {report}");
    r.check(
        "stress 2000 statements: main-thread flush times measured (target 16.7 ms is reported, not asserted)",
        max_stall > 0.0,
        format!(
            "max flush {max_stall:.1} ms over {} renders; finish: finalize {:.1} ms, build {:.1} ms, apply {:.1} ms",
            all.len(),
            fin.parse_us as f64 / 1e3,
            fin.build_us as f64 / 1e3,
            fin.apply_us as f64 / 1e3
        ),
    );
    win.close();
    pump();
    report
}

// ---------------------------------------------------------------------------------------
// GTK-integrated stream fuzz subset
// ---------------------------------------------------------------------------------------

fn corpus() -> Vec<(String, String)> {
    let root = openui_gtk_tests::fixtures::repo_root();
    let mut out = Vec::new();
    let mut files: Vec<_> =
        std::fs::read_dir(root.join("crates/openui-gtk-demo/gallery")).unwrap().flatten().map(|e| e.path()).collect();
    files.sort();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        let mut cur: Option<String> = None;
        let stem = f.file_stem().unwrap().to_string_lossy().to_string();
        for line in text.lines().chain(["--- end"]) {
            if line.starts_with("--- ") {
                if let Some(src) = cur.take() {
                    out.push((format!("gallery/{stem}#{}", out.len()), src));
                }
                cur = Some(String::new());
            } else if let Some(c) = cur.as_mut() {
                c.push_str(line);
                c.push('\n');
            }
        }
    }
    let mut files: Vec<_> = std::fs::read_dir(root.join("tests/fixtures/local/streaming"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "oui"))
        .collect();
    files.sort();
    for f in files {
        out.push((format!("local/{}", f.file_name().unwrap().to_string_lossy()), std::fs::read_to_string(&f).unwrap()));
    }
    out
}

fn gtk_fuzz(r: &mut Report) -> serde_json::Value {
    let win = window("openui-gtk stream fuzz", 520, 500);
    let corpus = corpus();
    let seeds_per = 3u64;
    let (mut runs, mut fails) = (0usize, Vec::new());
    for (id, src) in &corpus {
        for k in 0..seeds_per {
            let seed = 0xF0F0 ^ (runs as u64).wrapping_mul(0x9E37_79B9) ^ k;
            let paced = k % 2 == 0;
            let opts =
                if paced { ViewOptions::default() } else { ViewOptions::default().with_frame_interval(Duration::ZERO) };
            let view = OpenUiView::new(lib(), opts);
            win.set_child(Some(&view.widget()));
            let max = [1, 5, 40][k as usize % 3];
            for (i, c) in chunks(src, seed, max).iter().enumerate() {
                view.push(c).unwrap();
                if (seed >> (i % 60)) & 1 == 1 {
                    pump();
                }
            }
            view.finish().unwrap();
            pump();
            let batch = OpenUiView::new(lib(), ViewOptions::default());
            batch.set_program(src).unwrap();
            batch.flush();
            runs += 1;
            let tree_ok = view.render_tree() == batch.render_tree();
            let widgets_ok = widget_types(&view) == widget_types(&batch);
            if !(tree_ok && widgets_ok && view.mounted_count() == batch.mounted_count()) {
                fails.push(json!({"id": id, "seed": seed, "max_chunk": max, "paced": paced, "tree": tree_ok, "widgets": widgets_ok}));
            }
        }
    }
    r.check(
        &format!("GTK-integrated stream fuzz subset: {runs} seeded runs through real widgets equal batch"),
        fails.is_empty(),
        format!("{} failures: {}", fails.len(), serde_json::to_string(&fails).unwrap()),
    );
    win.close();
    pump();
    json!({"label": "GTK-integrated subset (real OpenUiView + widgets under Xvfb)", "programs": corpus.len(), "runs": runs, "failures": fails})
}

// ---------------------------------------------------------------------------------------
// Memory lifecycle
// ---------------------------------------------------------------------------------------

const LIFECYCLE: &str = r#"$s = 50
$q = ""
root = Card([Title("Lifecycle", "md"), field, timer, rows, status])
field = Input($q, "Search")
timer = Timer($s, "T")
rows = Col([Text("a"), Text("b"), Badge("c")])
status = Text("rows: " + @Count(list.rows) + " " + slow.status)
list = Query("list_rows", {q: $q}, {rows: []}, 5)
slow = Query("never_answers", {}, {status: "waiting"})
"#;

fn lifecycle_view(responders: &Rc<RefCell<Vec<ToolResponder>>>) -> OpenUiView {
    let view = OpenUiView::new(lib(), ViewOptions::default());
    view.register_tool("list_rows", openui_gtk::sync_tool(|_c: &ToolCall| Ok(json!({"rows": [1, 2, 3]})))).unwrap();
    let keep = responders.clone();
    view.register_tool("never_answers", move |_c: ToolCall, resp: ToolResponder| keep.borrow_mut().push(resp)).unwrap();
    view
}

fn start_timer(view: &OpenUiView) {
    if let Some(b) = widget_of(view, "timer").and_then(|w| find_all::<gtk::Button>(&w).into_iter().next()) {
        b.emit_clicked();
    }
}

fn lifecycle(r: &mut Report) -> serde_json::Value {
    let win = window("openui-gtk stream lifecycle", 480, 500);
    pump();
    let base = counters();
    let responders: Rc<RefCell<Vec<ToolResponder>>> = Rc::default();
    let mut weak_all = Vec::new();
    let mut rss = Vec::new();
    let mut peak = (0usize, 0usize, 0usize);
    let cycles = 120;
    // (a) Create, stream, interact, destroy.
    for i in 0..cycles {
        let view = lifecycle_view(&responders);
        win.set_child(Some(&view.widget()));
        for c in chunks(LIFECYCLE, i as u64 + 1, 30) {
            view.push(&c).unwrap();
        }
        view.finish().unwrap();
        pump();
        start_timer(&view);
        pump();
        let c = counters();
        peak = (peak.0.max(c.timer_sources), peak.1.max(c.wake_timers), peak.2.max(view.pending_tool_calls()));
        weak_all.extend(weak_widgets(&view));
        win.set_child(None::<&gtk::Widget>);
        drop(view);
        pump();
        rss.push(rss_kib());
    }
    // Replies after the views are gone are ignored (no panic, no work).
    for resp in responders.borrow_mut().drain(..) {
        resp.resolve(Ok(json!({"status": "late"})));
    }
    pump();
    let after_a = counters();
    let alive_a = alive(&weak_all);
    r.check(
        &format!("lifecycle: {cycles} view create/stream/destroy cycles leave no session, timer, wake-up or render"),
        after_a.live_sessions == base.live_sessions
            && after_a.timer_sources == 0
            && after_a.wake_timers == 0
            && after_a.scheduled_renders == 0
            && peak.0 == 1
            && peak.1 >= 1
            && peak.2 >= 1,
        format!("after {after_a:?}; peak per view (timer sources, wake timers, pending calls) {peak:?}"),
    );
    r.check(
        &format!("lifecycle: every widget mounted in {cycles} views is finalized"),
        alive_a == 0 && !weak_all.is_empty(),
        format!("{alive_a} of {} widgets still alive", weak_all.len()),
    );

    // (b) One view, stream/reset cycles.
    let view = lifecycle_view(&responders);
    win.set_child(Some(&view.widget()));
    let mut weak_b = Vec::new();
    let mut leftovers = Vec::new();
    for i in 0..cycles {
        for c in chunks(LIFECYCLE, 1000 + i as u64, 20) {
            view.push(&c).unwrap();
        }
        view.finish().unwrap();
        pump();
        start_timer(&view);
        pump();
        weak_b.extend(weak_widgets(&view));
        view.reset();
        pump();
        let c = counters();
        if view.mounted_count() != 0 || c.timer_sources != 0 || c.wake_timers != 0 || view.pending_tool_calls() != 0 {
            leftovers.push(json!({"cycle": i, "mounted": view.mounted_count(), "timers": c.timer_sources, "wakes": c.wake_timers, "pending": view.pending_tool_calls()}));
        }
    }
    let alive_b = alive(&weak_b);
    r.check(
        &format!("lifecycle: {cycles} stream/reset cycles on one view leave nothing mounted, ticking or pending"),
        leftovers.is_empty() && alive_b == 0,
        format!("{} cycles with leftovers, {alive_b} of {} widgets alive", leftovers.len(), weak_b.len()),
    );
    win.set_child(None::<&gtk::Widget>);
    drop(view);
    pump();
    let first: f64 = rss[..10].iter().sum::<u64>() as f64 / 10.0;
    let last: f64 = rss[rss.len() - 10..].iter().sum::<u64>() as f64 / 10.0;
    win.close();
    pump();
    json!({
        "cycles": cycles,
        "widgets_tracked": weak_all.len() + weak_b.len(),
        "widgets_alive_after": alive_a + alive_b,
        "counters_after": format!("{:?}", counters()),
        "rss_kib_first10_avg": first,
        "rss_kib_last10_avg": last,
        "rss_growth_kib_per_cycle": (last - first) / (cycles as f64 - 10.0),
        "note": "RSS is reported only as context; the leak checks are the instance counts and weak references",
    })
}

fn main() {
    init_gtk();
    let mut r = Report::new("gtk-stream");
    scheduler(&mut r);
    reconcile(&mut r);
    preservation(&mut r);
    table_selection(&mut r);
    popups(&mut r);
    slider_drag(&mut r);
    timer_state(&mut r);
    let stress = stress(&mut r);
    let fuzz = gtk_fuzz(&mut r);
    let life = lifecycle(&mut r);
    r.finish(json!({
        "display": "Xvfb (headless X11), GSK Cairo renderer",
        "stress_2000": stress,
        "gtk_fuzz_subset": fuzz,
        "memory_lifecycle": life,
    }));
}
