//! M1 gate: layout, text, theme, keyed reconciliation and the spec gallery, on real GTK
//! widgets in a real window (run under `xvfb-run`; see `scripts/test-all.sh`).
//!
//! Every check prints PASS/FAIL (or SKIP with a reason) and the run writes
//! `artifacts/test-results/gtk-layout.json`. Groups:
//! - keys: sibling insertion, reorder, conditional rendering, shared reference, root
//!   replacement, type replacement, stable text updates (instance reuse counts), streaming.
//! - layout: nested layout fixture, responsive resize (Grid columns, Row wrap), justify,
//!   flex/percent/fixed sizes, Spacer, align, Card padding, long text, empty children,
//!   Carousel keys/snap, Popover.
//! - props: every M1 component's declared props change the native widget.
//! - safety: malformed and unknown programs never crash; markup and CSS injection stay text.
//! - theme: scheme switch keeps identity and state, high contrast, system follow vs override,
//!   host isolation, raw colors.
//! - gallery: every example in `crates/openui-gtk-demo/gallery` renders without unknown
//!   components or errors, and together the examples set every declared prop.
//! - registry: a host `StatusPill` component added to the library and the registry, with a
//!   host callback.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{
    ComponentFactory, HostEvent, Library, NodeContext, OpenUiView, PropValue, RenderNode, RenderStats, Theme,
    UpdateOutcome, ViewEvent, ViewOptions,
};
use serde_json::json;

/// The Lucide icon an image shows (name, whether the requested name matched).
fn lucide(w: &gtk::Widget) -> Option<(&'static str, bool)> {
    openui_gtk::__data_testing::icon_info(w)
}

fn pump() {
    // Streamed text renders at the frame cadence (M4 scheduler): also wait until no render
    // is scheduled, at most 2 s.
    let ctx = glib::MainContext::default();
    let start = std::time::Instant::now();
    loop {
        for _ in 0..4 {
            while ctx.iteration(false) {}
        }
        if openui_gtk::instrumentation::counters().scheduled_renders == 0 || start.elapsed().as_secs() >= 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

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

/// A view in its own window, with the last render stats and host events recorded.
struct Harness {
    view: OpenUiView,
    window: gtk::Window,
    stats: Rc<RefCell<Vec<RenderStats>>>,
    events: Rc<RefCell<Vec<HostEvent>>>,
}

impl Harness {
    fn new(width: i32) -> Self {
        Self::with_library(Library::intelligent_ui(), width)
    }

    fn with_library(library: Library, width: i32) -> Self {
        let view = OpenUiView::new(library, ViewOptions::default());
        let stats: Rc<RefCell<Vec<RenderStats>>> = Rc::default();
        let events: Rc<RefCell<Vec<HostEvent>>> = Rc::default();
        let (s, e) = (stats.clone(), events.clone());
        view.on_event(move |ev| match ev {
            ViewEvent::Rendered(st) => s.borrow_mut().push(*st),
            ViewEvent::Host(h) => e.borrow_mut().push(h.clone()),
            _ => {}
        });
        let window = gtk::Window::builder().title("openui-gtk-layout").default_width(width).default_height(500).build();
        window.set_child(Some(&view.widget()));
        window.present();
        pump();
        Self { view, window, stats, events }
    }

    fn set(&self, program: &str) {
        self.view.set_program(program).expect("program accepted");
        pump();
        self.settle();
    }

    /// Waits until layout is done (two frames without a pending resize).
    fn settle(&self) {
        pump_until(Duration::from_millis(400), || {
            !self.view.widget().should_layout() || self.view.widget().width() > 0
        });
        pump_until(Duration::from_millis(60), || false);
    }

    fn resize(&self, width: i32) -> bool {
        self.window.set_default_size(width, 500);
        let ok = pump_until(Duration::from_secs(2), || self.view.widget().width() == width);
        self.settle();
        ok
    }

    fn w(&self, key: &str) -> Option<gtk::Widget> {
        self.view.widget_for_key(key)
    }

    fn last_stats(&self) -> RenderStats {
        self.stats.borrow().last().copied().unwrap_or_default()
    }

    /// `(x, y, width, height)` of a node's widget relative to the view.
    fn rect(&self, key: &str) -> Option<(f32, f32, f32, f32)> {
        let w = self.w(key)?;
        let b = w.compute_bounds(&self.view.widget())?;
        Some((b.x(), b.y(), b.width(), b.height()))
    }

    fn close(self) {
        self.window.destroy();
        pump();
    }
}

fn label_of(w: &gtk::Widget) -> Option<gtk::Label> {
    w.clone().downcast::<gtk::Label>().ok()
}

/// All labels under a widget, depth-first.
fn labels_under(w: &gtk::Widget) -> Vec<gtk::Label> {
    let mut out = Vec::new();
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        out.push(l.clone());
    }
    let mut c = w.first_child();
    while let Some(child) = c {
        out.extend(labels_under(&child));
        c = child.next_sibling();
    }
    out
}

fn texts_under(w: &gtk::Widget) -> Vec<String> {
    labels_under(w).iter().filter(|l| l.is_visible()).map(|l| l.text().to_string()).collect()
}

fn children_of(w: &gtk::Widget) -> Vec<gtk::Widget> {
    let mut out = Vec::new();
    let mut c = w.first_child();
    while let Some(child) = c {
        out.push(child.clone());
        c = child.next_sibling();
    }
    out
}

fn same(a: &Option<gtk::Widget>, b: &Option<gtk::Widget>) -> bool {
    matches!((a, b), (Some(x), Some(y)) if x == y)
}

fn near(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

// ---------------------------------------------------------------------------------------------
// keys

fn keys(r: &mut Report) {
    let h = Harness::new(700);

    // Sibling insertion before and between statement children.
    h.set("root = Col([a, b])\na = Text(\"A\")\nb = Input($q, \"Q\")\n$q = \"\"");
    let (a0, b0) = (h.w("@root/children/@a"), h.w("@root/children/@b"));
    h.set("root = Col([c, a, d, b])\na = Text(\"A\")\nb = Input($q, \"Q\")\nc = Title(\"C\")\nd = Badge(\"D\")\n$q = \"\"");
    let st = h.last_stats();
    let order: Vec<String> = h
        .w("@root")
        .map(|root| children_of(&root).iter().map(|c| c.type_().name().to_string()).collect())
        .unwrap_or_default();
    r.check(
        "keys: sibling insertion keeps both instances and creates only the new ones",
        same(&a0, &h.w("@root/children/@a"))
            && same(&b0, &h.w("@root/children/@b"))
            && st.created == 2
            && st.disposed == 0,
        format!("stats={st:?}, order={order:?}"),
    );

    // Reorder: same instances, new order, nothing created or disposed.
    let before: Vec<Option<gtk::Widget>> =
        ["@a", "@b", "@c", "@d"].iter().map(|k| h.w(&format!("@root/children/{k}"))).collect();
    h.set("root = Col([b, d, a, c])\na = Text(\"A\")\nb = Input($q, \"Q\")\nc = Title(\"C\")\nd = Badge(\"D\")\n$q = \"\"");
    let st = h.last_stats();
    let after: Vec<Option<gtk::Widget>> =
        ["@a", "@b", "@c", "@d"].iter().map(|k| h.w(&format!("@root/children/{k}"))).collect();
    let root_children = h.w("@root").map(|w| children_of(&w)).unwrap_or_default();
    let expected: Vec<gtk::Widget> =
        [&after[1], &after[3], &after[0], &after[2]].iter().filter_map(|w| (*w).clone()).collect();
    r.check(
        "keys: reorder moves the same instances (no create/dispose)",
        before.iter().zip(&after).all(|(x, y)| same(x, y))
            && root_children == expected
            && st.created == 0
            && st.disposed == 0,
        format!("stats={st:?}"),
    );

    // Conditional rendering through state. A child chosen by a ternary has no statement
    // of its own in the evaluated tree, so it gets the positional key (D-004).
    const COND: &str = "@root/children.1";
    h.set(
        "$show = false\nroot = Col([a, $show ? b : null, c, t, f])\na = Text(\"A\")\nb = Text(\"B\")\nc = Text(\"C\")\nt = Button(\"show\", Action([@Set($show, true)]))\nf = Button(\"hide\", Action([@Set($show, false)]))",
    );
    let (a1, c1) = (h.w("@root/children/@a"), h.w("@root/children/@c"));
    let hidden_before = h.w(COND).is_none();
    let click = |h: &Harness, key: &str| {
        if let Some(b) = h.w(key).and_then(|w| w.downcast::<gtk::Button>().ok()) {
            b.emit_clicked();
        }
        pump();
        h.settle();
    };
    click(&h, "@root/children/@t");
    let shown = h.w(COND).is_some();
    let pos_ok = h.w("@root").is_some_and(|root| {
        let kids = children_of(&root);
        kids.len() == 5 && Some(&kids[1]) == h.w(COND).as_ref()
    });
    click(&h, "@root/children/@f");
    let hidden_again = h.w(COND).is_none();
    r.check(
        "keys: conditional child appears in place and goes away; siblings keep identity",
        hidden_before && shown && pos_ok && hidden_again && same(&a1, &h.w("@root/children/@a")) && same(&c1, &h.w("@root/children/@c")),
        format!(
            "hidden_before={hidden_before} shown={shown} in_place={pos_ok} hidden_again={hidden_again} state={:?} diags={:?} keys={:?}",
            h.view.state_snapshot(),
            h.view.diagnostics().iter().map(|d| d.message.clone()).collect::<Vec<_>>(),
            all_keys(&h.view)
        ),
    );

    // Shared reference: one statement used twice gives two distinct widgets.
    h.set("root = Row([t, Divider(), t])\nt = Badge(\"same\")");
    let (t0, t1) = (h.w("@root/children/@t"), h.w("@root/children/@t#1"));
    r.check(
        "keys: a shared reference renders as distinct widgets",
        t0.is_some() && t1.is_some() && !same(&t0, &t1),
        format!("{:?} / {:?}", t0.map(|w| w.type_().name()), t1.map(|w| w.type_().name())),
    );

    // Root replacement: Col → Card keeps the children (moved to the new root).
    h.set("root = Col([a, f])\na = Text(\"A\")\nf = Input($q, \"Q\")\n$q = \"\"");
    let (root0, a0, f0) = (h.w("@root"), h.w("@root/children/@a"), h.w("@root/children/@f"));
    h.set("root = Card([a, f])\na = Text(\"A\")\nf = Input($q, \"Q\")\n$q = \"\"");
    let st = h.last_stats();
    let root1 = h.w("@root");
    let moved = [h.w("@root/children/@a"), h.w("@root/children/@f")]
        .iter()
        .all(|w| w.as_ref().is_some_and(|w| root1.as_ref().is_some_and(|r| w.parent().as_ref() == Some(r))));
    r.check(
        "keys: root replacement creates a new root and re-homes reused children",
        !same(&root0, &root1)
            && root1.as_ref().is_some_and(|w| w.has_css_class("openui-card"))
            && same(&a0, &h.w("@root/children/@a"))
            && same(&f0, &h.w("@root/children/@f"))
            && moved
            && st.replaced == 1,
        format!("stats={st:?}, children attached to new root={moved}"),
    );

    // Type replacement: same statement, another component.
    h.set("root = Col([a, b])\na = Text(\"x\")\nb = Text(\"keep\")");
    let (a0, b0) = (h.w("@root/children/@a"), h.w("@root/children/@b"));
    h.set("root = Col([a, b])\na = Badge(\"x\")\nb = Text(\"keep\")");
    let st = h.last_stats();
    let a1 = h.w("@root/children/@a");
    r.check(
        "keys: type replacement swaps only that widget",
        !same(&a0, &a1)
            && a1.as_ref().is_some_and(|w| w.has_css_class("openui-badge"))
            && same(&b0, &h.w("@root/children/@b"))
            && st.replaced == 1
            && st.created == 1,
        format!("stats={st:?}"),
    );

    // Stable text update: one Text changes, nothing else is touched.
    let program = |n: u32| {
        format!(
            "root = Col([hd, body, card])\nhd = Title(\"Report\", \"lg\")\nbody = Text(\"Rows: {n}\")\ncard = Card([Row([Badge(\"a\"), Badge(\"b\"), Spacer(), Link(\"more\", \"https://example.com\")]), List([\"x\", \"y\"]), Code(\"let x = 1;\", \"rust\")])"
        )
    };
    h.set(&program(1));
    let keys_before: Vec<String> = all_keys(&h.view);
    let widgets_before: Vec<Option<gtk::Widget>> = keys_before.iter().map(|k| h.w(k)).collect();
    h.set(&program(2));
    let st = h.last_stats();
    let widgets_after: Vec<Option<gtk::Widget>> = keys_before.iter().map(|k| h.w(k)).collect();
    let all_same = widgets_before.iter().zip(&widgets_after).all(|(a, b)| same(a, b));
    let text_ok = h.w("@root/children/@body").and_then(|w| label_of(&w)).is_some_and(|l| l.text() == "Rows: 2");
    r.check(
        "keys: stable text update rebuilds nothing (instance reuse counts)",
        all_same
            && text_ok
            && st.created == 0
            && st.disposed == 0
            && st.replaced == 0
            && st.updated == 1
            && st.reused == keys_before.len() - 1,
        format!("nodes={}, stats={st:?}", keys_before.len()),
    );

    // Streaming: a growing paragraph keeps its label instance across chunks.
    let s = Harness::new(600);
    let text = "Streaming text grows chunk by chunk while the label instance stays the same.";
    s.view.push("root = Col([p])\np = Text(\"").unwrap();
    pump();
    let first = s.w("@root/children/@p");
    let mut kept = first.is_some();
    for chunk in text.as_bytes().chunks(7) {
        s.view.push(std::str::from_utf8(chunk).unwrap()).unwrap();
        pump();
        kept &= same(&first, &s.w("@root/children/@p"));
    }
    s.view.push("\")\n").unwrap();
    s.view.finish().unwrap();
    pump();
    let final_text = s.w("@root/children/@p").and_then(|w| label_of(&w)).map(|l| l.text().to_string());
    r.check(
        "keys: streamed text keeps one label instance across chunks",
        kept && same(&first, &s.w("@root/children/@p")) && final_text.as_deref() == Some(text),
        format!("final={final_text:?}"),
    );
    s.close();

    // @Each items: positional keys (documented fallback); an item text update reuses widgets.
    h.set("$n = 1\nroot = Col([List(@Each([\"a\", \"b\", \"c\"], \"x\", ListItem(x + $n)))])");
    let k = all_keys(&h.view);
    let before: Vec<Option<gtk::Widget>> = k.iter().map(|x| h.w(x)).collect();
    h.set("$n = 2\nroot = Col([List(@Each([\"a\", \"b\", \"c\"], \"x\", ListItem(x + $n)))])");
    let st = h.last_stats();
    let after: Vec<Option<gtk::Widget>> = k.iter().map(|x| h.w(x)).collect();
    r.check(
        "keys: @Each items use positional keys and update in place",
        k.iter().filter(|x| x.contains("ListItem") || x.contains(".")).count() >= 3
            && before.iter().zip(&after).all(|(a, b)| same(a, b))
            && st.created == 0,
        format!("keys={k:?}, stats={st:?}"),
    );
    h.close();
}

fn all_keys(view: &OpenUiView) -> Vec<String> {
    fn walk(n: &RenderNode, out: &mut Vec<String>) {
        out.push(n.key.to_string());
        for c in n.children() {
            walk(c.node, out);
        }
    }
    let mut out = Vec::new();
    if let Some(t) = view.render_tree() {
        walk(&t, &mut out);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// layout

fn layout(r: &mut Report) {
    let h = Harness::new(800);

    // Nested layout fixture.
    h.set(
        r#"root = Col([title, row, grid])
title = Title("Nested", "lg")
row = Row([left, mid, right], 4, "start")
left = Box([Text("fixed")], null, null, 2, "surface", "md", true, 150)
mid = Box([Text("This text wraps inside a flex box that takes the free width of the row.")], null, null, 2, null, null, null, null, null, 1)
right = Box([Card([Title("Card", "sm"), Col([Text("deep"), Row([Badge("x"), Badge("y")])])])], null, null, null, null, null, null, 220)
grid = Grid([g1, g2, g3], 3, null, 2)
g1 = Text("one")
g2 = Text("two")
g3 = Text("three")"#,
    );
    let row = h.rect("@root/children/@row");
    let (l, m, rr) = (
        h.rect("@root/children/@row/children/@left"),
        h.rect("@root/children/@row/children/@mid"),
        h.rect("@root/children/@row/children/@right"),
    );
    let nested_ok = match (row, l, m, rr) {
        (Some(row), Some(l), Some(m), Some(rr)) => {
            near(l.2, 150.0, 1.0)
                && near(m.0, l.0 + l.2 + 16.0, 1.0)
                && near(rr.0, m.0 + m.2 + 16.0, 1.0)
                && rr.0 + rr.2 <= row.0 + row.2 + 1.0
                && near(rr.2, 220.0, 1.0)
                && near(m.2, row.2 - 150.0 - 220.0 - 32.0, 1.0)
        }
        _ => false,
    };
    r.check(
        "layout: nested Row/Box/Card fixture: fixed, flex and gaps are exact, nothing overflows",
        nested_ok,
        format!("row={row:?} left={l:?} mid={m:?} right={rr:?}"),
    );
    let cells: Vec<_> =
        ["@g1", "@g2", "@g3"].iter().map(|k| h.rect(&format!("@root/children/@grid/children/{k}"))).collect();
    let grid_ok = cells.iter().all(Option::is_some) && {
        let c: Vec<_> = cells.iter().flatten().collect();
        near(c[0].1, c[1].1, 0.5)
            && near(c[1].1, c[2].1, 0.5)
            && near(c[0].2, c[1].2, 1.0)
            && near(c[1].0, c[0].0 + c[0].2 + 8.0, 1.0)
    };
    r.check("layout: Grid places equal columns with the gap", grid_ok, format!("{cells:?}"));

    // Responsive resize: Grid columns drop as the width shrinks; instances stay.
    h.set(
        "root = Grid([c1, c2, c3, c4], 4, 160, 3)\nc1 = Card([Text(\"1\")])\nc2 = Card([Text(\"2\")])\nc3 = Card([Text(\"3\")])\nc4 = Card([Text(\"4\")])",
    );
    let ids: Vec<Option<gtk::Widget>> = (1..=4).map(|i| h.w(&format!("@root/children/@c{i}"))).collect();
    let rows_at = |h: &Harness| -> usize {
        let ys: BTreeSet<i32> =
            (1..=4).filter_map(|i| h.rect(&format!("@root/children/@c{i}"))).map(|r| r.1.round() as i32).collect();
        ys.len()
    };
    let mut seen = Vec::new();
    let mut resized = true;
    for w in [800, 500, 300, 800] {
        resized &= h.resize(w);
        seen.push((w, rows_at(&h)));
    }
    let same_ids = ids.iter().zip((1..=4).map(|i| h.w(&format!("@root/children/@c{i}")))).all(|(a, b)| same(a, &b));
    r.check(
        "layout: responsive Grid drops columns below minChildWidth (4 → 2 → 1 → 4) without re-creating widgets",
        resized && seen == vec![(800, 1), (500, 2), (300, 4), (800, 1)] && same_ids,
        format!("rows per width={seen:?}, resized={resized}"),
    );

    // KPI cards squeezed by a large font: four cards of a big value and a delta badge in a
    // 4-column Grid. No badge may ellipsize short text and no value may break over two lines;
    // the Grid drops to balanced rows (2 + 2, never 3 + 1) instead.
    let kpi = |i: usize, value: &str, delta: &str| {
        format!(
            "k{i} = Card([Col([Row([Icon(\"dollar-sign\", \"sm\", \"muted\"), Text(\"Revenue\", \"md\", \"muted\", \"medium\")], 2, \"center\"), Title(\"{value}\", \"3xl\"), Row([Badge(\"{delta}\", \"success\", \"trending-up\"), Text(\"vs last year\", \"md\", \"muted\")], 2, \"center\")], 2)], \"outline\", 0, 5)"
        )
    };
    h.set(&format!(
        "root = Grid([k1, k2, k3, k4], 4, 220, 4)\n{}\n{}\n{}\n{}",
        kpi(1, "$14.48M", "+19.5%"),
        kpi(2, "65,377", "+15.5%"),
        kpi(3, "$221.47", "+3.5%"),
        kpi(4, "84,529", "+15.9%")
    ));
    let settings = gtk::Settings::default().unwrap();
    let dpi = settings.gtk_xft_dpi();
    let mut broken = Vec::new();
    let mut shapes = Vec::new();
    for scale in [1.0, 1.25] {
        settings.set_gtk_xft_dpi((96.0 * 1024.0 * scale) as i32);
        for w in [760, 960, 1014] {
            h.resize(w);
            for l in labels_under(&h.view.widget()) {
                let layout = l.layout();
                let badge = l.parent().is_some_and(|p| p.has_css_class("openui-badge"));
                let title = l.has_css_class("openui-title");
                if (badge && layout.is_ellipsized()) || (title && layout.line_count() > 1) {
                    broken.push(format!("{w} px x{scale}: {:?}", l.text().as_str()));
                }
            }
            let ys: Vec<i32> =
                (1..=4).filter_map(|i| h.rect(&format!("@root/children/@k{i}"))).map(|r| r.1.round() as i32).collect();
            let per_row: Vec<usize> =
                ys.iter().collect::<BTreeSet<_>>().iter().map(|y| ys.iter().filter(|v| v == y).count()).collect();
            shapes.push(per_row);
        }
    }
    settings.set_gtk_xft_dpi(dpi);
    h.resize(800);
    r.check(
        "layout: KPI cards under a x1.25 font: badges never ellipsize, values stay on one line, rows stay balanced",
        broken.is_empty() && shapes.iter().all(|s| s.iter().all(|&n| n == s[0])),
        format!("broken={broken:?} cards per row={shapes:?}"),
    );

    // Row wrap at a narrow width.
    h.resize(800);
    h.set("root = Row([b1, b2, b3, b4, b5, b6], 2, \"center\", \"start\", true)\nb1 = Badge(\"alpha\")\nb2 = Badge(\"beta\")\nb3 = Badge(\"gamma\")\nb4 = Badge(\"delta\")\nb5 = Badge(\"epsilon\")\nb6 = Badge(\"zeta\")");
    let lines = |h: &Harness| -> usize {
        (1..=6)
            .filter_map(|i| h.rect(&format!("@root/children/@b{i}")))
            .map(|r| r.1.round() as i32)
            .collect::<BTreeSet<_>>()
            .len()
    };
    let wide = lines(&h);
    h.resize(220);
    let narrow = lines(&h);
    let inside = (1..=6).filter_map(|i| h.rect(&format!("@root/children/@b{i}"))).all(|r| r.0 + r.2 <= 221.0);
    h.resize(800);
    r.check(
        "layout: Row wrap puts items on one line when wide and several when narrow",
        wide == 1 && narrow >= 2 && inside,
        format!("wide={wide} narrow={narrow} inside={inside}"),
    );

    // Justify between, Spacer, align.
    h.set("root = Col([r1, r2, c])\nr1 = Row([a, b, cc], 2, \"center\", \"between\")\na = Badge(\"a\")\nb = Badge(\"b\")\ncc = Badge(\"c\")\nr2 = Row([t, Spacer(), e])\nt = Text(\"left\")\ne = Badge(\"end\")\nc = Col([m], null, \"center\")\nm = Badge(\"middle\")");
    let vw = h.view.widget().width() as f32;
    let (a, c, e, m) = (
        h.rect("@root/children/@r1/children/@a"),
        h.rect("@root/children/@r1/children/@cc"),
        h.rect("@root/children/@r2/children/@e"),
        h.rect("@root/children/@c/children/@m"),
    );
    let ok = a.is_some_and(|a| near(a.0, 0.0, 1.0))
        && c.is_some_and(|c| near(c.0 + c.2, vw, 1.0))
        && e.is_some_and(|e| near(e.0 + e.2, vw, 1.0))
        && m.is_some_and(|m| near(m.0 + m.2 / 2.0, vw / 2.0, 1.5));
    r.check(
        "layout: justify between, Spacer and align center place items exactly",
        ok,
        format!("width={vw} a={a:?} c={c:?} end={e:?} middle={m:?}"),
    );

    // Percent width and Card padding (24px, nested 18px since the 0.2 design system; explicit).
    h.set("root = Col([row, outer, padded])\nrow = Row([half, Box([Text(\"rest\")], null, null, null, null, null, null, null, null, 1)], 0)\nhalf = Box([Text(\"50%\")], null, null, null, null, null, null, \"50%\")\nouter = Card([inner])\ninner = Card([t])\nt = Text(\"in\")\npadded = Card([p], null, null, 2)\np = Text(\"p\")");
    let half = h.rect("@root/children/@row/children/@half");
    let outer = h.rect("@root/children/@outer");
    let inner = h.rect("@root/children/@outer/children/@inner");
    let t = h.rect("@root/children/@outer/children/@inner/children/@t");
    let padded = h.rect("@root/children/@padded");
    let p = h.rect("@root/children/@padded/children/@p");
    let ok = half.is_some_and(|x| near(x.2, vw / 2.0, 1.5))
        && matches!((outer, inner), (Some(o), Some(i)) if near(i.0 - o.0, 25.0, 1.0))
        && matches!((inner, t), (Some(i), Some(t)) if near(t.0 - i.0, 19.0, 1.0))
        && matches!((padded, p), (Some(o), Some(i)) if near(i.0 - o.0, 9.0, 1.0));
    r.check(
        "layout: percent width; Card padding 24px, 18px nested, explicit 8px (+1px border)",
        ok,
        format!("half={half:?} outer={outer:?} inner={inner:?} text={t:?} padded={padded:?} p={p:?}"),
    );

    // Long text wraps in a narrow row; empty children take no space.
    h.resize(320);
    h.set("root = Col([Col([]), row])\nrow = Row([Icon(\"info\"), long])\nlong = Text(\"A long paragraph in a narrow window must wrap onto several lines instead of widening the row past the window edge.\")");
    let long = h.rect("@root/children/@row/children/@long");
    let ok =
        long.is_some_and(|l| l.0 + l.2 <= 321.0 && l.3 > 40.0) && h.rect("@root/children.0").is_some_and(|e| e.3 < 1.0);
    r.check(
        "layout: long text wraps inside a narrow row; an empty Col takes no height",
        ok,
        format!("long={long:?} empty={:?}", h.rect("@root/children.0")),
    );
    h.resize(800);

    // Carousel: item width, focusable frames, arrow keys, buttons and snapping.
    h.set("root = Carousel([i1, i2, i3, i4, i5, i6], 200, 2)\ni1 = Card([Text(\"1\")])\ni2 = Card([Text(\"2\")])\ni3 = Card([Text(\"3\")])\ni4 = Card([Text(\"4\")])\ni5 = Card([Text(\"5\")])\ni6 = Card([Text(\"6\")])");
    let car = h.w("@root");
    let scroller = car.as_ref().and_then(|c| c.first_child()).and_then(|s| s.downcast::<gtk::ScrolledWindow>().ok());
    let frames: Vec<gtk::Widget> =
        (1..=6).filter_map(|i| h.w(&format!("@root/children/@i{i}")).and_then(|w| w.parent())).collect();
    let widths_ok = frames.len() == 6 && frames.iter().all(|f| f.width() == 200 && f.is_focusable());
    let adj = scroller.as_ref().map(|s| s.hadjustment());
    let mut keys_ok = false;
    let mut snap_ok = false;
    let mut nav_ok = false;
    if let (Some(adj), Some(car)) = (adj.clone(), car.clone()) {
        frames[0].grab_focus();
        pump();
        // Real key events through the window's key controllers.
        let send = |key: gtk::gdk::Key| {
            if let Some(ctl) = car
                .observe_controllers()
                .into_iter()
                .filter_map(|c| c.ok())
                .find_map(|c| c.downcast::<gtk::EventControllerKey>().ok())
            {
                let _ = ctl.emit_by_name::<bool>(
                    "key-pressed",
                    &[&glib::translate::IntoGlib::into_glib(key), &0u32, &gtk::gdk::ModifierType::empty()],
                );
            }
        };
        send(gtk::gdk::Key::Right);
        send(gtk::gdk::Key::Right);
        let focused_third = frames[2].has_focus();
        pump_until(Duration::from_millis(800), || near(adj.value() as f32, 416.0, 1.0));
        pump_until(Duration::from_millis(300), || false);
        keys_ok = focused_third && near(adj.value() as f32, 416.0, 0.5);
        // A manual scroll that stops between items snaps to the nearest item start.
        adj.set_value(300.0);
        pump_until(Duration::from_millis(1500), || near(adj.value() as f32, 208.0, 1.0));
        snap_ok = near(adj.value() as f32, 208.0, 1.0);
        let next = children_of(&car)
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Button>().ok())
            .find(|b| b.tooltip_text().as_deref() == Some("Next"));
        if let Some(next) = next {
            next.emit_clicked();
            nav_ok = pump_until(Duration::from_millis(1000), || near(adj.value() as f32, 416.0, 1.0));
        }
        send(gtk::gdk::Key::Home);
    }
    r.check(
        "layout: Carousel frames are itemWidth wide and focusable",
        widths_ok,
        format!("frames={} widths={:?}", frames.len(), frames.iter().map(|f| f.width()).collect::<Vec<_>>()),
    );
    r.check(
        "layout: Carousel arrow keys move focus and scroll to the item",
        keys_ok,
        format!("value={:?}", adj.as_ref().map(|a| a.value())),
    );
    r.check(
        "layout: Carousel snaps a stopped scroll to the nearest item",
        snap_ok,
        format!("value={:?}", adj.as_ref().map(|a| a.value())),
    );
    r.check("layout: Carousel Next button scrolls one item", nav_ok, "");

    // Popover: trigger and content slots, opening shows the content.
    h.set("root = Row([Text(\"Rate\"), pop])\npop = Popover([Icon(\"info\", \"sm\")], [Title(\"How\", \"sm\"), body])\nbody = Text(\"Compounded monthly.\")");
    let pop = h.w("@root/children/@pop").and_then(|w| w.downcast::<gtk::MenuButton>().ok());
    let mut ok = false;
    if let Some(pop) = &pop {
        pop.popup();
        let popover = pop.popover();
        ok = pump_until(Duration::from_secs(1), || popover.as_ref().is_some_and(|p| p.is_visible()))
            && h.w("@root/children/@pop/content/@body")
                .is_some_and(|b| popover.as_ref().is_some_and(|p| b.is_ancestor(p)))
            && h.w("@root/children/@pop/trigger.0")
                .is_some_and(|i| i.is_ancestor(pop) && !i.can_target() || i.parent().is_some_and(|p| !p.can_target()));
        pop.popdown();
        pump();
    }
    r.check("layout: Popover mounts trigger and content slots and opens its panel", ok, "");
    h.close();
}

// ---------------------------------------------------------------------------------------------
// props

fn props(r: &mut Report) {
    let h = Harness::new(700);

    // Title
    h.set("root = Col([a, b])\na = Title(\"<b>x</b> & y\", \"2xl\", \"success\")\nb = Title(\"plain\")");
    let a = h.w("@root/children/@a").and_then(|w| label_of(&w));
    let b = h.w("@root/children/@b").and_then(|w| label_of(&w));
    r.check(
        "props Title: text escaped, size class, heading role, color token, default md",
        a.as_ref().is_some_and(|l| {
            l.text() == "<b>x</b> & y"
                && l.has_css_class("openui-size-2xl")
                && l.has_css_class("openui-fg-success")
                && l.accessible_role() == gtk::AccessibleRole::Heading
        }) && b.as_ref().is_some_and(|l| l.has_css_class("openui-size-md")),
        format!("{:?}", a.map(|l| (l.text(), l.css_classes()))),
    );

    // Text (all props)
    h.set("root = Col([t1, t2, t3])\nt1 = Text(\"**b** *i* `c` <tag> [l](https://e.com)\", \"lg\", \"muted\", \"semibold\", true, true, true, 2)\nt2 = Text(\"plain\")\nt3 = Text(\"raw\", null, \"#ff0000\")");
    let t1 = h.w("@root/children/@t1").and_then(|w| label_of(&w));
    let ok = t1.as_ref().is_some_and(|l| {
        let m = l.label().to_string();
        m.contains("<b>b</b>")
            && m.contains("<i>i</i>")
            && m.contains("&lt;tag&gt;")
            && m.contains("<a href=\"https://e.com\">")
            && l.text().contains("<tag>")
            && [
                "openui-size-lg",
                "openui-fg-muted",
                "openui-weight-semibold",
                "openui-italic",
                "openui-strike",
                "openui-tnum",
            ]
            .iter()
            .all(|c| l.has_css_class(c))
            && l.lines() == 2
            && l.ellipsize() == gtk::pango::EllipsizeMode::End
            && l.is_selectable()
            && l.is_focusable()
    });
    let t2 = h.w("@root/children/@t2").and_then(|w| label_of(&w));
    let t3 = h.w("@root/children/@t3").and_then(|w| label_of(&w));
    let red = t3.as_ref().map(|l| l.color());
    r.check(
        "props Text: inline Markdown, escaping, size/color/weight/italic/lineThrough/tabularNums/maxLines",
        ok && t2.is_some_and(|l| l.has_css_class("openui-size-default") && !l.is_focusable())
            && red.is_some_and(|c| c.red() > 0.95 && c.green() < 0.05 && c.blue() < 0.05),
        format!("t1={:?} red={red:?} t3={:?}", t1.map(|l| (l.label(), l.css_classes())), t3.map(|l| l.css_classes())),
    );

    // Text link → host open_url; unsafe link is not a link.
    h.events.borrow_mut().clear();
    if let Some(l) = h.w("@root/children/@t1").and_then(|w| label_of(&w)) {
        let _ = l.emit_by_name::<bool>("activate-link", &[&"https://e.com"]);
        let _ = l.emit_by_name::<bool>("activate-link", &[&"javascript:alert(1)"]);
    }
    pump();
    let ev: Vec<(String, serde_json::Value)> =
        h.events.borrow().iter().map(|e| (e.kind.clone(), e.params.clone())).collect();
    r.check(
        "props Text: link activation becomes one open_url host event; javascript: is refused",
        ev == vec![("open_url".to_string(), json!({"url": "https://e.com"}))],
        format!("{ev:?}"),
    );

    // Text with inline components.
    h.set("root = Text([Icon(\"clock\", \"sm\"), \" 25 min · \", Badge(\"Easy\", \"success\")])");
    let root = h.w("@root");
    let ok = root.as_ref().is_some_and(|w| {
        let kids = children_of(w);
        kids.len() == 3
            && kids[0].is::<gtk::Image>()
            && kids[1].is::<gtk::Label>()
            && kids[2].has_css_class("openui-badge")
            && w.has_css_class("openui-text")
    });
    r.check(
        "props Text: a list with components renders labels and the components' own widgets in order",
        ok,
        format!("{:?}", root.map(|w| children_of(&w).iter().map(|c| c.type_().name().to_string()).collect::<Vec<_>>())),
    );

    // Caption, Label
    h.set("root = Col([c, l])\nc = Caption(\"small & <b>\", \"danger\")\nl = Label(\"Field <x>\")");
    let c = h.w("@root/children/@c").and_then(|w| label_of(&w));
    let l = h.w("@root/children/@l").and_then(|w| label_of(&w));
    r.check(
        "props Caption/Label: plain text, caption color, label class",
        c.is_some_and(|c| {
            c.text() == "small & <b>" && c.has_css_class("openui-caption") && c.has_css_class("openui-fg-danger")
        }) && l.is_some_and(|l| l.text() == "Field <x>" && l.has_css_class("openui-label")),
        "",
    );

    // Badge
    h.set("root = Row([a, b])\na = Badge(\"Live\", \"success\", \"wifi\")\nb = Badge(\"Plain\")");
    let a = h.w("@root/children/@a");
    let b = h.w("@root/children/@b");
    let icon_of = |w: &gtk::Widget| w.first_child().and_downcast::<gtk::Image>();
    r.check(
        "props Badge: text, tone class, icon shown only when named",
        a.as_ref().is_some_and(|w| {
            w.has_css_class("openui-tone-success")
                && icon_of(w).is_some_and(|i| i.is_visible() && lucide(i.upcast_ref()) == Some(("wifi", true)))
                && texts_under(w) == ["Live"]
        }) && b
            .as_ref()
            .is_some_and(|w| w.has_css_class("openui-tone-neutral") && icon_of(w).is_some_and(|i| !i.is_visible())),
        "",
    );

    // Link
    h.events.borrow_mut().clear();
    h.set("root = Col([a, b, c])\na = Link(\"Docs\", \"https://docs.example.com/x\")\nb = Link(\"\", \"https://github.com/o/r\")\nc = Link(\"bad\", \"javascript:alert(1)\")");
    let a = h.w("@root/children/@a").and_then(|w| w.downcast::<gtk::LinkButton>().ok());
    let b = h.w("@root/children/@b");
    let c = h.w("@root/children/@c");
    if let Some(a) = &a {
        a.emit_clicked();
    }
    pump();
    let ev: Vec<(String, serde_json::Value)> =
        h.events.borrow().iter().map(|e| (e.kind.clone(), e.params.clone())).collect();
    r.check(
        "props Link: GtkLinkButton, click → open_url host event (nothing opened), host name fallback, unsafe URL is plain text",
        a.is_some_and(|a| a.uri() == "https://docs.example.com/x")
            && ev == vec![("open_url".to_string(), json!({"url": "https://docs.example.com/x"}))]
            && b.as_ref().is_some_and(|b| texts_under(b).iter().any(|t| t.starts_with("github.com")))
            && c.as_ref().is_some_and(|c| c.is::<gtk::Label>()),
        format!("{ev:?}"),
    );

    // Quote
    h.set("root = Col([a, b])\na = Quote(\"**Bold** quote\", \"Ada\")\nb = Quote(\"No cite\")");
    let a = h.w("@root/children/@a");
    let b = h.w("@root/children/@b");
    r.check(
        "props Quote: inline Markdown text and a cite line only when given",
        a.as_ref().is_some_and(|w| texts_under(w) == ["Bold quote", "\u{2014} Ada"] && w.has_css_class("openui-quote"))
            && b.as_ref().is_some_and(|w| texts_under(w) == ["No cite"]),
        format!("{:?}", a.map(|w| texts_under(&w))),
    );

    // Code: copy writes the clipboard on click only.
    h.set("root = Code(\"let x = <1>;\", \"rust\")");
    let code = h.w("@root");
    let mut copied = None;
    let mut label_after = None;
    let texts = code.as_ref().map(texts_under).unwrap_or_default();
    if let Some(code) = &code {
        let btn = labels_under(code).iter().find_map(|l| l.parent().and_then(|p| p.downcast::<gtk::Button>().ok()));
        if let Some(btn) = btn {
            btn.emit_clicked();
            pump();
            label_after = btn.label().map(|s| s.to_string());
            let got: Rc<RefCell<Option<String>>> = Rc::default();
            let g = got.clone();
            btn.clipboard().read_text_async(gtk::gio::Cancellable::NONE, move |res| {
                *g.borrow_mut() = res.ok().flatten().map(|s| s.to_string());
            });
            pump_until(Duration::from_secs(1), || got.borrow().is_some());
            copied = got.borrow().clone();
        }
    }
    r.check(
        "props Code: language header, literal code, Copy writes the code to the clipboard on click",
        texts.contains(&"rust".to_string())
            && texts.contains(&"let x = <1>;".to_string())
            && copied.as_deref() == Some("let x = <1>;")
            && label_after.as_deref() == Some("Copied"),
        format!("texts={texts:?} clipboard={copied:?} label={label_after:?}"),
    );

    // List / ListItem
    h.set("root = Col([l1, l2, l3, l4])\nl1 = List([\"a\", \"b\"])\nl2 = List([\"a\", \"b\", \"c\"], \"number\")\nl3 = List([\"a\"], \"none\")\nl4 = List([ListItem(\"T\", \"D\", \"09:00\", [Badge(\"x\")]), ListItem(\"U\")], \"bullet\", true)");
    let markers = |key: &str| -> Vec<String> {
        h.w(key)
            .map(|w| {
                labels_under(&w)
                    .iter()
                    .filter(|l| {
                        l.is_visible()
                            && l.parent().is_some_and(|p| p.is_visible() && p.has_css_class("openui-list-marker"))
                    })
                    .map(|l| l.text().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    let (m1, m2, m3, m4) = (
        markers("@root/children/@l1"),
        markers("@root/children/@l2"),
        markers("@root/children/@l3"),
        markers("@root/children/@l4"),
    );
    let item = h.w("@root/children/@l4/items.0");
    let line_visible = item.as_ref().is_some_and(|w| {
        let mut found = false;
        let mut stack = vec![w.clone()];
        while let Some(x) = stack.pop() {
            if x.has_css_class("openui-list-line") && x.is_visible() {
                found = true;
            }
            stack.extend(children_of(&x));
        }
        found
    });
    r.check(
        "props List/ListItem: bullet, number, none, custom marker, timeline line, description and children",
        m1 == ["\u{2022}", "\u{2022}"]
            && m2 == ["1.", "2.", "3."]
            && m3.is_empty()
            && m4 == ["09:00", "\u{25CF}"]
            && line_visible
            && item
                .as_ref()
                .is_some_and(|w| texts_under(w).iter().any(|t| t == "D") && texts_under(w).iter().any(|t| t == "x")),
        format!("bullet={m1:?} number={m2:?} none={m3:?} timeline={m4:?} line={line_visible}"),
    );
    h.set("root = ListItem(\"Alone\", null, \"Z\")");
    r.check(
        "props ListItem: on its own shows no marker",
        h.w("@root").is_some_and(|w| texts_under(&w) == ["Alone"]),
        format!("{:?}", h.w("@root").map(|w| texts_under(&w))),
    );

    // Icon, Divider, Spacer
    h.set("root = Row([i, u, Divider(), Spacer()])\ni = Icon(\"map-pin\", \"xl\", \"danger\")\nu = Icon(\"nope\")");
    let i = h.w("@root/children/@i").and_then(|w| w.downcast::<gtk::Image>().ok());
    let u = h.w("@root/children/@u").and_then(|w| w.downcast::<gtk::Image>().ok());
    r.check(
        "props Icon/Divider/Spacer: Lucide icon, size, color; fallback glyph; native separator; spacer class",
        i.is_some_and(|i| {
            lucide(i.upcast_ref()) == Some(("map-pin", true))
                && i.pixel_size() == 32
                && i.has_css_class("openui-fg-danger")
        }) && u.is_some_and(|u| lucide(u.upcast_ref()) == Some(("circle-dot", false)))
            && h.w("@root/children.2").is_some_and(|d| d.is::<gtk::Separator>())
            && h.w("@root/children.3").is_some_and(|s| s.has_css_class("openui-spacer")),
        "",
    );

    // Box / Card / Grid / Row / Col props reflected in classes and layout modes.
    h.set("root = Col([bx, cd])\nbx = Box([Text(\"x\")], \"row\", 2, 3, \"warning\", \"full\", true, 100, 40, null, \"end\", \"center\", true)\ncd = Card([Text(\"y\")], \"soft\", 1, 2)");
    let bx = h.w("@root/children/@bx");
    let cd = h.w("@root/children/@cd");
    r.check(
        "props Box/Card: background, radius (clips), border, size, variant classes",
        bx.as_ref().is_some_and(|b| {
            b.has_css_class("openui-bg-warning")
                && b.has_css_class("openui-radius-full")
                && b.has_css_class("openui-bordered")
                && b.overflow() == gtk::Overflow::Hidden
                && b.width_request() == 100
                && b.height_request() == 40
        }) && cd.as_ref().is_some_and(|c| c.has_css_class("openui-variant-soft")),
        "",
    );

    // Prop update in place: changing a Box's background keeps the instance.
    let bx0 = h.w("@root/children/@bx");
    h.set("root = Col([bx, cd])\nbx = Box([Text(\"x\")], \"row\", 2, 3, \"#336699\", 4, false)\ncd = Card([Text(\"y\")], \"outline\")");
    let bx1 = h.w("@root/children/@bx");
    r.check(
        "props: changing layout props updates the same instance (raw color and px radius classes)",
        same(&bx0, &bx1)
            && bx1.as_ref().is_some_and(|b| {
                !b.has_css_class("openui-bg-warning")
                    && b.css_classes().iter().any(|c| c.starts_with("openui-raw-bg-336699"))
                    && b.has_css_class("openui-on-dark")
                    && b.has_css_class("openui-raw-radius-4")
                    && !b.has_css_class("openui-bordered")
            })
            && h.w("@root/children/@cd").is_some_and(|c| c.has_css_class("openui-variant-outline")),
        format!("{:?}", bx1.map(|b| b.css_classes())),
    );
    h.close();
}

// ---------------------------------------------------------------------------------------------
// safety

fn safety(r: &mut Report) {
    let h = Harness::new(600);
    let programs = [
        "root = Col([Text(\"ok\"), Hologram(\"x\")])",
        "root = HtmlView(\"<script>alert(1)</script>\")",
        "root = Col([Text(",
        "root = Row(\"not a list\")",
        "root = Grid([Text(\"a\")], \"many\", -5, 1e9)",
        "root = Box([Text(\"x\")], \"diagonal\", -3, null, \"url(http://evil)\", \"huge\", \"yes\", \"-1px\", \"calc(1px)\", -2)",
        "root = Carousel([], -100, null)",
        "root = List([null, 1, true, ListItem(null)], \"roman\", \"no\")",
        "root = Text([[[\"deep\"]], null, 3])",
        "root = Popover(null, null)",
        ")))(((\n\u{0}\u{1}\n= = =",
        "root = Col([a])\na = Col([a])",
        "",
    ];
    let mut crashes = Vec::new();
    for p in programs {
        h.view.reset();
        if h.view.set_program(p).is_err() {
            crashes.push(format!("rejected: {p:?}"));
        }
        pump();
        h.settle();
    }
    r.check(
        "safety: malformed, unknown and wrong-typed programs render without a crash",
        crashes.is_empty(),
        format!("{crashes:?}"),
    );

    h.view.reset();
    h.set("root = Col([HtmlView(\"<p>x</p>\"), Text(\"after\")])");
    let diag = h
        .view
        .diagnostics()
        .iter()
        .any(|d| d.code == "renderer-unknown-component" && d.component.as_deref() == Some("HtmlView"));
    let fallback = h
        .w("@root/children.0")
        .is_some_and(|w| w.has_css_class("openui-unknown") && texts_under(&w).iter().any(|t| t.contains("HtmlView")));
    r.check(
        "safety: a spec component without a native widget falls back visibly with a diagnostic",
        diag && fallback,
        "",
    );

    h.set("root = Col([a, b])\na = Text(\"x\", null, \"red; background-image: url(http://evil/x.png)\")\nb = Box([Text(\"y\")], null, null, null, \"red}* {color: blue\")");
    let a = h.w("@root/children/@a");
    let b = h.w("@root/children/@b");
    let injected = |w: &Option<gtk::Widget>| {
        w.as_ref().is_some_and(|w| {
            w.css_classes()
                .iter()
                .any(|c| c.starts_with("openui-raw") || c.starts_with("openui-fg-") || c.starts_with("openui-bg-"))
        })
    };
    r.check(
        "safety: CSS-like color props are rejected (no class, no stylesheet text)",
        !injected(&a) && !injected(&b),
        format!("{:?} {:?}", a.map(|w| w.css_classes()), b.map(|w| w.css_classes())),
    );
    h.close();
}

// ---------------------------------------------------------------------------------------------
// theme

fn theme(r: &mut Report) {
    // Host isolation: a host label outside the view, even with SDK class names, is untouched.
    let host_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let host_label = gtk::Label::new(Some("host"));
    host_label.add_css_class("openui-title");
    host_label.add_css_class("openui-fg-danger");
    let host_card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    host_card.add_css_class("openui-card");
    host_card.append(&gtk::Label::new(Some("host card")));
    host_box.append(&host_label);
    host_box.append(&host_card);
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    host_box.append(&view.widget());
    let window = gtk::Window::builder()
        .title("openui-gtk-theme")
        .default_width(600)
        .default_height(400)
        .child(&host_box)
        .build();
    window.present();
    view.set_program("$q = \"typed\"\nroot = Col([t, f, c])\nt = Text(\"view text\", null, \"danger\")\nf = Input($q, \"Q\")\nc = Card([Text(\"in card\")])").unwrap();
    pump();
    let host_color_before = host_label.color();
    let _ = view.set_theme(Theme::Light);
    pump();
    let ids: Vec<Option<gtk::Widget>> = ["@root", "@root/children/@t", "@root/children/@f", "@root/children/@c"]
        .iter()
        .map(|k| view.widget_for_key(k))
        .collect();
    // The Input field frame (M2) holds the entry between its header and its error line.
    let entry = view
        .widget_for_key("@root/children/@f")
        .and_then(|w| children_of(&w).into_iter().find_map(|c| c.downcast::<gtk::Entry>().ok()));
    if let Some(e) = &entry {
        e.set_text("edited");
        e.grab_focus();
        e.set_position(3);
    }
    pump();
    let view_text = view.widget_for_key("@root/children/@t").unwrap();
    let light_color = view_text.color();
    let mut states = Vec::new();
    for t in [Theme::Dark, Theme::HighContrast, Theme::Light] {
        let res = view.set_theme(t);
        pump();
        states.push((
            t,
            res.is_ok(),
            view.widget()
                .css_classes()
                .iter()
                .filter(|c| c.starts_with("openui-scheme-"))
                .map(|c| c.to_string())
                .collect::<Vec<_>>(),
            view_text.color(),
        ));
    }
    let ids_after: Vec<Option<gtk::Widget>> = ["@root", "@root/children/@t", "@root/children/@f", "@root/children/@c"]
        .iter()
        .map(|k| view.widget_for_key(k))
        .collect();
    let kept = ids.iter().zip(&ids_after).all(|(a, b)| same(a, b))
        && entry.as_ref().is_some_and(|e| e.text() == "edited" && e.position() == 3)
        && view.state_snapshot().get("$q") == Some(&json!("edited"));
    r.check(
        "theme: Light/Dark/HighContrast switch keeps widget instances, entry text, caret and bound state",
        kept && states.iter().all(|(_, ok, _, _)| *ok),
        format!(
            "schemes={:?}",
            states.iter().map(|(t, ok, c, _)| (format!("{t:?}"), *ok, c.clone())).collect::<Vec<_>>()
        ),
    );
    let dark_color = states[0].3;
    r.check(
        "theme: semantic danger color differs per scheme (light vs dark tokens)",
        light_color != dark_color && light_color.red() > light_color.green() && dark_color.red() > dark_color.green(),
        format!("light={light_color:?} dark={dark_color:?}"),
    );
    r.check(
        "theme: high contrast is implemented (scheme class set, no NotImplemented)",
        states[1].1 && states[1].2.iter().any(|c| c.starts_with("openui-scheme-hc-")),
        format!("{:?}", states[1].2),
    );
    r.check(
        "theme: host widgets outside the view keep their style (scoped CSS)",
        host_label.color() == host_color_before
            && host_card.first_child().is_some_and(|l| l.width() == host_card.width()),
        format!("host before={host_color_before:?} after={:?}", host_label.color()),
    );

    // System follow vs explicit override.
    let settings = gtk::Settings::default().unwrap();
    let prev = settings.is_gtk_application_prefer_dark_theme();
    let _ = view.set_theme(Theme::System);
    settings.set_gtk_application_prefer_dark_theme(false);
    pump();
    let sys_light = view.widget().has_css_class("openui-scheme-light");
    settings.set_gtk_application_prefer_dark_theme(true);
    pump();
    let sys_dark = view.widget().has_css_class("openui-scheme-dark");
    let _ = view.set_theme(Theme::Light);
    settings.set_gtk_application_prefer_dark_theme(false);
    settings.set_gtk_application_prefer_dark_theme(true);
    pump();
    let override_kept = view.widget().has_css_class("openui-scheme-light");
    settings.set_gtk_application_prefer_dark_theme(prev);
    pump();
    r.check(
        "theme: System follows the desktop dark preference live; an explicit theme overrides it",
        sys_light && sys_dark && override_kept,
        format!("system light={sys_light} system dark={sys_dark} override kept={override_kept}"),
    );
    window.destroy();
    pump();
}

// ---------------------------------------------------------------------------------------------
// gallery

fn gallery_dir() -> std::path::PathBuf {
    openui_gtk_tests::fixtures::repo_root().join("crates/openui-gtk-demo/gallery")
}

struct Example {
    component: String,
    kind: String,
    source: String,
}

fn gallery_examples() -> Vec<Example> {
    let mut out = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(gallery_dir())
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    for path in files.into_iter().filter(|p| p.extension().is_some_and(|e| e == "oui")) {
        let component = path.file_stem().unwrap().to_string_lossy().to_string();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut cur: Option<Example> = None;
        for line in text.lines() {
            if let Some(head) = line.strip_prefix("--- ") {
                out.extend(cur.take());
                let kind = head.split_once(':').map_or(head, |(k, _)| k).trim().to_string();
                cur = Some(Example { component: component.clone(), kind, source: String::new() });
            } else if let Some(c) = cur.as_mut() {
                c.source.push_str(line);
                c.source.push('\n');
            }
        }
        out.extend(cur);
    }
    out
}

fn gallery(r: &mut Report) {
    let examples = gallery_examples();
    let spec = Library::intelligent_ui().spec().clone();
    let h = Harness::new(860);
    let mut problems = Vec::new();
    let mut seen_props: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut kinds: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for ex in &examples {
        h.view.reset();
        h.set(&ex.source);
        for d in h.view.diagnostics() {
            problems.push(format!("{} {}: {} {}", ex.component, ex.kind, d.code, d.message));
        }
        if h.view.mounted_count() == 0 {
            problems.push(format!("{} {}: nothing rendered", ex.component, ex.kind));
        }
        fn walk(n: &RenderNode, seen: &mut BTreeMap<String, BTreeSet<String>>) {
            let e = seen.entry(n.component.clone()).or_default();
            for (k, v) in &n.props {
                if !matches!(v, PropValue::Null) {
                    e.insert(k.clone());
                }
            }
            for c in n.children() {
                walk(c.node, seen);
            }
        }
        if let Some(t) = h.view.render_tree() {
            walk(&t, &mut seen_props);
        }
        kinds.entry(ex.component.clone()).or_default().insert(ex.kind.clone());
    }
    r.check(
        "gallery: every example renders through the real view with no diagnostics",
        problems.is_empty() && !examples.is_empty(),
        format!("{} examples; problems={problems:?}", examples.len()),
    );
    let mut missing = Vec::new();
    for comp in kinds.keys() {
        let declared: Vec<String> = spec["schema"]["$defs"][comp]["properties"]
            .as_object()
            .map(|p| p.keys().cloned().collect())
            .unwrap_or_default();
        let seen = seen_props.get(comp).cloned().unwrap_or_default();
        for p in declared {
            if !seen.contains(&p) {
                missing.push(format!("{comp}.{p}"));
            }
        }
    }
    r.check(
        "gallery: the examples together set every declared prop of every gallery component",
        missing.is_empty(),
        format!("unset props={missing:?}"),
    );
    let without_normal: Vec<&String> = kinds.iter().filter(|(_, k)| !k.contains("normal")).map(|(c, _)| c).collect();
    r.check(
        "gallery: every gallery component has a normal example",
        without_normal.is_empty(),
        format!("{without_normal:?}"),
    );
    h.close();
}

// ---------------------------------------------------------------------------------------------
// registry

/// A host component: a pill button whose click runs its action plan.
struct StatusPill;

impl ComponentFactory for StatusPill {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Button::with_label(node.str_prop("label").unwrap_or(""));
        b.add_css_class("status-pill");
        b.add_css_class(&format!("status-{}", node.str_prop("status").unwrap_or("ok")));
        let handle = ctx.handle().clone();
        b.connect_clicked(move |_| handle.activate("action"));
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(b) = widget.downcast_ref::<gtk::Button>() else { return UpdateOutcome::Replace };
        b.set_label(new.str_prop("label").unwrap_or(""));
        b.remove_css_class(&format!("status-{}", old.str_prop("status").unwrap_or("ok")));
        b.add_css_class(&format!("status-{}", new.str_prop("status").unwrap_or("ok")));
        UpdateOutcome::Updated
    }
}

fn registry(r: &mut Report) {
    // The host's library: the pinned spec plus a StatusPill component.
    let mut spec = Library::intelligent_ui().spec().clone();
    spec["components"]["StatusPill"] = json!({
        "signature": "StatusPill(label: string, status?: \"ok\" | \"degraded\" | \"down\", action?: ActionExpression)",
        "description": "Service status pill; click asks the assistant about it."
    });
    spec["schema"]["properties"]["StatusPill"] = json!({"$ref": "#/$defs/StatusPill"});
    spec["schema"]["$defs"]["StatusPill"] = json!({
        "type": "object",
        "properties": {
            "label": {"type": "string"},
            "status": {"type": "string", "enum": ["ok", "degraded", "down"]},
            "action": {"$ref": "#/$defs/ActionExpression"}
        },
        "required": ["label"],
        "additionalProperties": false
    });
    let library = match Library::from_json_str(&spec.to_string()) {
        Ok(l) => l,
        Err(e) => return r.check("registry: custom StatusPill component", false, format!("library rejected: {e}")),
    };
    let h = Harness::with_library(library, 500);
    h.view.register_component("StatusPill", StatusPill).unwrap();
    h.set("root = Row([api, db])\napi = StatusPill(\"API\", \"ok\", Action([@ToAssistant(\"Why is the API ok?\")]))\ndb = StatusPill(\"DB\", \"down\")");
    let api = h.w("@root/children/@api").and_then(|w| w.downcast::<gtk::Button>().ok());
    let db0 = h.w("@root/children/@db");
    h.events.borrow_mut().clear();
    if let Some(b) = &api {
        b.emit_clicked();
    }
    if let Some(b) = db0.as_ref().and_then(|w| w.clone().downcast::<gtk::Button>().ok()) {
        b.emit_clicked();
    }
    pump();
    let ev: Vec<(String, String)> = h.events.borrow().iter().map(|e| (e.kind.clone(), e.message.clone())).collect();
    h.set("root = Row([api, db])\napi = StatusPill(\"API\", \"ok\", Action([@ToAssistant(\"Why is the API ok?\")]))\ndb = StatusPill(\"DB\", \"degraded\")");
    let db1 = h.w("@root/children/@db");
    r.check(
        "registry: host StatusPill factory renders, its click reaches the host, an update keeps the instance",
        api.is_some()
            && ev
                == vec![
                    ("continue_conversation".to_string(), "Why is the API ok?".to_string()),
                    ("continue_conversation".to_string(), "DB".to_string()),
                ]
            && same(&db0, &db1)
            && db1.is_some_and(|w| w.has_css_class("status-degraded") && !w.has_css_class("status-down"))
            && h.view.diagnostics().is_empty(),
        format!(
            "events={ev:?} diagnostics={:?}",
            h.view.diagnostics().iter().map(|d| d.code.clone()).collect::<Vec<_>>()
        ),
    );
    h.close();
}

fn finish(r: Report) {
    let failed = r.results.iter().filter(|(_, s, _)| *s == "FAIL").count();
    let passed = r.results.iter().filter(|(_, s, _)| *s == "PASS").count();
    let skipped = r.results.iter().filter(|(_, s, _)| *s == "SKIP").count();
    let dir = openui_gtk_tests::fixtures::repo_root().join("artifacts/test-results");
    std::fs::create_dir_all(&dir).unwrap();
    let doc = json!({
        "suite": "gtk-layout",
        "display": std::env::var("DISPLAY").ok(),
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "gtk_runtime_version": format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()),
        "passed": passed, "failed": failed, "skipped": skipped,
        "checks": r.results.iter().map(|(n, s, d)| json!({"check": n, "status": s, "detail": d})).collect::<Vec<_>>(),
    });
    std::fs::write(dir.join("gtk-layout.json"), serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    println!("gtk-layout: {passed} passed, {failed} failed, {skipped} skipped");
    if failed > 0 {
        std::process::exit(1);
    }
}

fn main() {
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    if gtk::init().is_err() {
        let mut r = Report { results: Vec::new() };
        r.skip("all", "no display (run under xvfb-run)");
        return finish(r);
    }
    let mut r = Report { results: Vec::new() };
    keys(&mut r);
    layout(&mut r);
    props(&mut r);
    safety(&mut r);
    theme(&mut r);
    gallery(&mut r);
    registry(&mut r);
    finish(r);
}
