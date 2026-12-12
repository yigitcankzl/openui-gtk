//! `openui-gtk-run --mcp` end to end under Xvfb, against the real `inventory-mcp` server (a
//! stdio MCP server over a temporary SQLite demo database):
//! - the inventory-restock recording exported to `.oui` renders real DB rows through the MCP
//!   bridge (no tool code in the runner);
//! - a restock driven through the real widgets changes the database (checked before/after
//!   with a separate connection) and the screen shows the server's answer;
//! - the destructive `discontinue_item` (destructiveHint) waits for the runner's dialog: closing
//!   it denies (database unchanged), "Run" approves (database changed);
//! - a tool no server offers keeps the "not provided" banner; `--mcp-allow` narrows the tools;
//! - the binary: `--dump-tree` with `--mcp` (real rows, no server left running afterwards),
//!   argument and start errors, name collisions.
//!
//! Screenshots: `artifacts/screenshots/mcp/`. Results: `artifacts/test-results/mcp-gtk.json`.
//! Needs `target/<profile>/inventory-mcp` (built by `cargo build --workspace`).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use inventory::{Filter, Inventory};
use openui_gtk::Theme;
use openui_gtk_run::mcp_bridge::{self, BridgeOptions, McpBridge, ServerConfig};
use openui_gtk_run::{oui, runner, tool_list};
use serde_json::{Value, json};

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

fn buttons(w: &gtk::Widget, label: &str) -> Vec<gtk::Button> {
    descendants::<gtk::Button>(w).into_iter().filter(|b| texts(b.upcast_ref()).lines().any(|l| l == label)).collect()
}

/// A toplevel window other than `main` that has a button labelled `label` (the alert dialog).
fn dialog_with(main: &gtk::Window, label: &str) -> Option<gtk::Window> {
    let list = gtk::Window::list_toplevels();
    list.into_iter()
        .filter_map(|w| w.downcast::<gtk::Window>().ok())
        .find(|w| w != main && w.is_visible() && !buttons(w.upcast_ref(), label).is_empty())
}

fn save_png(widget: &gtk::Widget, path: &Path) -> Result<(), String> {
    let (w, h) = (widget.width(), widget.height());
    if w <= 0 || h <= 0 {
        return Err(format!("widget has no size ({w}x{h})"));
    }
    let snapshot = gtk::Snapshot::new();
    gtk::WidgetPaintable::new(Some(widget)).snapshot(&snapshot, w as f64, h as f64);
    let node = snapshot.to_node().ok_or("empty snapshot")?;
    let renderer = widget.native().and_then(|n| n.renderer()).ok_or("no renderer")?;
    let texture = renderer.render_texture(node, Some(&gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
    texture.save_to_png(path).map_err(|e| e.to_string())
}

/// `program` as a `.oui` file with the provenance header the Workbench writes.
fn export_recording(id: &str, root: &Path, out: &Path) -> String {
    let rec: Value =
        serde_json::from_str(&std::fs::read_to_string(root.join(format!("recordings/{id}.json"))).unwrap()).unwrap();
    let program: String = rec["chunks"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect();
    let header = oui::Header {
        title: rec["title"].as_str().map(String::from),
        generated_by: Some("mcp_gtk test".into()),
        source: Some(format!("recording {id} (authored fixture, not model output)")),
        tools: tool_list(&program),
        ..Default::default()
    };
    std::fs::write(out, oui::write(&program, Some(&header))).unwrap();
    program
}

/// Processes whose command line mentions `needle`.
fn processes_with(needle: &str) -> Vec<u32> {
    let me = std::process::id();
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()))
        .filter(|pid| *pid != me)
        .filter(|pid| {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            !stat.contains(") Z ")
                && std::fs::read(format!("/proc/{pid}/cmdline"))
                    .is_ok_and(|c| String::from_utf8_lossy(&c).replace('\0', " ").contains(needle))
        })
        .collect()
}

/// The runner surface for `program` with tools from `options`, in a window (what
/// `openui-gtk-run --mcp` builds).
struct Surface {
    run: runner::Runner,
    window: gtk::Window,
    bridge: McpBridge,
}

fn surface(program: &str, options: &BridgeOptions, width: i32, height: i32) -> Surface {
    let bridge = McpBridge::connect(options).expect("inventory-mcp starts");
    let bindings = bridge.plan(program).expect("plan");
    let run = runner::build_with(program, |view| {
        mcp_bridge::set_confirm_dialog(view, &bridge, &bindings);
        bridge.register(view, &bindings)
    });
    let labels: Vec<&str> = bridge.servers().iter().map(|s| s.client.label()).collect();
    run.set_info(&format!("Live data from MCP server {}: {}", labels.join(", "), run.provided_tools().join(", ")));
    let window = gtk::Window::builder().default_width(width).default_height(height).child(&run.root).build();
    window.present();
    Surface { run, window, bridge }
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    gtk::init().expect("gtk init (run under xvfb-run)");
    let mut r = Report(Vec::new());
    let root = std::env::var("OPENUI_REPO_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let shots = root.join("artifacts/screenshots/mcp");
    std::fs::create_dir_all(&shots).unwrap();
    let runner_exe = PathBuf::from(env!("CARGO_BIN_EXE_openui-gtk-run"));
    let server_exe = runner_exe.with_file_name("inventory-mcp");
    r.check(
        "the inventory-mcp server binary is built next to the runner",
        server_exe.is_file(),
        format!("{} (cargo build -p inventory --bin inventory-mcp)", server_exe.display()),
    );
    let tmp = std::env::temp_dir().join(format!("openui-mcp-gtk-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let db_path = tmp.join("stock.sqlite");
    let server = |db: &Path| ServerConfig {
        command: vec![server_exe.to_string_lossy().into_owned(), "--db".into(), db.to_string_lossy().into_owned()],
    };
    let options = BridgeOptions { servers: vec![server(&db_path)], ..Default::default() };

    // 1. Export the recording, render it with tools from the MCP server.
    let restock_oui = tmp.join("inventory-restock.oui");
    let program = export_recording("inventory-restock", &root, &restock_oui);
    let reread = oui::parse(&std::fs::read_to_string(&restock_oui).unwrap());
    r.check(
        "the inventory-restock recording is exported to .oui (header lists its tools) and reads back unchanged",
        reread.program == program
            && reread.header.as_ref().is_some_and(|h| h.tools.contains(&"restock_item (mutation)".to_string())),
        format!("{:?}", reread.header.map(|h| h.tools)),
    );
    let s = surface(&reread.program, &options, 1280, 980);
    let view = s.run.view.clone();
    let loaded = pump_until(Duration::from_secs(10), || {
        view.query_status("items").is_some_and(|q| q.has_result)
            && view.query_status("summary").is_some_and(|q| q.has_result)
    });
    // A second connection to the same file, as the server sees it.
    let db = Inventory::open(&db_path).unwrap();
    let rows = db.list_items(&Filter { status: "all".into(), ..Default::default() }, 12).unwrap();
    let shown = texts(&view.widget());
    let row_names: Vec<&str> = rows.iter().filter_map(|row| row["name"].as_str()).collect();
    r.check(
        "the screen fills with real database rows from the MCP server (all 12 rows of list_items)",
        loaded && rows.len() == 12 && row_names.iter().all(|n| shown.contains(n)) && !s.run.banner_visible(),
        format!("first rows {:?}", &row_names[..3.min(row_names.len())]),
    );
    let summary = db.summary().unwrap();
    let low_badge = format!("{} of {} items need restock", summary["totals"]["low"], summary["totals"]["items"]);
    r.check("stock_summary from the server drives the header badge", shown.contains(&low_badge), low_badge.clone());
    r.check(
        "served tools: list_items, restock_item, stock_summary; no diagnostics; the info line names the server",
        s.run.provided_tools() == ["list_items", "restock_item", "stock_summary"]
            && view.diagnostics().is_empty()
            && s.run.info.text().contains("inventory-mcp"),
        format!("{:?} {:?}", s.run.provided_tools(), view.diagnostics()),
    );

    // 2. Restock through the real widgets.
    let sku = rows[0]["sku"].as_str().unwrap().to_string();
    let name = rows[0]["name"].as_str().unwrap().to_string();
    let (before, moves_before) = (db.on_hand(&sku).unwrap(), db.movement_count().unwrap());
    let category = rows[0]["category"].as_str().unwrap().to_string();
    let category_units = |summary: &Value| {
        summary["categories"]
            .as_array()
            .and_then(|a| a.iter().find(|c| c["category"] == category.as_str()))
            .and_then(|c| c["units"].as_i64())
            .unwrap_or(-1)
    };
    let units_before = category_units(&summary);
    let dropdown = descendants::<gtk::DropDown>(&view.widget())
        .into_iter()
        .find(|d| d.model().is_some_and(|m| m.n_items() as usize == rows.len()));
    if let Some(d) = &dropdown {
        d.set_selected(0);
    }
    pump_until(Duration::from_millis(300), || false);
    let restock = buttons(&view.widget(), "Restock").into_iter().last();
    if let Some(b) = &restock {
        b.emit_clicked();
    }
    let expected = format!("Restocked {name}: {before} → {} units", before + 25);
    let done = pump_until(Duration::from_secs(10), || texts(&view.widget()).contains(&expected));
    let (after, moves_after) = (db.on_hand(&sku).unwrap(), db.movement_count().unwrap());
    r.check(
        "a restock driven through the native Select and Restock button changes the database (+25, one movement)",
        dropdown.is_some() && restock.is_some() && done && after == before + 25 && moves_after == moves_before + 1,
        format!("{sku}: {before} -> {after}, movements {moves_before} -> {moves_after}"),
    );
    let units_after = category_units(&db.summary().unwrap());
    let refreshed = pump_until(Duration::from_secs(10), || {
        texts(&view.widget()).lines().any(|l| l == format!("{units_after} units")) && view.pending_tool_calls() == 0
    });
    r.check(
        "the screen shows the server's answer and the refreshed stock_summary (category units +25)",
        done && refreshed && units_after == units_before + 25,
        format!("{expected}; {category} {units_before} -> {units_after} units"),
    );
    pump_until(Duration::from_millis(400), || false);
    let light = save_png(s.window.upcast_ref(), &shots.join("01-restock-light.png"));
    let _ = view.set_theme(Theme::Dark);
    let settings = gtk::Settings::default().unwrap();
    settings.set_gtk_application_prefer_dark_theme(true);
    pump_until(Duration::from_millis(400), || false);
    let dark = save_png(s.window.upcast_ref(), &shots.join("02-restock-dark.png"));
    settings.set_gtk_application_prefer_dark_theme(false);
    r.check(
        "screenshots: the runner filled with real data, light and dark",
        light.is_ok() && dark.is_ok(),
        format!("{light:?} {dark:?}"),
    );
    s.window.destroy();
    s.bridge.shutdown();
    drop(s);

    // 3. The destructive tool: the editor screen plus one tool no server offers.
    let editor = export_recording("inventory-editor", &root, &tmp.join("inventory-editor.oui"));
    let editor = format!("{editor}\nsupplier = Query(\"supplier_lookup\", {{sku: $sku}}, {{name: \"\"}})\n");
    let s = surface(&editor, &options, 1280, 980);
    let view = s.run.view.clone();
    let target = "TOO-105";
    let loaded = pump_until(Duration::from_secs(10), || {
        view.query_status("item").is_some_and(|q| q.has_result) && view.pending_tool_calls() == 0
    });
    let item_name = db.item(target).unwrap()["name"].as_str().unwrap().to_string();
    r.check(
        "editor: get_item and recent_movements come from the server; supplier_lookup (offered by no server) keeps the not-provided banner",
        loaded
            && texts(&view.widget()).contains(&item_name)
            && s.run.banner_visible()
            && s.run.banner.text().contains("Not provided by this host: supplier_lookup")
            && s.run.missing_tools() == ["supplier_lookup"],
        format!("{} / {:?}", s.run.banner.text(), s.run.missing_tools()),
    );
    let (status_before, moves_before) = (db.item(target).unwrap()["status"].clone(), db.movement_count().unwrap());
    let discontinue = buttons(&view.widget(), "Discontinue").into_iter().next();
    if let Some(b) = &discontinue {
        b.emit_clicked();
    }
    let dialog = Rc::new(RefCell::new(None));
    let d = dialog.clone();
    let asked = pump_until(Duration::from_secs(5), || {
        *d.borrow_mut() = dialog_with(&s.window, "Run");
        d.borrow().is_some()
    });
    let dialog_text = dialog.borrow().as_ref().map(|w| texts(w.upcast_ref())).unwrap_or_default();
    r.check(
        "discontinue_item (destructiveHint) opens a confirmation dialog naming the tool and the server",
        discontinue.is_some()
            && asked
            && dialog_text.contains("Run discontinue_item?")
            && dialog_text.contains("inventory-mcp")
            && dialog_text.contains(target),
        dialog_text.replace('\n', " | "),
    );
    if let Some(w) = dialog.borrow().as_ref() {
        pump_until(Duration::from_millis(300), || false);
        let _ = save_png(w.upcast_ref(), &shots.join("03-confirm-dialog.png"));
        w.close();
    }
    let denied = pump_until(Duration::from_secs(5), || {
        view.diagnostics().iter().any(|d| d.code == "tool-confirmation-denied") && view.pending_tool_calls() == 0
    });
    r.check(
        "closing the dialog without an answer denies: the server is never called, the database is unchanged",
        denied
            && db.item(target).unwrap()["status"] == status_before
            && status_before != json!("discontinued")
            && db.movement_count().unwrap() == moves_before,
        format!("{:?}", view.diagnostics().iter().map(|d| format!("{}: {}", d.code, d.message)).collect::<Vec<_>>()),
    );
    if let Some(b) = &discontinue {
        b.emit_clicked();
    }
    let d = dialog.clone();
    let asked = pump_until(Duration::from_secs(5), || {
        *d.borrow_mut() = dialog_with(&s.window, "Run");
        d.borrow().is_some()
    });
    let run_button = dialog.borrow().as_ref().and_then(|w| buttons(w.upcast_ref(), "Run").into_iter().next());
    if let Some(b) = &run_button {
        b.emit_clicked();
    }
    let changed = pump_until(Duration::from_secs(10), || {
        db.item(target).is_ok_and(|i| i["status"] == "discontinued") && view.pending_tool_calls() == 0
    });
    let shown = texts(&view.widget());
    r.check(
        "after \"Run\" in the dialog the server discontinues the item: the database changed and the screen says so",
        asked
            && run_button.is_some()
            && changed
            && db.on_hand(target).unwrap() == 0
            && db.movement_count().unwrap() == moves_before + 1
            && shown.contains(&format!("{item_name} discontinued")),
        format!("on hand {:?}", db.on_hand(target)),
    );
    pump_until(Duration::from_millis(300), || false);
    let _ = save_png(s.window.upcast_ref(), &shots.join("04-editor-after-confirm-light.png"));
    // Let go of the alert window before its parent goes: GTK 4.14 crashes at exit when a
    // transient window outlives its destroyed parent (seen as a SIGSEGV after the last check).
    drop(run_button);
    dialog.borrow_mut().take();
    pump_until(Duration::from_millis(200), || false);
    s.window.destroy();
    s.bridge.shutdown();
    drop(s);

    // 4. The binary.
    let run = |args: &[&str]| {
        let mut c = Command::new(&runner_exe);
        c.args(args).env_remove("DBUS_SESSION_BUS_ADDRESS");
        c.output().unwrap()
    };
    let mcp_arg = format!("\"{}\" --db \"{}\"", server_exe.display(), db_path.display());
    let tree = tmp.join("tree.txt");
    let fresh = db.list_items(&Filter { status: "all".into(), ..Default::default() }, 12).unwrap();
    let out = run(&["--dump-tree", tree.to_str().unwrap(), "--mcp", &mcp_arg, restock_oui.to_str().unwrap()]);
    let summary: Value =
        String::from_utf8_lossy(&out.stdout).lines().find_map(|l| serde_json::from_str(l).ok()).unwrap_or(Value::Null);
    let labels: Vec<&str> =
        summary["labels"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let left = processes_with(db_path.to_str().unwrap());
    r.check(
        "openui-gtk-run --dump-tree --mcp \"inventory-mcp --db FILE\" FILE.oui: real rows, three tools served, no diagnostics",
        out.status.success()
            && summary["settled"] == json!(true)
            && summary["provided_tools"] == json!(["list_items", "restock_item", "stock_summary"])
            && summary["mcp"]["servers"][0]["server_name"] == json!("inventory-mcp")
            && summary["diagnostics"] == json!([])
            && fresh.iter().filter_map(|row| row["name"].as_str()).all(|n| labels.contains(&n)),
        format!("exit {:?}; {}", out.status.code(), String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")),
    );
    r.check("no inventory-mcp process is left running after the runner exits", left.is_empty(), format!("{left:?}"));
    let out = run(&[
        "--dump-tree",
        tree.to_str().unwrap(),
        "--mcp",
        &mcp_arg,
        "--mcp-allow",
        "list_items",
        restock_oui.to_str().unwrap(),
    ]);
    let summary: Value =
        String::from_utf8_lossy(&out.stdout).lines().find_map(|l| serde_json::from_str(l).ok()).unwrap_or(Value::Null);
    r.check(
        "--mcp-allow list_items: only that tool is served; stock_summary falls back to not provided",
        out.status.success()
            && summary["provided_tools"] == json!(["list_items"])
            && summary["missing_tools"].as_array().is_some_and(|m| m.contains(&json!("stock_summary"))),
        summary["missing_tools"].to_string(),
    );
    let out = run(&["--mcp", &mcp_arg, "--mcp", &mcp_arg, restock_oui.to_str().unwrap()]);
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    r.check(
        "two --mcp servers offering the same tool: exit 1 with a clear message (no window)",
        out.status.code() == Some(1)
            && err.contains("is offered by more than one MCP server (inventory-mcp, inventory-mcp#2)"),
        err.lines().last().unwrap_or("").to_string(),
    );
    let out = run(&["--mcp", "/nonexistent/server --flag", restock_oui.to_str().unwrap()]);
    let missing = String::from_utf8_lossy(&out.stderr).to_string();
    let out2 = run(&["--mcp-allow", "x", restock_oui.to_str().unwrap()]);
    let out3 = run(&["--mcp", "'unterminated", restock_oui.to_str().unwrap()]);
    r.check(
        "start and argument errors: a missing server exits 1 naming it; --mcp-allow without --mcp and bad quoting exit 2",
        out.status.code() == Some(1)
            && missing.contains("cannot start MCP server")
            && out2.status.code() == Some(2)
            && out3.status.code() == Some(2),
        missing.lines().last().unwrap_or("").to_string(),
    );
    let after_all = processes_with(db_path.to_str().unwrap());
    r.check("nothing left running at the end", after_all.is_empty(), format!("{after_all:?}"));
    drop(db);
    let _ = std::fs::remove_dir_all(&tmp);

    let passed = r.0.iter().filter(|c| c.1).count();
    let failed = r.0.len() - passed;
    let doc = json!({
        "suite": "mcp-gtk", "passed": passed, "failed": failed, "skipped": 0,
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "screenshots": ["01-restock-light.png", "02-restock-dark.png", "03-confirm-dialog.png", "04-editor-after-confirm-light.png"],
        "checks": r.0.iter().map(|(n, ok, d)| json!({"check": n, "status": if *ok {"PASS"} else {"FAIL"}, "detail": d})).collect::<Vec<_>>(),
    });
    std::fs::write(
        root.join("artifacts/test-results/mcp-gtk.json"),
        serde_json::to_string_pretty(&doc).unwrap() + "\n",
    )
    .unwrap();
    println!("mcp-gtk: {passed} passed, {failed} failed");
    if failed > 0 {
        std::process::exit(1);
    }
}
