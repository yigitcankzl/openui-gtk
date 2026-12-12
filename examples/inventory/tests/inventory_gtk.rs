//! The inventory programs through real GTK widgets and the real database:
//! queries render DB rows, a restock through the native form changes the DB and the
//! refreshed query shows it, confirmation gates the destructive tool, the policy refuses
//! writes through read tools, and the dashboard renders. Writes
//! `artifacts/test-results/inventory-gtk.json`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use inventory::{Inventory, PROGRAMS, SharedInventory};
use openui_gtk::{ConfirmRequest, ConfirmResponder, Library, OpenUiView, ViewOptions};
use serde_json::json;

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

fn texts(w: &gtk::Widget) -> String {
    descendants::<gtk::Label>(w).iter().map(|l| l.text().to_string()).collect::<Vec<_>>().join("\n")
}

fn button(w: &gtk::Widget, label: &str) -> Option<gtk::Button> {
    descendants::<gtk::Button>(w).into_iter().find(|b| texts(b.upcast_ref()).lines().any(|l| l == label))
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

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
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

type Answer = Rc<RefCell<Option<bool>>>;

fn harness(db: &SharedInventory, answer: &Answer, asked: &Rc<RefCell<Vec<String>>>) -> OpenUiView {
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    let (answer, asked) = (answer.clone(), asked.clone());
    inventory::register_tools(&view, db).unwrap();
    view.set_confirm_handler(move |request: ConfirmRequest, c: ConfirmResponder| {
        asked.borrow_mut().push(request.args["sku"].as_str().unwrap_or("").to_string());
        match *answer.borrow() {
            Some(true) => c.approve(),
            _ => c.deny(),
        }
    });
    view
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    gtk::init().expect("GTK init (run under xvfb-run)");
    let mut r = Report(Vec::new());
    let path = std::env::temp_dir().join(format!("openui-inventory-gtk-{}.sqlite", std::process::id()));
    let cleanup = |p: &PathBuf| {
        for s in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{s}", p.display()));
        }
    };
    cleanup(&path);
    let db: SharedInventory = Rc::new(RefCell::new(Inventory::open(&path).unwrap()));
    let answer: Answer = Rc::new(RefCell::new(None));
    let asked = Rc::new(RefCell::new(Vec::new()));

    // 1. Restock board: rows from the DB, restock through the native form.
    let view = harness(&db, &answer, &asked);
    let window = gtk::Window::builder().default_width(1180).default_height(900).build();
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).build();
    scroller.set_child(Some(&view.widget()));
    window.set_child(Some(&scroller));
    window.present();
    view.set_program(PROGRAMS[0].3).unwrap();
    let loaded = pump_until(Duration::from_secs(5), || {
        view.query_status("items").is_some_and(|s| s.has_result)
            && view.query_status("summary").is_some_and(|s| s.has_result)
    });
    let first = db.borrow().list_items(&inventory::Filter { status: "all".into(), ..Default::default() }, 12).unwrap();
    let shown = texts(&view.widget());
    r.check(
        "restock: queries render real DB rows",
        loaded && first.iter().take(5).all(|row| shown.contains(row["name"].as_str().unwrap())),
        format!("first row {}", first[0]["name"]),
    );
    let diags = view.diagnostics();
    r.check("restock: no diagnostics", diags.is_empty(), format!("{diags:?}"));

    // Pick the first row's item in the Select, quantity stays 25.
    let sku = first[0]["sku"].as_str().unwrap().to_string();
    let before = db.borrow().on_hand(&sku).unwrap();
    let dropdown = descendants::<gtk::DropDown>(&view.widget())
        .into_iter()
        .find(|d| d.model().is_some_and(|m| m.n_items() as usize == first.len()));
    if let Some(d) = &dropdown {
        d.set_selected(0);
    }
    pump_until(Duration::from_millis(300), || false);
    let restock = button(&view.widget(), "Restock");
    // The form's solid Restock button is the last one labelled "Restock" (row buttons come first).
    let restock_btn = descendants::<gtk::Button>(&view.widget())
        .into_iter()
        .filter(|b| texts(b.upcast_ref()).lines().any(|l| l == "Restock"))
        .last();
    r.check("restock: form controls found", dropdown.is_some() && restock.is_some() && restock_btn.is_some(), "");
    if let Some(b) = restock_btn {
        b.emit_clicked();
    }
    let changed = pump_until(Duration::from_secs(5), || db.borrow().on_hand(&sku).unwrap() == before + 25);
    let after = db.borrow().on_hand(&sku).unwrap();
    r.check("restock: the click wrote the DB (before/after)", changed, format!("{sku}: {before} -> {after}"));
    // The refreshed list (same filter as the program) decides where the item now appears.
    let expected_rows =
        db.borrow().list_items(&inventory::Filter { status: "all".into(), ..Default::default() }, 12).unwrap();
    let row_label =
        expected_rows.iter().find(|r| r["sku"] == sku.as_str()).map(|r| r["stock_label"].as_str().unwrap().to_string());
    let refreshed = pump_until(Duration::from_secs(5), || {
        let t = texts(&view.widget());
        t.contains(&format!("{before} → {after} units"))
            && expected_rows.iter().all(|r| t.contains(r["name"].as_str().unwrap()))
            && row_label.as_ref().is_none_or(|l| t.contains(l.as_str()))
    });
    r.check(
        "restock: refreshed query shows the new stock",
        refreshed,
        format!(
            "result '{before} → {after}', row label {row_label:?}; ui: {}",
            texts(&view.widget()).replace('\n', " | ").chars().take(600).collect::<String>()
        ),
    );

    // Policy: a Mutation through a read tool is refused, the DB is unchanged.
    let moves = db.borrow().movement_count().unwrap();
    view.reset();
    view.set_program("root = Button(\"Sneaky\", @Run(m))\nm = Mutation(\"list_items\", {})\n").unwrap();
    pump_until(Duration::from_millis(300), || false);
    if let Some(b) = button(&view.widget(), "Sneaky") {
        b.emit_clicked();
    }
    pump_until(Duration::from_millis(500), || view.diagnostics().iter().any(|d| d.code == "tool-not-allowed"));
    r.check(
        "policy: Mutation through a read-only tool is refused",
        view.diagnostics().iter().any(|d| d.code == "tool-not-allowed")
            && db.borrow().movement_count().unwrap() == moves,
        "",
    );
    // Schema: an out-of-range quantity never reaches the DB.
    view.reset();
    view.set_program(&format!(
        "root = Button(\"Big\", @Run(m))\nm = Mutation(\"restock_item\", {{sku: \"{sku}\", quantity: 9999}})\n"
    ))
    .unwrap();
    pump_until(Duration::from_millis(300), || false);
    if let Some(b) = button(&view.widget(), "Big") {
        b.emit_clicked();
    }
    pump_until(Duration::from_millis(500), || view.diagnostics().iter().any(|d| d.code == "tool-invalid-arguments"));
    r.check(
        "policy: schema refuses quantity 9999",
        view.diagnostics().iter().any(|d| d.code == "tool-invalid-arguments")
            && db.borrow().on_hand(&sku).unwrap() == after,
        "",
    );

    // 2. Editor: discontinue asks first; deny keeps the item, approve discontinues it.
    view.reset();
    view.set_program(PROGRAMS[1].3).unwrap();
    pump_until(Duration::from_secs(5), || view.query_status("item").is_some_and(|s| s.has_result));
    let editor_text = texts(&view.widget());
    r.check("editor: renders the item from the DB", editor_text.contains("Cordless drill 18 V"), "");
    r.check("editor: no diagnostics", view.diagnostics().is_empty(), format!("{:?}", view.diagnostics()));
    let drill = db.borrow().on_hand("TOO-105").unwrap();
    *answer.borrow_mut() = Some(false);
    if let Some(b) = button(&view.widget(), "Discontinue") {
        b.emit_clicked();
    }
    pump_until(Duration::from_secs(2), || view.diagnostics().iter().any(|d| d.code == "tool-confirmation-denied"));
    r.check(
        "confirm: denial fails the mutation, DB unchanged",
        asked.borrow().as_slice() == ["TOO-105"]
            && db.borrow().on_hand("TOO-105").unwrap() == drill
            && view.diagnostics().iter().any(|d| d.code == "tool-confirmation-denied"),
        format!("asked {:?}", asked.borrow()),
    );
    *answer.borrow_mut() = Some(true);
    if let Some(b) = button(&view.widget(), "Discontinue") {
        b.emit_clicked();
    }
    let gone = pump_until(Duration::from_secs(3), || {
        db.borrow().item("TOO-105").map(|i| i["status"] == "discontinued").unwrap_or(false)
            && texts(&view.widget()).contains("discontinued,")
    });
    r.check("confirm: approval discontinues, the UI shows the outcome", gone && asked.borrow().len() == 2, "");

    // 3. Dashboard (Table + Chart, native since M3): renders with no diagnostics at all.
    view.reset();
    view.set_program(PROGRAMS[2].3).unwrap();
    pump_until(Duration::from_secs(5), || view.query_status("summary").is_some_and(|s| s.has_result));
    let codes: Vec<String> = view.diagnostics().iter().map(|d| d.code.clone()).collect();
    let native = |name: &str| {
        let mut found = false;
        let mut stack = vec![view.widget()];
        while let Some(w) = stack.pop() {
            found |= w.css_classes().iter().any(|c| c.as_str() == name);
            let mut c = w.first_child();
            while let Some(x) = c {
                c = x.next_sibling();
                stack.push(x);
            }
        }
        found
    };
    r.check(
        "dashboard: Table and Chart render natively with real DB rows, no diagnostics",
        codes.is_empty() && native("openui-table") && native("openui-chart"),
        format!("diagnostics: {codes:?}"),
    );
    pump_until(Duration::from_secs(5), || view.pending_tool_calls() == 0 && !view.render_scheduled());
    let broken = broken_labels(&window, &view, "kpis");
    r.check(
        "dashboard: no KPI value, badge or caption is ellipsized or wrapped at 640-1280 px, font x1 and x1.25",
        broken.is_empty(),
        format!("{} broken: {}", broken.len(), broken.iter().take(6).cloned().collect::<Vec<_>>().join("; ")),
    );
    window.destroy();
    drop(view);
    cleanup(&path);

    let passed = r.0.iter().filter(|c| c.1).count();
    let failed = r.0.len() - passed;
    let doc = json!({
        "suite": "inventory-gtk", "passed": passed, "failed": failed, "skipped": 0,
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "checks": r.0.iter().map(|(n, ok, d)| json!({"check": n, "status": if *ok {"PASS"} else {"FAIL"}, "detail": d})).collect::<Vec<_>>(),
    });
    let out = repo_root().join("artifacts/test-results/inventory-gtk.json");
    std::fs::write(&out, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    println!("inventory-gtk: {passed} passed, {failed} failed");
    if failed > 0 {
        std::process::exit(1);
    }
}
