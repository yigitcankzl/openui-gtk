//! M3 data/media/drawing widgets in real GTK windows (run under `xvfb-run`).
//!
//! Each check is reported PASS/FAIL (or SKIP with a reason) and written to
//! `artifacts/test-results/gtk-data-widgets.json`. Screenshots of every component in light and
//! dark go to `artifacts/screenshots/data/` (rendered from the window's own render node with
//! the Cairo GSK renderer, so no window manager or X grab is needed).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use openui_gtk::__data_testing as hooks;
use openui_gtk::{Library, OpenUiView, Theme, ViewEvent, ViewOptions};
use serde_json::json;

fn pump() {
    let ctx = glib::MainContext::default();
    for _ in 0..4 {
        while ctx.iteration(false) {}
    }
    // Streamed text renders on the frame scheduler; wait for a paced render (2 s cap).
    let start = Instant::now();
    while openui_gtk::instrumentation::counters().scheduled_renders > 0 && start.elapsed() < Duration::from_secs(2) {
        while ctx.iteration(false) {}
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn pump_for(d: Duration) {
    let ctx = glib::MainContext::default();
    let start = Instant::now();
    while start.elapsed() < d {
        while ctx.iteration(false) {}
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Report {
    results: Vec<(String, &'static str, String)>,
    shots: Vec<String>,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        let status = if ok { "PASS" } else { "FAIL" };
        println!("{status} {name}{}", if detail.is_empty() { String::new() } else { format!(" -- {detail}") });
        self.results.push((name.to_string(), status, detail));
    }
}

/// A window with one view, sized to its content at `width` px.
struct Stage {
    window: gtk::Window,
    view: OpenUiView,
}

impl Stage {
    fn new(width: i32) -> Stage {
        let window = gtk::Window::builder().title("openui-data").default_width(width).build();
        let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.set_margin_top(20);
        frame.set_margin_bottom(20);
        frame.set_margin_start(20);
        frame.set_margin_end(20);
        frame.append(&view.widget());
        window.set_child(Some(&frame));
        window.present();
        Stage { window, view }
    }

    fn program(&self, src: &str) {
        self.view.set_program(src).unwrap();
        self.view.flush();
        pump_for(Duration::from_millis(150));
    }

    fn key(&self, key: &str) -> Option<gtk::Widget> {
        self.view.widget_for_key(key)
    }

    fn close(self) {
        self.window.close();
        pump();
    }
}

fn set_dark(dark: bool) {
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_application_prefer_dark_theme(dark);
    }
}

/// Saves the window as a PNG under artifacts/screenshots/data/.
fn capture(window: &gtk::Window, file: &str) -> Result<(), String> {
    pump_for(Duration::from_millis(120));
    let (w, h) = (window.width(), window.height());
    if w <= 0 || h <= 0 {
        return Err("window has no size".into());
    }
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, w as f64, h as f64);
    let node = snap.to_node().ok_or("empty snapshot")?;
    let renderer = window.native().and_then(|n| n.renderer()).ok_or("no renderer")?;
    let tex = renderer.render_texture(&node, Some(&gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
    let dir = openui_gtk_tests::fixtures::repo_root().join("artifacts/screenshots/data");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    tex.save_to_png(dir.join(file)).map_err(|e| e.to_string())
}

/// Renders `src` at `width` in light and dark, saving `<name>-light.png` / `<name>-dark.png`.
fn shoot(r: &mut Report, name: &str, width: i32, src: &str) {
    for (dark, suffix) in [(false, "light"), (true, "dark")] {
        set_dark(dark);
        let stage = Stage::new(width);
        stage.view.set_theme(if dark { Theme::Dark } else { Theme::Light }).unwrap();
        stage.program(src);
        let file = format!("{name}-{suffix}.png");
        match capture(&stage.window, &file) {
            Ok(()) => r.shots.push(file),
            Err(e) => r.check(&format!("screenshot {file}"), false, e),
        }
        stage.close();
    }
    set_dark(false);
}

// ---------------------------------------------------------------- SVG

const SVG_SCENE: &str = r##"root = Col([title, pic, note])
title = Title("Lever and wheel")
pic = Svg([ground, wheel, hub, spokes, lever, weight, arc, ring, caption, tri], "0 0 320 180", "A lever resting on a wheel", 480)
ground = Rect(10, 150, 300, 8, "surface-strong", null, null, null, 4)
wheel = Circle(110, 110, 38, "chart1", "ink", 2, 0.9)
hub = Circle(110, 110, 6, "canvas")
spokes = G([Line(110, 76, 110, 144, "canvas", 3), Line(76, 110, 144, 110, "canvas", 3)], "rotate(30 110 110)")
lever = Line(40, 60, 290, 120, "ink", 4)
weight = Rect(250, 70, 40, 34, "chart4", null, null, 0.85, 6)
arc = Path("M 200 40 A 30 30 0 0 1 250 60", null, "danger", 2)
ring = Path("M260 20 a14 14 0 1 0 0.01 0 Z M260 28 a6 6 0 1 1 -0.01 0 Z", "chart3")
caption = SvgText("Load", 270, 64, 12, "muted", "middle", "semibold")
tri = Polygon("20,140 40,110 60,140", "chart2")
note = Text("Shapes take expressions, so state can move them.")
"##;

fn svg_checks(r: &mut Report) {
    let stage = Stage::new(560);
    stage.program(SVG_SCENE);
    let pic = stage.key("@root/children/@pic");
    r.check(
        "svg: drawing mounts with 10 drawable items, shapes stay unparented",
        pic.as_ref().is_some_and(|p| hooks::svg_items(p) == 10)
            && stage.key("@root/children/@pic/children/@wheel").is_some_and(|w| w.parent().is_none()),
        format!("items={:?}", pic.as_ref().map(hooks::svg_items)),
    );
    let area = pic.as_ref().and_then(|p| p.first_child());
    let size = || area.as_ref().map_or((0, 0), |a| (a.width(), a.height()));
    // The drawing sets its height from its allocated width in an idle callback after the
    // allocation (`follow_width`), so the height lands one or more frames after mounting; a
    // fixed wait read the old height on a loaded machine. Wait for it (2 s cap).
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) && (size().1 - 270).abs() > 2 {
        pump_for(Duration::from_millis(20));
    }
    let (w, h) = size();
    r.check(
        "svg: scales to its width keeping the view box ratio (480 px wide → 270 px tall)",
        w >= 480 && (h - 270).abs() <= 2,
        format!("area {w}x{h}"),
    );
    // State moves a shape: same widgets, the drawing redraws.
    let src = SVG_SCENE.replace("wheel = Circle(110, 110, 38,", "$x = 150\nwheel = Circle($x, 110, 38,");
    stage.program(&src);
    let wheel_before = stage.key("@root/children/@pic/children/@wheel");
    let pic_before = stage.key("@root/children/@pic");
    stage.program(&src.replace("$x = 150", "$x = 60"));
    r.check(
        "svg: a changed shape prop updates in place (no widget replacement)",
        wheel_before.is_some()
            && wheel_before == stage.key("@root/children/@pic/children/@wheel")
            && pic_before == stage.key("@root/children/@pic"),
        "",
    );
    // A shape outside an Svg draws standalone at 160 px.
    stage.program("root = Col([Circle(50, 50, 40, \"chart2\")])");
    let c = stage.key("@root/children.0");
    r.check(
        "svg: a shape outside Svg draws standalone (160x160)",
        c.as_ref().is_some_and(|c| c.parent().is_some() && c.width() == 160 && c.height() == 160),
        format!("{:?}", c.as_ref().map(|c| (c.width(), c.height()))),
    );
    // Malformed data never crashes and draws nothing for that shape.
    stage.program(
        "root = Svg([Path(\"M0 0 L <script>alert(1)</script>\"), Path(\"M 10 10 A 18 18 0 0 1 24\"), Polygon(\"0,0 url(#x)\"), G([Circle(1,1,1)], \"rotate( 90 80)\")], \"bogus\", \"Broken input\")",
    );
    r.check(
        "svg: malformed path/points/transform/viewBox render without panic",
        stage.key("@root").is_some_and(|p| hooks::svg_items(&p) == 4),
        "",
    );
    stage.close();
    shoot(r, "svg", 560, SVG_SCENE);
}

// ---------------------------------------------------------------- Chart

const CHART_BAR: &str = r#"root = Col([title, chart])
title = Title("Revenue vs cost")
chart = Chart("bar", [{month: "Jan", revenue: 12400, cost: 8100}, {month: "Feb", revenue: 15100, cost: 9300}, {month: "Mar", revenue: 9800, cost: 11200}, {month: "Apr", revenue: 18300, cost: 10100}, {month: "May", revenue: 21000, cost: 12600}, {month: "Jun", revenue: 19400, cost: 13800}])
"#;

const CHART_GALLERY: &str = r#"root = Col([line, area, stack, neg, pie, donut, scatter, empty])
line = Chart("line", [{d: "Mon", visits: 120, signups: 14}, {d: "Tue", visits: 180, signups: 22}, {d: "Wed", visits: 160}, {d: "Thu", visits: 240, signups: 31}, {d: "Fri", visits: 210, signups: 26}, {d: "Sat", visits: 90, signups: 9}, {d: "Sun", visits: 75, signups: 8}], null, null, null, null, 200)
area = Chart("area", [{q: "Q1", web: 40, store: 24}, {q: "Q2", web: 52, store: 30}, {q: "Q3", web: 61, store: 28}, {q: "Q4", web: 74, store: 35}], null, null, null, true, 200)
stack = Chart("bar", [{team: "Core", done: 34, open: 12, blocked: 3}, {team: "Web", done: 28, open: 18, blocked: 6}, {team: "Data", done: 19, open: 9, blocked: 1}, {team: "Infra", done: 22, open: 4, blocked: 2}], "team", ["done", "open", "blocked"], null, true, 200)
neg = Chart("bar", [{m: "Jan", profit: 4.2}, {m: "Feb", profit: -1.8}, {m: "Mar", profit: 2.6}, {m: "Apr", profit: -3.1}, {m: "May", profit: 5.4}], null, null, null, null, 180)
pie = Chart("pie", [{fruit: "Apples", sold: 42}, {fruit: "Pears", sold: 18}, {fruit: "Plums", sold: 27}, {fruit: "Figs", sold: 9}], null, null, "percent")
donut = Chart("donut", [{plan: "Free", users: 8200}, {plan: "Pro", users: 2400}, {plan: "Team", users: 1100}])
scatter = Chart("scatter", [{height: 150, weight: 52}, {height: 158, weight: 57}, {height: 162, weight: 60}, {height: 170, weight: 68}, {height: 176, weight: 74}, {height: 181, weight: 79}, {height: 188, weight: 90}], "height", null, null, null, 200)
empty = Chart("line", [])
"#;

fn chart_checks(r: &mut Report) {
    let stage = Stage::new(640);
    stage.program(CHART_BAR);
    let chart = stage.key("@root/children/@chart");
    let summary = chart.as_ref().and_then(hooks::chart_summary).unwrap_or_default();
    r.check(
        "chart: bar model takes the text column as x and every number column as series",
        summary.starts_with("Bar chart: 2 series (revenue, cost) over 6 points"),
        summary.clone(),
    );
    let area = chart.as_ref().and_then(hooks::chart_area);
    let label = area.as_ref().map(|a| a.accessible_role());
    r.check("chart: drawing is an accessible image", label == Some(gtk::AccessibleRole::Img), format!("{label:?}"));
    let (aw, ah) = area.as_ref().map_or((0, 0), |a| (a.width(), a.height()));
    r.check("chart: default plot height 260 px, full width", ah == 260 && aw >= 590, format!("{aw}x{ah}"));
    // Hover: the middle of the plot is a category; the far left gutter is nothing.
    let hit = chart.as_ref().and_then(|c| hooks::chart_hover_at(c, aw as f64 * 0.55, 120.0));
    let miss = chart.as_ref().and_then(|c| hooks::chart_hover_at(c, 2.0, 120.0));
    r.check(
        "chart: hover hit-tests categories (tooltip drawn), gutter misses",
        hit.as_deref().is_some_and(|h| h.starts_with("Category(")) && miss.is_none(),
        format!("hit={hit:?} miss={miss:?}"),
    );
    if let Some(c) = &chart {
        hooks::chart_hover_at(c, aw as f64 * 0.62, 120.0);
    }
    let _ =
        capture(&stage.window, "chart-bar-hover-light.png").map(|_| r.shots.push("chart-bar-hover-light.png".into()));
    // Update in place: new data, same widget.
    let before = stage.key("@root/children/@chart");
    stage.program(&CHART_BAR.replace(
        "{month: \"Jun\", revenue: 19400, cost: 13800}",
        "{month: \"Jun\", revenue: 19400, cost: 13800}, {month: \"Jul\", revenue: 23000, cost: 14100}",
    ));
    let after = stage.key("@root/children/@chart");
    let labels = after.as_ref().and_then(hooks::chart_model).map(|m| m.0.len());
    r.check(
        "chart: new data updates the same widget (no replacement)",
        before.is_some() && before == after && labels == Some(7),
        format!("labels={labels:?}"),
    );
    // Accessible data table toggle.
    let toggle =
        after.as_ref().and_then(|c| c.first_child()?.next_sibling()?.last_child()).and_downcast::<gtk::ToggleButton>();
    let revealer = after.as_ref().and_then(|c| c.last_child()).and_downcast::<gtk::Revealer>();
    if let Some(t) = &toggle {
        t.set_active(true);
    }
    pump_for(Duration::from_millis(400));
    r.check(
        "chart: 'Show data' reveals the data as a table",
        toggle.is_some() && revealer.as_ref().is_some_and(|rv| rv.reveals_child() && rv.child().is_some()),
        "",
    );
    let _ =
        capture(&stage.window, "chart-bar-table-light.png").map(|_| r.shots.push("chart-bar-table-light.png".into()));
    // Motion is off in this suite (gtk-enable-animations false): the final frame is drawn
    // at once, so every screenshot is deterministic.
    let settled = after.as_ref().and_then(hooks::chart_motion_progress);
    r.check("chart: with animations off, data is drawn settled at once", settled == Some(1.0), format!("{settled:?}"));
    stage.close();
    motion_checks(r);
    shoot(r, "chart-bar", 640, CHART_BAR);
    shoot(r, "chart-gallery", 640, CHART_GALLERY);
}

/// With animations on: data arriving grows in on the frame clock and settles; a value change
/// eases from the old values; a shape change does not animate; the fast-forward hook ends a
/// running motion.
fn motion_checks(r: &mut Report) {
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(true);
    }
    let stage = Stage::new(640);
    let src = "root = Col([chart])\n$n = 0\nchart = Chart(\"bar\", [{m: \"A\", v: 4}, {m: \"B\", v: 9}])";
    stage.view.set_program(src).unwrap();
    stage.view.flush();
    let chart = || stage.key("@root/children/@chart");
    let progress = || chart().as_ref().and_then(hooks::chart_motion_progress).unwrap_or(-1.0);
    pump_for(Duration::from_millis(60));
    let early = progress();
    pump_for(Duration::from_millis(1_000));
    let late = progress();
    r.check(
        "chart motion: data grows in on the frame clock and settles (animations on)",
        (0.0..1.0).contains(&early) && late == 1.0,
        format!("after 60 ms {early:.2}, after 1 s {late:.2}"),
    );
    stage.view.set_program(&src.replace("v: 9", "v: 14")).unwrap();
    stage.view.flush();
    pump_for(Duration::from_millis(40));
    let easing = progress();
    let skipped = chart().as_ref().and_then(hooks::chart_finish_motion);
    r.check(
        "chart motion: a value change eases from the old values; the test hook fast-forwards it",
        (0.0..1.0).contains(&easing) && skipped.is_some_and(|p| p < 1.0) && progress() == 1.0,
        format!("easing {easing:.2}, skipped at {skipped:?}, now {:.2}", progress()),
    );
    stage.view.set_program(&src.replace("{m: \"B\", v: 9}", "{m: \"B\", v: 9}, {m: \"C\", v: 2}")).unwrap();
    stage.view.flush();
    pump_for(Duration::from_millis(40));
    r.check(
        "chart motion: a new category (shape change) draws at once",
        progress() == 1.0,
        format!("{:.2}", progress()),
    );
    stage.close();
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(false);
    }
}

// ---------------------------------------------------------------- Table

const TABLE: &str = r#"$picked = ""
root = Col([title, table, picked])
title = Title("Orders")
items = [{name: "Banana", qty: 12, price: "$1,200", note: "Ripe, **ready** to ship"}, {name: "apple", qty: 9, price: "$85.50", note: null}, {name: "Cherry", qty: 140, price: "n/a", note: "See [spec](https://example.com/cherry)"}, {name: "date", qty: 3, price: "$4.2k", note: "`fragile`"}]
table = Table(["Item", "Qty", "Price", "Note", ""], @Each(items, "it", [it.name, it.qty, it.price, it.note, Button("Pick", Action([@Set($picked, it.name)]))]))
picked = Text("Picked: " + $picked)
"#;

/// Every descendant of `w` of type `T`, with its y position in `root`.
fn descendants<T: IsA<gtk::Widget>>(w: &gtk::Widget, root: &gtk::Widget, out: &mut Vec<(f32, T)>) {
    let mut c = w.first_child();
    while let Some(child) = c {
        if let Ok(t) = child.clone().downcast::<T>() {
            let y = child.compute_point(root, &gtk::graphene::Point::new(0.0, 0.0)).map_or(0.0, |p| p.y());
            out.push((y, t));
        }
        descendants(&child, root, out);
        c = child.next_sibling();
    }
}

fn table_checks(r: &mut Report) {
    let stage = Stage::new(760);
    stage.program(TABLE);
    let table = stage.key("@root/children/@table").expect("table widget");
    let view = hooks::table_view(&table).expect("column view");
    r.check(
        "table: GtkColumnView with 5 columns and 4 rows",
        view.columns().n_items() == 5 && hooks::table_stats(&table).is_some_and(|s| s.2 == 4),
        format!("{:?}", hooks::table_stats(&table)),
    );
    r.check(
        "table: number/amount columns align right, text columns left",
        hooks::table_numeric(&table, 1) == Some(true)
            && hooks::table_numeric(&table, 2) == Some(true)
            && hooks::table_numeric(&table, 0) == Some(false)
            && hooks::table_numeric(&table, 3) == Some(false),
        "",
    );
    let col = |i: u32| view.columns().item(i).and_downcast::<gtk::ColumnViewColumn>().unwrap();
    view.sort_by_column(Some(&col(0)), gtk::SortType::Ascending);
    pump_for(Duration::from_millis(100));
    let names = hooks::table_column(&table, 0).unwrap_or_default();
    r.check(
        "table: text sort is case-insensitive",
        names == ["apple", "Banana", "Cherry", "date"],
        format!("{names:?}"),
    );
    view.sort_by_column(Some(&col(1)), gtk::SortType::Descending);
    pump_for(Duration::from_millis(100));
    let qty = hooks::table_column(&table, 1).unwrap_or_default();
    r.check("table: number sort is numeric (140 > 12 > 9 > 3)", qty == ["140", "12", "9", "3"], format!("{qty:?}"));
    view.sort_by_column(Some(&col(2)), gtk::SortType::Descending);
    pump_for(Duration::from_millis(100));
    let price = hooks::table_column(&table, 2).unwrap_or_default();
    view.sort_by_column(Some(&col(2)), gtk::SortType::Ascending);
    pump_for(Duration::from_millis(100));
    let price_up = hooks::table_column(&table, 2).unwrap_or_default();
    r.check(
        "table: amounts sort by value ($4.2k > $1,200 > $85.50); empty-like 'n/a' last both ways",
        price == ["$4.2k", "$1,200", "$85.50", "n/a"] && price_up == ["$85.50", "$1,200", "$4.2k", "n/a"],
        format!("desc={price:?} asc={price_up:?}"),
    );
    // After sorting by quantity, the button in the first visible row belongs to Cherry (140).
    view.sort_by_column(Some(&col(1)), gtk::SortType::Descending);
    pump_for(Duration::from_millis(150));
    let mut buttons: Vec<(f32, gtk::Button)> = Vec::new();
    descendants(view.upcast_ref(), view.upcast_ref(), &mut buttons);
    buttons.retain(|(_, b)| {
        let mut labels: Vec<(f32, gtk::Label)> = Vec::new();
        descendants(b.upcast_ref(), b.upcast_ref(), &mut labels);
        b.label().as_deref() == Some("Pick") || labels.iter().any(|(_, l)| l.text() == "Pick")
    });
    buttons.sort_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, b)) = buttons.first() {
        b.emit_clicked();
    }
    stage.view.flush();
    pump();
    let picked = stage.view.state_snapshot().get("$picked").cloned();
    r.check(
        "table: a component cell's action follows its row after sorting",
        buttons.len() == 4 && picked == Some(json!("Cherry")),
        format!("buttons={} picked={picked:?}", buttons.len()),
    );
    // Update in place with focus inside a cell.
    let src = r#"$qty = "2"
root = Col([table])
qtyField = Input($qty, null, "number")
table = Table(["Item", "Qty", "Total"], [["Bolts", qtyField, "$" + ($qty * 3)], ["Nuts", "x", "$1"]])
"#;
    stage.program(src);
    let t2 = stage.key("@root/children/@table");
    // The first editable inside the Input widget (M2's Input is a box around its entry).
    let editable_in = |w: gtk::Widget| {
        let mut found: Vec<(f32, gtk::Editable)> = Vec::new();
        descendants(&w, &w, &mut found);
        found.into_iter().next().map(|(_, e)| e)
    };
    let entry = stage.key("@root/children/@table/rows/@qtyField").and_then(editable_in);
    if let Some(e) = &entry {
        e.grab_focus();
        e.set_text("5");
    }
    stage.view.flush();
    pump_for(Duration::from_millis(100));
    let totals = t2.as_ref().and_then(|t| hooks::table_column(t, 2)).unwrap_or_default();
    let entry_after = stage.key("@root/children/@table/rows/@qtyField").and_then(editable_in);
    r.check(
        "table: typing in an Input cell updates another cell in place; entry instance and focus kept",
        totals.first().map(String::as_str) == Some("$15")
            && entry.is_some()
            && entry == entry_after
            && entry_after.as_ref().is_some_and(|e| e.has_focus() || e.delegate().is_some_and(|d| d.has_focus()))
            && t2 == stage.key("@root/children/@table"),
        format!("totals={totals:?}"),
    );
    // Virtualization: 10,000 rows build only the visible cells.
    let mut big = String::from("root = Table([\"#\", \"Name\", \"Value\"], [");
    for i in 0..10_000 {
        big.push_str(&format!("[{i}, \"Row {i}\", {}],", i * 7 % 1000));
    }
    big.push_str("])\n");
    let start = Instant::now();
    stage.view.set_program(&big).unwrap();
    stage.view.flush();
    pump_for(Duration::from_millis(200));
    let elapsed = start.elapsed();
    let stats = stage.key("@root").and_then(|t| hooks::table_stats(&t));
    r.check(
        "table: 10,000 rows are virtualized (cells built for at most 300 rows)",
        stats.is_some_and(|(setups, _, rows)| rows == 10_000 && setups <= 3 * 300),
        format!("(setups, binds, rows)={stats:?} in {elapsed:?}"),
    );
    stage.program("root = Table([\"A\", \"B\"], [])");
    let empty_label = stage.key("@root").and_then(|t| t.last_child()).and_downcast::<gtk::Label>();
    r.check(
        "table: empty table shows its headers and 'No rows'",
        empty_label.is_some_and(|l| l.is_visible() && l.text() == "No rows"),
        "",
    );
    stage.close();
    shoot(r, "table", 760, TABLE);
}

// ---------------------------------------------------------------- Markdown

const MARKDOWN: &str = r##"root = Col([md])
md = Markdown("# Release notes\n\nVersion **2.4** adds *native* charts, `inline code` and [a link](https://example.com).\n\n## What changed\n\n- Faster startup\n- Smaller binary\n  - 12% less memory\n- [x] Tables sort by type\n- [ ] Math typesetting\n\n> Raw <b>HTML</b> stays text: <script>alert(1)</script>\n\n```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n\n| Metric | Before | After |\n|:--|--:|--:|\n| Start | 420 ms | 180 ms |\n| Size | 12 MB | 9 MB |\n\n---\n\n1. First\n2. Second")
"##;

fn markdown_checks(r: &mut Report) {
    let stage = Stage::new(640);
    let events: Rc<RefCell<Vec<ViewEvent>>> = Rc::default();
    let e = events.clone();
    stage.view.on_event(move |ev| e.borrow_mut().push(ev.clone()));
    stage.program(MARKDOWN);
    let md = stage.key("@root/children/@md").expect("markdown widget");
    let mut labels: Vec<(f32, gtk::Label)> = Vec::new();
    descendants(&md, &md, &mut labels);
    let texts: Vec<String> = labels.iter().map(|(_, l)| l.text().to_string()).collect();
    let all = texts.join("\n");
    r.check(
        "markdown: blocks render as native labels/grids; raw HTML shows as text",
        all.contains("Release notes")
            && all.contains("<script>alert(1)</script>")
            && all.contains("420 ms")
            && all.contains("println!"),
        "",
    );
    let heading = labels.iter().find(|(_, l)| l.text() == "Release notes").map(|(_, l)| l.accessible_role());
    r.check(
        "markdown: headings have the heading role",
        heading == Some(gtk::AccessibleRole::Heading),
        format!("{heading:?}"),
    );
    // Following a link emits open_url to the host; nothing is opened by the SDK.
    let link_label = labels.iter().find(|(_, l)| l.text().contains("a link")).map(|(_, l)| l.clone());
    if let Some(l) = &link_label {
        l.emit_by_name::<bool>("activate-link", &[&"https://example.com"]);
        l.emit_by_name::<bool>("activate-link", &[&"javascript:alert(1)"]);
    }
    pump();
    let urls: Vec<String> = events
        .borrow()
        .iter()
        .filter_map(|e| match e {
            ViewEvent::Host(h) if h.kind == "open_url" => h.params["url"].as_str().map(str::to_string),
            _ => None,
        })
        .collect();
    r.check(
        "markdown: links go to the host as open_url (web URLs only)",
        urls == ["https://example.com"],
        format!("{urls:?}"),
    );
    // Streaming: the first heading keeps its label while later text arrives.
    let stream = Stage::new(640);
    let src = "root = Markdown(\"# Title\\n\\nSome text\\n\\n```\\ncode\\nmore code\\n```\\n\\nAfter\")\n";
    let mut first: Option<gtk::Widget> = None;
    let mut kept = true;
    for (i, ch) in src.char_indices() {
        stream.view.push(&ch.to_string()).unwrap();
        if i % 7 == 0 {
            stream.view.flush();
            if let Some(md) = stream.key("@root") {
                let f = md.first_child();
                if first.is_none()
                    && f.as_ref().and_then(|w| w.downcast_ref::<gtk::Label>()).is_some_and(|l| l.text() == "Title")
                {
                    first = f;
                } else if first.is_some() && f != first {
                    kept = false;
                }
            }
        }
    }
    stream.view.finish().unwrap();
    stream.view.flush();
    pump();
    let md2 = stream.key("@root");
    let mut n = 0;
    let mut c = md2.as_ref().and_then(|m| m.first_child());
    while let Some(w) = c {
        n += 1;
        c = w.next_sibling();
    }
    r.check(
        "markdown: streamed char by char (partial fence) without panic; finished heading kept its label",
        first.is_some() && kept && n == 4,
        format!("blocks={n} kept={kept}"),
    );
    stream.close();
    stage.close();
    shoot(r, "markdown", 640, MARKDOWN);
}

// ---------------------------------------------------------------- Math

const MATH: &str = r#"root = Col([title, a, b, c, d, e, f, g, i, j, h, inl, bad])
inl = Text(["Euler's identity ", em, " links five constants."])
em = Math("e^{i\\pi} + 1 = 0", true)
title = Title("Native TeX")
a = Math("x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}")
b = Math("\\sum_{i=1}^{n} i^2 = \\frac{n(n+1)(2n+1)}{6} \\qquad \\prod_{k=1}^{\\infty} \\left(1 - \\frac{1}{p_k^{s}}\\right)^{-1}")
c = Math("\\int_0^\\infty e^{-x^2}\\,dx = \\frac{\\sqrt{\\pi}}{2} \\quad \\lim_{x \\to 0} \\frac{\\sin x}{x} = 1")
d = Math("A = \\begin{pmatrix} a_{11} & a_{12} \\\\ a_{21} & a_{22} \\end{pmatrix}, \\quad \\det\\begin{vmatrix} 1 & 2 \\\\ 3 & 4 \\end{vmatrix} = -2")
e = Math("f(x) = \\begin{cases} x^2 & x \\ge 0 \\\\ -x & \\text{otherwise} \\end{cases} \\qquad \\sqrt[3]{\\alpha\\beta\\gamma} \\le \\frac{\\alpha+\\beta+\\gamma}{3}")
f = Math("\\hat{\\theta} = \\bar{x}, \\quad \\vec{F} = m\\vec{a}, \\quad \\nabla \\cdot \\mathbf{E} = \\frac{\\rho}{\\varepsilon_0}, \\quad \\forall n \\in \\mathbb{N}")
g = Math("\\begin{aligned} (a+b)^2 &= a^2 + 2ab + b^2 \\\\ &\\ne a^2 + b^2 \\end{aligned}")
i = Math("\\overbrace{1 + 2 + \\cdots + n}^{n \\text{ terms}} \\overset{!}{=} \\frac{n(n+1)}{2} \\qquad A \\xrightarrow[\\text{iso}]{f} B \\qquad \\sum_{\\substack{0 < i < m \\\\ 0 < j < n}} a_{ij}")
j = Math("\\not\\in \\; \\cancel{5} \\; \\mathfrak{g} \\; \\bra{\\psi} \\ket{\\phi} \\; \\acute{a}\\,\\check{c}\\,\\mathring{A} \\; \\operatorname*{arg\\,max}_{\\theta} L \\; \\leftrightarrows \\; \\blacksquare \\; \\red{\\heartsuit}")
h = Math("e^{i\\pi} + 1 = 0", true)
bad = Math("\\unknowncmd{x} + \\begin{tikzpicture}\\end{tikzpicture} = y")
"#;

fn math_checks(r: &mut Report) {
    let stage = Stage::new(720);
    stage.program(MATH);
    let mut all_ok = true;
    let mut details = Vec::new();
    for k in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"] {
        let info = stage.key(&format!("@root/children/@{k}")).and_then(|w| hooks::math_info(&w));
        let ok = info.as_ref().is_some_and(|(u, fb, w, h)| u.is_empty() && !fb && *w > 20.0 && *h > 10.0);
        if !ok {
            all_ok = false;
            details.push(format!("{k}: {info:?}"));
        }
    }
    r.check(
        "math: fractions, radicals, scripts, big operators, matrices, cases, aligned, accents, Greek, braces, stacked and extensible arrows, substack, negation, cancel, KaTeX symbols typeset natively",
        all_ok,
        details.join("; "),
    );
    let tall = stage.key("@root/children/@d").and_then(|w| hooks::math_info(&w)).map(|i| i.3).unwrap_or(0.0);
    let inline = stage.key("@root/children/@h").and_then(|w| hooks::math_info(&w)).map(|i| i.3).unwrap_or(0.0);
    r.check(
        "math: matrices are taller than an inline formula",
        tall > inline * 1.8,
        format!("matrix {tall:.0}px, inline {inline:.0}px"),
    );
    let bad = stage.key("@root/children/@bad");
    let info = bad.as_ref().and_then(hooks::math_info);
    let tip = bad
        .as_ref()
        .and_then(|w| w.first_child())
        .and_then(|a| a.tooltip_text())
        .map(|t| t.to_string())
        .unwrap_or_default();
    r.check(
        "math: unsupported commands are shown as source and named (no failure)",
        info.as_ref().is_some_and(|(u, fb, ..)| u.len() == 2 && !fb) && tip.contains("\\unknowncmd"),
        format!("{info:?} tip={tip:?}"),
    );
    // Inline in a Text: sits in M1's wrapping inline row between the text runs, vertically centered.
    let text = stage.key("@root/children/@inl");
    let em = stage.key("@root/children/@inl/children/@em").or_else(|| {
        let mut c = text.as_ref().and_then(|t| t.first_child());
        while let Some(w) = c {
            if hooks::math_info(&w).is_some() {
                return Some(w);
            }
            c = w.next_sibling();
        }
        None
    });
    let parent_ok = em.as_ref().and_then(|m| m.parent()) == text;
    let size = em.as_ref().map(|m| (m.width(), m.height()));
    let line = text.as_ref().map(|t| t.height());
    r.check(
        "math: inline Math inside Text sits on the text line (M1 inline row)",
        parent_ok && size.is_some_and(|(w, h)| w > 40 && w < 220 && h < 40) && line.is_some_and(|h| h < 48),
        format!("parent_ok={parent_ok} size={size:?} line={line:?}"),
    );
    // Updating the formula keeps the widget.
    let before = stage.key("@root/children/@a");
    stage.program(&MATH.replace("4ac", "4bc"));
    let after = stage.key("@root/children/@a");
    r.check("math: a changed formula updates the same widget", before.is_some() && before == after, "");
    let label = after.and_then(|w| w.first_child()).map(|a| {
        let _ = &a;
        a.accessible_role()
    });
    r.check(
        "math: the formula is an image with a text label for screen readers",
        label == Some(gtk::AccessibleRole::Img),
        format!("{label:?}"),
    );
    stage.close();
    shoot(r, "math", 720, MATH);
}

// ---------------------------------------------------------------- Media and play

/// A small generated landscape photo as a PNG data: URI (no files, no network).
fn photo_data_uri(w: i32, h: i32) -> String {
    let pb = gtk::gdk_pixbuf::Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, w, h).unwrap();
    let stride = pb.rowstride() as usize;
    let mut px = vec![0u8; stride * h as usize];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f64 / w as f64, y as f64 / h as f64);
            let hill = 0.62 + 0.08 * (fx * 7.0).sin() + 0.05 * (fx * 13.0 + 1.0).cos();
            let far = 0.5 + 0.06 * (fx * 4.0 + 2.0).sin();
            let sun = ((fx - 0.72).powi(2) + (fy - 0.28).powi(2)).sqrt() < 0.07;
            let (r, g, b) = if sun {
                (255.0, 214.0, 140.0)
            } else if fy > hill {
                (46.0 + 30.0 * fy, 110.0 + 20.0 * fx, 72.0)
            } else if fy > far {
                (92.0, 132.0, 150.0)
            } else {
                (120.0 + 110.0 * fy, 170.0 + 60.0 * fy, 235.0)
            };
            let i = y as usize * stride + x as usize * 3;
            px[i] = r as u8;
            px[i + 1] = g as u8;
            px[i + 2] = b as u8;
        }
    }
    let pb =
        gtk::gdk_pixbuf::Pixbuf::from_mut_slice(px, gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, w, h, stride as i32);
    let png = pb.save_to_bufferv("png", &[]).unwrap();
    format!("data:image/png;base64,{}", glib::base64_encode(&png))
}

fn media_program() -> String {
    let photo = photo_data_uri(360, 240);
    format!(
        r#"$done = false
root = Col([title, photos, icons, cards, yt, html, actions, party])
actions = Row([finish, reset])
title = Title("Media and play")
photos = Row([p1, p2, p3])
p1 = Image("{photo}", "Hills under a clear sky", 1.5)
p2 = Image("{photo}", "The same photo, whole", 1, "xl", "contain")
p3 = Image("https://example.com/missing.png", "A photo that is not allowed to load", 1)
icons = Row([Icon("map-pin", "xl"), Icon("Calendar", "xl", "info"), Icon("heart", "xl", "danger"), Icon("check-circle", "xl", "success"), Icon("star", "xl", "warning"), Icon("pin-map", "xl", "purple"), Icon("no-such-icon-here", "xl", "muted")])
cards = Row([f1, f2])
f1 = Flashcard("**Mitochondria**", "The powerhouse of the cell", "Tap to reveal")
f2 = Flashcard("Photosynthesis", [Text("Light + water + CO2"), Text("→ sugar + oxygen")])
yt = YouTube("https://www.youtube.com/watch?v=dQw4w9WgXcQ", "A classic music video")
html = HtmlView("<canvas id=game></canvas><script>start()</script>", 300, "Snake game")
finish = Button("Finish quiz", Action([@Set($done, true)]))
reset = Button("Reset", Action([@Set($done, false)]))
party = Celebration($done)
"#
    )
}

fn media_checks(r: &mut Report) {
    let src = media_program();
    let events: Rc<RefCell<Vec<ViewEvent>>> = Rc::default();
    let stage = Stage::new(760);
    let e = events.clone();
    stage.view.on_event(move |ev| e.borrow_mut().push(ev.clone()));
    stage.program(&src);
    // Image
    let p1 = stage.key("@root/children/@photos/children/@p1").and_then(|w| hooks::image_info(&w));
    r.check(
        "image: a data: URI decodes and keeps its aspect ratio",
        matches!(&p1, Some((p, Some((360, 240)), r)) if p == "Loaded" && (*r - 1.5).abs() < 1e-9),
        format!("{p1:?}"),
    );
    let p3w = stage.key("@root/children/@photos/children/@p3");
    let p3 = p3w.as_ref().and_then(hooks::image_info);
    let alt = p3w.as_ref().map(|w| w.accessible_role());
    r.check(
        "image: web URLs show the placeholder unless the host allows them; alt labels the image",
        matches!(&p3, Some((p, None, _)) if p.contains("web images are off")) && alt == Some(gtk::AccessibleRole::Img),
        format!("{p3:?}"),
    );
    let w1 = stage.key("@root/children/@photos/children/@p1").map(|w| (w.width(), w.height()));
    r.check(
        "image: height follows width / aspectRatio",
        w1.is_some_and(|(w, h)| w > 0 && (w as f64 / 1.5 - h as f64).abs() <= 2.0),
        format!("{w1:?}"),
    );
    // Icon
    let icon_row = stage.key("@root/children/@icons");
    let mut icons = Vec::new();
    let mut c = icon_row.as_ref().and_then(|w| w.first_child());
    while let Some(w) = c {
        icons.push(hooks::icon_info(&w));
        c = w.next_sibling();
    }
    let names: Vec<String> = icons
        .iter()
        .map(|i| i.map(|(n, ok)| format!("{n}{}", if ok { "" } else { "(fallback)" })).unwrap_or_default())
        .collect();
    r.check(
        "icon: Lucide names resolve (kebab, PascalCase, alias, permutation); unknown → circle-dot",
        names == ["map-pin", "calendar", "heart", "check-circle", "star", "map-pin", "circle-dot(fallback)"],
        format!("{names:?}"),
    );
    let size = stage.key("@root/children/@icons").and_then(|w| w.first_child()).map(|w| (w.width(), w.height()));
    r.check("icon: size xl is 32 px", size == Some((32, 32)), format!("{size:?}"));
    // Flashcard
    let f1 = stage.key("@root/children/@cards/children/@f1");
    let before = f1.as_ref().and_then(hooks::flashcard_info);
    if let Some(b) = f1.as_ref().and_then(|w| w.downcast_ref::<gtk::ToggleButton>()) {
        b.emit_clicked();
    }
    pump();
    let after = f1.as_ref().and_then(hooks::flashcard_info);
    r.check(
        "flashcard: tapping flips to the back (toggle button, pressed state); hint and markdown face",
        matches!(&before, Some((false, f, b, h)) if f == "Mitochondria" && b.contains("powerhouse") && h == "Tap to reveal")
            && matches!(&after, Some((true, ..))),
        format!("{before:?} → {after:?}"),
    );
    let f2 = stage.key("@root/children/@cards/children/@f2");
    let f2_texts = f2.as_ref().map(|w| {
        let mut labels: Vec<(f32, gtk::Label)> = Vec::new();
        descendants(w, w, &mut labels);
        labels.iter().map(|(_, l)| l.text().to_string()).filter(|t| !t.is_empty()).collect::<Vec<_>>()
    });
    r.check(
        "flashcard: node faces mount their components; default hint",
        f2_texts.as_ref().is_some_and(|t| {
            t.contains(&"Photosynthesis".to_string())
                && t.contains(&"Light + water + CO2".to_string())
                && t.contains(&"Tap to flip".to_string())
        }),
        format!("{f2_texts:?}"),
    );
    // YouTube / HtmlView placeholders
    let yt = stage.key("@root/children/@yt");
    let button = yt.as_ref().and_then(|w| w.last_child()).and_downcast::<gtk::Button>();
    if let Some(b) = &button {
        b.emit_clicked();
    }
    pump();
    let urls: Vec<String> = events
        .borrow()
        .iter()
        .filter_map(|e| match e {
            ViewEvent::Host(h) if h.kind == "open_url" => h.params["url"].as_str().map(str::to_string),
            _ => None,
        })
        .collect();
    r.check(
        "youtube: placeholder card (no embed); 'Open video' asks the host to open the watch URL",
        urls == ["https://www.youtube.com/watch?v=dQw4w9WgXcQ"],
        format!("{urls:?}"),
    );
    let html = stage.key("@root/children/@html");
    let mut labels: Vec<(f32, gtk::Label)> = Vec::new();
    if let Some(h) = &html {
        descendants(h, h, &mut labels);
    }
    let texts: Vec<String> = labels.iter().map(|(_, l)| l.text().to_string()).collect();
    r.check(
        "htmlview: no factory: the visible 'unsupported' fallback; the HTML is never shown or run",
        texts.iter().any(|t| t == "Unsupported component: HtmlView")
            && !texts.iter().any(|t| t.contains("<script>"))
            && stage.view.diagnostics().iter().any(|d| d.code == "renderer-unknown-component"),
        format!("{texts:?}"),
    );
    // Celebration: needs a user action first, then bursts once on false → true.
    let party = stage.key("@root/children/@party").expect("celebration");
    let click = |stage: &Stage, which: &str| {
        if let Some(b) = stage
            .key(&format!("@root/children/@actions/children/@{which}"))
            .and_then(|w| w.downcast::<gtk::Button>().ok())
        {
            b.emit_clicked();
        }
        stage.view.flush();
        pump();
    };
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(true);
    }
    click(&stage, "finish");
    let no_act = hooks::celebration_info(&party);
    click(&stage, "reset");
    // The same change after a user action (a click or key press in the window) bursts.
    hooks::celebration_mark_acted(&party);
    click(&stage, "finish");
    let burst = hooks::celebration_info(&party);
    pump_for(Duration::from_millis(500));
    if capture(&stage.window, "celebration-light.png").is_ok() {
        r.shots.push("celebration-light.png".into());
    }
    pump_for(Duration::from_millis(2000));
    let ended = hooks::celebration_info(&party);
    let visible = party.is_visible();
    r.check(
        "celebration: no burst without a user action; one bounded burst (2.2 s) after one; then cleaned up",
        no_act == Some((0, false)) && burst == Some((1, true)) && ended == Some((1, false)) && !visible,
        format!("no_act={no_act:?} burst={burst:?} ended={ended:?} visible={visible}"),
    );
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(false);
    }
    click(&stage, "reset");
    click(&stage, "finish");
    let reduced = hooks::celebration_info(&party);
    r.check(
        "celebration: reduced motion (animations off) shows no confetti",
        reduced == Some((2, false)),
        format!("{reduced:?}"),
    );
    stage.close();
    // Host policy: asset directory and a host fetcher with limits.
    let dir = std::env::temp_dir().join(format!("openui-data-assets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let png = glib::base64_decode(photo_data_uri(40, 20).split_once(',').unwrap().1);
    std::fs::write(dir.join("a.png"), &png).unwrap();
    let pending: Rc<RefCell<Vec<(String, openui_gtk::ImageFetchDone)>>> = Rc::default();
    let p2 = pending.clone();
    let policy = openui_gtk::ImagePolicy::default()
        .with_asset_dir(&dir)
        .with_max_pixels(10_000)
        .with_timeout(Duration::from_millis(300))
        .with_http_fetcher(move |url, done| p2.borrow_mut().push((url.to_string(), done)));
    let stage = Stage::new(600);
    stage.view.register_component("Image", openui_gtk::ImageFactory::new(policy)).unwrap();
    let big = photo_data_uri(200, 100);
    stage.program(&format!(
        "root = Col([a, b, c, d, e])\na = Image(\"a.png\", \"asset\")\nb = Image(\"../../etc/passwd\", \"escape\")\nc = Image(\"{big}\", \"too many pixels\")\nd = Image(\"https://example.com/ok.png\", \"web ok\")\ne = Image(\"https://example.com/slow.png\", \"web slow\")\n"
    ));
    let info = |k: &str| stage.key(&format!("@root/children/@{k}")).and_then(|w| hooks::image_info(&w)).map(|i| i.0);
    let (a, b, c) = (info("a"), info("b"), info("c"));
    // Loading: a still shimmer band (animations are off in this suite), brightest in the middle.
    let shimmer = |k: &str| stage.key(&format!("@root/children/@{k}")).and_then(|w| hooks::image_shimmer(&w, 200, 100));
    let loading_still = shimmer("d");
    let band = loading_still.as_ref().map(|(t, row)| (*t, row[100], row[5], row[195]));
    // Answer the first fetch; leave the second to time out.
    let first = pending.borrow_mut().drain(..1).next();
    if let Some((_, done)) = first {
        done(Ok(png.clone()));
    }
    pump_for(Duration::from_millis(450));
    let (d, e2) = (info("d"), info("e"));
    r.check(
        "image: a web image shows a shimmer band while it loads (still with animations off)",
        band.is_some_and(|(t, mid, l, rt)| t.is_none() && mid > l.saturating_add(20) && mid > rt.saturating_add(20)),
        format!("{band:?}"),
    );
    r.check(
        "image policy: asset dir confined, pixel limit before decode, host fetcher used, timeout leaves placeholder",
        a.as_deref() == Some("Loaded")
            && b.as_deref().is_some_and(|s| s.contains("outside the asset directory"))
            && c.as_deref().is_some_and(|s| s.contains("too many pixels"))
            && d.as_deref() == Some("Loaded")
            && e2.as_deref().is_some_and(|s| s.contains("timed out")),
        format!("{a:?} {b:?} {c:?} {d:?} {e2:?}"),
    );
    stage.close();
    let _ = std::fs::remove_dir_all(&dir);
    // With animations on, the band sweeps (frame times advance) until the photo loads (its own
    // stage with a long fetch timeout, so a slow machine cannot time the fetch out).
    if let Some(st) = gtk::Settings::default() {
        st.set_gtk_enable_animations(true);
    }
    let later: Rc<RefCell<Vec<(String, openui_gtk::ImageFetchDone)>>> = Rc::default();
    let l2 = later.clone();
    let policy = openui_gtk::ImagePolicy::default()
        .with_timeout(Duration::from_secs(30))
        .with_http_fetcher(move |url, done| l2.borrow_mut().push((url.to_string(), done)));
    let stage = Stage::new(600);
    stage.view.register_component("Image", openui_gtk::ImageFactory::new(policy)).unwrap();
    let shimmer = |k: &str| stage.key(&format!("@root/children/@{k}")).and_then(|w| hooks::image_shimmer(&w, 200, 100));
    let info = |k: &str| stage.key(&format!("@root/children/@{k}")).and_then(|w| hooks::image_info(&w)).map(|i| i.0);
    stage.program("root = Col([f])\nf = Image(\"https://example.com/later.png\", \"web later\")\n");
    pump_for(Duration::from_millis(70));
    let t1 = shimmer("f").and_then(|x| x.0);
    let m1 = shimmer("f").map(|x| x.1);
    pump_for(Duration::from_millis(70));
    let t2 = shimmer("f").and_then(|x| x.0);
    let m2 = shimmer("f").map(|x| x.1);
    let last = later.borrow_mut().pop();
    if let Some((_, done)) = last {
        done(Ok(png.clone()));
    }
    pump_for(Duration::from_millis(60));
    let after = shimmer("f").map(|x| x.0);
    if let Some(st) = gtk::Settings::default() {
        st.set_gtk_enable_animations(false);
    }
    r.check(
        "image: with animations on the shimmer moves while loading and stops once loaded",
        t1.zip(t2).is_some_and(|(a, b)| b > a)
            && m1 != m2
            && after == Some(None)
            && info("f").as_deref() == Some("Loaded"),
        format!("{t1:?} {t2:?} after={after:?} {:?}", info("f")),
    );
    stage.close();
    shoot(r, "media", 760, &src);
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    gtk::init().expect("GTK init (run under xvfb-run)");
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(false);
    }
    let mut r = Report { results: Vec::new(), shots: Vec::new() };
    svg_checks(&mut r);
    chart_checks(&mut r);
    table_checks(&mut r);
    markdown_checks(&mut r);
    math_checks(&mut r);
    media_checks(&mut r);

    finish(r);
}

fn finish(r: Report) {
    let failed = r.results.iter().filter(|(_, s, _)| *s == "FAIL").count();
    let passed = r.results.iter().filter(|(_, s, _)| *s == "PASS").count();
    let dir = openui_gtk_tests::fixtures::repo_root().join("artifacts/test-results");
    std::fs::create_dir_all(&dir).unwrap();
    let doc = json!({
        "suite": "gtk-data-widgets",
        "display": std::env::var("DISPLAY").ok(),
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "gtk_runtime_version": format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()),
        "passed": passed, "failed": failed,
        "checks": r.results.iter().map(|(n, s, d)| json!({"check": n, "status": s, "detail": d})).collect::<Vec<_>>(),
        "screenshots": r.shots.iter().map(|f| format!("artifacts/screenshots/data/{f}")).collect::<Vec<_>>(),
    });
    std::fs::write(dir.join("gtk-data-widgets.json"), serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    println!("gtk-data-widgets: {passed} passed, {failed} failed, {} screenshots", r.shots.len());
    if failed > 0 {
        std::process::exit(1);
    }
}
