//! The sales and ops programs through real GTK widgets and the real demo store: the
//! dashboard's KPI cards, chart and table show the DB's numbers, the range SegmentedControl
//! re-queries, the incident board's Acknowledge button writes the alert and its event row in
//! one transaction (before/after read back from SQLite) and the board updates, a reopened
//! store keeps the write, and `sales-mcp` serves the same tools over MCP stdio (initialize,
//! tools/list, a read and an acknowledge that lands in the DB). Writes
//! `artifacts/test-results/sales-gtk.json`.

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, ViewOptions};
use sales::{PROGRAMS, SharedStore, Store};
use serde_json::{Value, json};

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

fn descendants<T: IsA<gtk::Widget>>(w: &gtk::Widget) -> Vec<T> {
    let mut out = Vec::new();
    if let Some(t) = w.downcast_ref::<T>() {
        out.push(t.clone());
    }
    let mut c = w.first_child();
    while let Some(child) = c {
        out.extend(descendants::<T>(&child));
        c = child.next_sibling();
    }
    out
}

/// Label texts under `w` that are on screen (mapped), one per line.
fn texts(w: &gtk::Widget) -> String {
    descendants::<gtk::Label>(w)
        .iter()
        .filter(|l| l.is_mapped())
        .map(|l| l.text().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn has_line(w: &gtk::Widget, line: &str) -> bool {
    texts(w).lines().any(|l| l == line)
}

fn buttons(w: &gtk::Widget, label: &str) -> Vec<gtk::Button> {
    descendants::<gtk::Button>(w)
        .into_iter()
        .filter(|b| b.is_mapped() && texts(b.upcast_ref()).lines().any(|l| l == label))
        .collect()
}

/// The widget mounted for statement `id`.
fn widget_of(view: &OpenUiView, id: &str) -> Option<gtk::Widget> {
    fn walk(n: &openui_gtk::RenderNode, id: &str) -> Option<String> {
        if n.statement.as_deref() == Some(id) {
            return Some(n.key.to_string());
        }
        n.children().into_iter().find_map(|c| walk(c.node, id))
    }
    view.widget_for_key(&walk(&view.render_tree()?, id)?)
}

fn settled(view: &OpenUiView, source: &str) -> bool {
    view.pending_tool_calls() == 0
        && !view.render_scheduled()
        && source
            .lines()
            .filter(|l| l.contains(" = Query("))
            .filter_map(|l| l.split(" = ").next())
            .all(|q| view.query_status(q).is_some_and(|s| s.has_result && !s.loading))
}

/// Labels under statement `id` that are ellipsized or broken over more than one line, at
/// every view width from 640 to 1280 px (the hero windows, the Workbench's center panel at
/// 1480x920 and 1920x1080, and the test window) and at font scales 1.0 and 1.25 (the
/// desktop's large-text setting). KPI values, delta badges and captions must stay whole.
fn broken_labels(window: &gtk::Window, view: &OpenUiView, id: &str) -> Vec<String> {
    let settings = gtk::Settings::default().unwrap();
    let dpi = settings.gtk_xft_dpi();
    let (width, height) = window.default_size();
    let widget = view.widget();
    let mut out = Vec::new();
    for scale in [1.0, 1.25] {
        settings.set_gtk_xft_dpi((96.0 * 1024.0 * scale) as i32);
        for w in (640..=1280).step_by(20) {
            window.set_default_size(w, height);
            pump_until(Duration::from_secs(2), || widget.width() == w);
            pump_until(Duration::from_millis(30), || false);
            if widget.width() != w {
                out.push(format!("the view is {} px, not {w}", widget.width()));
            }
            let Some(root) = widget_of(view, id) else {
                out.push(format!("no statement {id}"));
                continue;
            };
            for l in descendants::<gtk::Label>(&root).iter().filter(|l| l.is_mapped()) {
                let layout = l.layout();
                if layout.is_ellipsized() || layout.line_count() > 1 {
                    out.push(format!("{w} px x{scale}: {:?}", l.text().as_str()));
                }
            }
        }
    }
    settings.set_gtk_xft_dpi(dpi);
    window.set_default_size(width, height);
    pump_until(Duration::from_secs(2), || widget.width() == width);
    out
}

fn codes(view: &OpenUiView) -> Vec<String> {
    view.diagnostics().iter().map(|d| d.code.clone()).collect()
}

fn state(view: &OpenUiView, key: &str) -> Value {
    view.state_snapshot().get(key).cloned().unwrap_or(Value::Null)
}

fn repo_root() -> PathBuf {
    std::env::var_os("OPENUI_REPO_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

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

fn new_view(store: &SharedStore) -> OpenUiView {
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    sales::register_tools(&view, store).unwrap();
    view
}

fn program(id: &str) -> &'static str {
    PROGRAMS.iter().find(|p| p.0 == id).map(|p| p.3).unwrap()
}

/// A JSON-RPC session with a `sales-mcp` child over stdio.
struct Mcp {
    child: std::process::Child,
    out: BufReader<std::process::ChildStdout>,
    next: i64,
}

impl Mcp {
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let msg = json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params});
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or(Value::Null)
    }
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    gtk::init().expect("GTK init (run under xvfb-run)");
    // Motion off: widgets settle at once (gtk_motion covers motion).
    openui_gtk::set_default_motion(false);
    // Charts settle at once (no grow-in) so every check sees final values.
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    let mut r = Report(Vec::new());
    let path = std::env::temp_dir().join(format!("openui-sales-gtk-{}.sqlite", std::process::id()));
    let cleanup = |p: &PathBuf| {
        for s in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{s}", p.display()));
        }
    };
    cleanup(&path);
    let store: SharedStore = Rc::new(RefCell::new(Store::open(&path).unwrap()));

    let window = gtk::Window::builder().default_width(1240).default_height(1300).build();
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).build();
    window.set_child(Some(&scroller));
    window.present();
    let show = |view: &OpenUiView| scroller.set_child(Some(&view.widget()));

    // 1. Sales dashboard: KPI cards, chart and table carry the DB's numbers.
    let sales_src = program("sales-dashboard");
    let view = new_view(&store);
    show(&view);
    view.set_program(sales_src).unwrap();
    let loaded = pump_until(Duration::from_secs(10), || settled(&view, sales_src));
    let overview = store.borrow().sales_overview("12m").unwrap();
    let kpi_values: Vec<String> =
        overview["kpis"].as_array().unwrap().iter().map(|k| k["value"].as_str().unwrap().to_string()).collect();
    let kpis_ok = pump_until(Duration::from_secs(5), || kpi_values.iter().all(|v| has_line(&view.widget(), v)));
    r.check(
        "sales: the four KPI cards show the DB's 52-week totals",
        loaded && kpi_values.len() == 4 && kpis_ok,
        kpi_values.join(", "),
    );
    let native =
        |v: &OpenUiView, class: &str| descendants::<gtk::Widget>(&v.widget()).iter().any(|w| w.has_css_class(class));
    r.check(
        "sales: Chart and Table render natively with no diagnostics",
        native(&view, "openui-chart") && native(&view, "openui-table") && codes(&view).is_empty(),
        format!("{:?}", codes(&view)),
    );
    let top = store.borrow().top_products("12m", 7).unwrap();
    let names: Vec<&str> = top.iter().filter_map(|p| p["name"].as_str()).collect();
    r.check(
        "sales: the table lists the DB's top products by revenue",
        names.len() == 7 && names.iter().all(|n| has_line(&view.widget(), n)),
        names.join(", "),
    );
    let broken = broken_labels(&window, &view, "kpis");
    r.check(
        "sales: no KPI value, delta badge or caption is ellipsized or wrapped at 640-1280 px, font x1 and x1.25",
        broken.is_empty(),
        format!("{} broken: {}", broken.len(), broken.iter().take(6).cloned().collect::<Vec<_>>().join("; ")),
    );
    let regions = store.borrow().revenue_by_region("12m").unwrap();
    let leader = regions["leader"].as_str().unwrap_or("?").to_string();
    r.check(
        "sales: the region card names the DB's leading region",
        texts(&view.widget()).contains(&format!("{leader} leads")),
        leader,
    );

    // 2. The range SegmentedControl re-queries every card.
    let short = store.borrow().sales_overview("3m").unwrap();
    let short_revenue = short["kpis"][0]["value"].as_str().unwrap().to_string();
    let clicked = widget_of(&view, "header")
        .and_then(|h| {
            descendants::<gtk::ToggleButton>(&h).into_iter().find(|t| t.label().as_deref() == Some("13 weeks"))
        })
        .map(|t| t.emit_clicked())
        .is_some();
    let requeried =
        pump_until(Duration::from_secs(5), || settled(&view, sales_src) && has_line(&view.widget(), &short_revenue));
    r.check(
        "sales: the 13 weeks segment sets $range and the KPIs re-query",
        clicked && requeried && state(&view, "$range") == "3m" && short_revenue != kpi_values[0],
        format!("{} -> {short_revenue}", kpi_values[0]),
    );
    scroller.set_child(None::<&gtk::Widget>);
    drop(view);

    // 3. Incident board: services, KPIs and alerts from the DB.
    let ops_src = program("ops-board");
    let view = new_view(&store);
    show(&view);
    view.set_program(ops_src).unwrap();
    let loaded = pump_until(Duration::from_secs(10), || settled(&view, ops_src));
    let ops = store.borrow().ops_overview().unwrap();
    let services: Vec<String> =
        ops["services"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
    r.check(
        "ops: every service card and the healthy count come from the DB, no diagnostics",
        loaded
            && services.iter().all(|s| has_line(&view.widget(), s))
            && has_line(&view.widget(), ops["totals"]["healthy_label"].as_str().unwrap())
            && codes(&view).is_empty(),
        format!("{} services, {:?}", services.len(), codes(&view)),
    );
    let broken = broken_labels(&window, &view, "kpis");
    r.check(
        "ops: no KPI value, badge or caption is ellipsized or wrapped at 640-1280 px, font x1 and x1.25",
        broken.is_empty(),
        format!("{} broken: {}", broken.len(), broken.iter().take(6).cloned().collect::<Vec<_>>().join("; ")),
    );
    let open = store.borrow().list_alerts("open").unwrap();
    let acks = buttons(&view.widget(), "Acknowledge");
    r.check(
        "ops: one Acknowledge button per open alert",
        !open.is_empty() && acks.len() == open.len(),
        format!("{} open, {} buttons", open.len(), acks.len()),
    );

    // 4. Acknowledge writes the alert and its event row, and the board follows.
    let first = open[0]["id"].as_str().unwrap().to_string();
    let events = store.borrow().alert_event_count().unwrap();
    let before = store.borrow().alert_status(&first).unwrap();
    if let Some(b) = acks.first() {
        b.emit_clicked();
    }
    let written = pump_until(Duration::from_secs(5), || store.borrow().alert_status(&first).unwrap() == "acknowledged");
    let updated = pump_until(Duration::from_secs(5), || {
        settled(&view, ops_src)
            && buttons(&view.widget(), "Acknowledge").len() + 1 == open.len()
            && texts(&view.widget()).contains(&format!("{first} acknowledged"))
            && has_line(&view.widget(), &(open.len() - 1).to_string())
    });
    r.check(
        "ops: Acknowledge writes the alert (before/after) and one event row",
        written && before == "open" && store.borrow().alert_event_count().unwrap() == events + 1,
        format!("{first}: {before} -> {}", store.borrow().alert_status(&first).unwrap()),
    );
    r.check(
        "ops: the board re-queries: one button fewer, the open count drops, the result shows",
        updated && state(&view, "$pick") == first.as_str(),
        format!("{} buttons left", buttons(&view.widget(), "Acknowledge").len()),
    );
    let again = store.borrow_mut().acknowledge_alert(&first, "");
    r.check(
        "ops: acknowledging the same alert twice is a conflict and writes nothing",
        again.as_ref().is_err_and(|e| e.code == "conflict")
            && store.borrow().alert_event_count().unwrap() == events + 1,
        format!("{:?}", again.err().map(|e| e.message)),
    );
    scroller.set_child(None::<&gtk::Widget>);
    drop(view);

    // 5. Restart: a reopened store on the same file keeps the write.
    drop(store);
    let reopened = Store::open(&path).unwrap();
    r.check(
        "restart: a reopened store still has the acknowledged alert and its event",
        reopened.alert_status(&first).unwrap() == "acknowledged" && reopened.alert_event_count().unwrap() == events + 1,
        "",
    );

    // 6. sales-mcp over stdio: the same tools, served to any MCP client.
    let mut child = Command::new(env!("CARGO_BIN_EXE_sales-mcp"))
        .args(["--db", path.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let out = BufReader::new(child.stdout.take().unwrap());
    let mut mcp = Mcp { child, out, next: 0 };
    let init = mcp.call("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "sales-gtk", "version": "0"}}));
    r.check(
        "mcp: initialize answers as sales-mcp",
        init["result"]["serverInfo"]["name"] == "sales-mcp",
        init["result"]["protocolVersion"].to_string(),
    );
    let listed = mcp.call("tools/list", json!({}));
    let mut served: Vec<String> = listed["result"]["tools"]
        .as_array()
        .map(|a| a.iter().filter_map(|t| t["name"].as_str().map(String::from)).collect())
        .unwrap_or_default();
    served.sort();
    let mut expected = sales::tool_names();
    expected.sort();
    r.check("mcp: tools/list serves every sales tool", served == expected && served.len() == 7, served.join(", "));
    let read = mcp.call("tools/call", json!({"name": "ops_overview", "arguments": {}}));
    r.check(
        "mcp: ops_overview over MCP matches the DB (one alert fewer open)",
        read["result"]["structuredContent"]["totals"]["open_alerts"] == json!(open.len() - 1),
        read["result"]["structuredContent"]["totals"]["open_alerts"].to_string(),
    );
    let second = open[1]["id"].as_str().unwrap().to_string();
    let acked =
        mcp.call("tools/call", json!({"name": "acknowledge_alert", "arguments": {"id": second, "note": "from MCP"}}));
    r.check(
        "mcp: acknowledge_alert over MCP writes the DB",
        acked["result"]["isError"] == false
            && reopened.alert_status(&second).unwrap() == "acknowledged"
            && reopened.alert_event_count().unwrap() == events + 2,
        format!("{second}: {}", reopened.alert_status(&second).unwrap()),
    );
    drop(mcp.child.stdin.take());
    let exited = mcp.child.wait().is_ok_and(|s| s.success());
    r.check("mcp: the server exits cleanly when stdin closes", exited, "");
    window.destroy();
    drop(reopened);
    cleanup(&path);

    let passed = r.0.iter().filter(|c| c.1).count();
    let failed = r.0.len() - passed;
    let doc = json!({
        "suite": "sales-gtk", "passed": passed, "failed": failed, "skipped": 0,
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "provenance": sales::PROVENANCE,
        "checks": r.0.iter().map(|(n, ok, d)| json!({"check": n, "status": if *ok {"PASS"} else {"FAIL"}, "detail": d})).collect::<Vec<_>>(),
    });
    let out = repo_root().join("artifacts/test-results/sales-gtk.json");
    std::fs::write(&out, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    println!("sales-gtk: {passed} passed, {failed} failed");
    if failed > 0 {
        std::process::exit(1);
    }
}
