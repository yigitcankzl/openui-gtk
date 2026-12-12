//! GTK suite for the system inspector (run under Xvfb): every authored program renders real
//! `/proc` data with zero diagnostics, the process search binding re-queries, every system tool
//! refuses a `Mutation`, and one screenshot per program goes to `artifacts/screenshots/system/`.
//! Results: `artifacts/test-results/system-gtk.json`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, ViewOptions};
use serde_json::json;
use system::procfs;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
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

fn pump_for(d: Duration) {
    pump_until(d, || false);
}

fn find_all<T: IsA<gtk::Widget>>(w: &gtk::Widget, out: &mut Vec<T>) {
    if let Some(t) = w.downcast_ref::<T>() {
        out.push(t.clone());
    }
    let mut c = w.first_child();
    while let Some(child) = c {
        find_all(&child, out);
        c = child.next_sibling();
    }
}

/// Visible label texts under `w`.
fn texts(w: &gtk::Widget) -> Vec<String> {
    let mut labels: Vec<gtk::Label> = Vec::new();
    find_all(w, &mut labels);
    labels.into_iter().filter(|l| l.is_drawable()).map(|l| l.text().to_string()).collect()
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

/// The statement ids of the program's queries.
fn query_ids(source: &str) -> Vec<&str> {
    source.lines().filter(|l| l.contains(" = Query(")).filter_map(|l| l.split(" = ").next()).collect()
}

fn queries_done(view: &OpenUiView, source: &str) -> bool {
    view.pending_tool_calls() == 0
        && query_ids(source).iter().all(|q| view.query_status(q).is_some_and(|s| s.has_result && !s.loading))
}

fn codes(view: &OpenUiView) -> Vec<String> {
    view.diagnostics().iter().map(|d| format!("{}: {}", d.code, d.message)).collect()
}

struct Report(Vec<(String, &'static str, String)>);

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        let status = if ok { "PASS" } else { "FAIL" };
        println!("{status} {name}{}", if detail.is_empty() { String::new() } else { format!(" -- {detail}") });
        self.0.push((name.to_string(), status, detail));
    }

    fn finish(self, extra: serde_json::Value) {
        let failed = self.0.iter().filter(|r| r.1 == "FAIL").count();
        let passed = self.0.len() - failed;
        let dir = repo_root().join("artifacts/test-results");
        std::fs::create_dir_all(&dir).unwrap();
        let doc = json!({
            "suite": "system-gtk",
            "display": std::env::var("DISPLAY").ok(),
            "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
            "gtk_runtime_version": format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()),
            "passed": passed, "failed": failed, "skipped": 0,
            "extra": extra,
            "checks": self.0.iter().map(|(n, s, d)| json!({"check": n, "status": s, "detail": d})).collect::<Vec<_>>(),
        });
        std::fs::write(dir.join("system-gtk.json"), serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
        println!("system-gtk: {passed} passed, {failed} failed");
        if failed > 0 {
            std::process::exit(1);
        }
    }
}

/// Saves the window's region of the X display (no window manager under Xvfb: top-left).
fn capture(window: &gtk::Window, rel_path: &str) -> bool {
    let Ok(display) = std::env::var("DISPLAY") else { return false };
    pump_for(Duration::from_millis(400));
    let path = repo_root().join(rel_path);
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let size = format!("{}x{}", window.width().max(1), window.height().max(1));
    std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "x11grab", "-draw_mouse", "0", "-video_size", &size])
        .args(["-i", &format!("{display}+0,0"), "-frames:v", "1"])
        .arg(&path)
        .status()
        .is_ok_and(|s| s.success())
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        // Xvfb has no GL; the Cairo renderer is the honest headless choice.
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    gtk::init().expect("GTK init (run under xvfb-run)");
    let mut r = Report(Vec::new());

    // Expected values read independently of the tools.
    let cores = read("/proc/cpuinfo").lines().filter(|l| l.starts_with("processor")).count();
    let mem_total = procfs::parse_meminfo(&read("/proc/meminfo")).get("MemTotal").copied().unwrap_or(0);
    let mounts = procfs::parse_block_mounts(&read("/proc/mounts"));
    let own_comm = procfs::parse_pid_stat(&read("/proc/self/stat")).map(|p| p.comm).unwrap_or_default();

    let window = gtk::Window::builder().title("System inspector").default_width(1100).default_height(900).build();
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).build();
    window.set_child(Some(&scroller));
    window.present();
    let mut shots = Vec::new();

    for (id, title, source) in system::PROGRAMS {
        let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
        system::register_tools(&view).unwrap();
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.set_margin_top(24);
        page.set_margin_bottom(24);
        page.set_margin_start(24);
        page.set_margin_end(24);
        page.append(&view.widget());
        scroller.set_child(Some(&page));
        let set = view.set_program(source);
        let done = pump_until(Duration::from_secs(10), || queries_done(&view, source));
        pump_for(Duration::from_millis(300));
        r.check(
            &format!("{id}: program sets and every query resolves"),
            set.is_ok() && done && !query_ids(source).is_empty(),
            format!("queries={:?}", query_ids(source)),
        );
        let diags = codes(&view);
        r.check(&format!("{id}: zero diagnostics after the queries resolve"), diags.is_empty(), format!("{diags:?}"));

        let t = texts(&view.widget());
        let has = |s: &str| t.iter().any(|x| x.contains(s));
        match *id {
            "overview" => {
                let want_cores = format!("{cores} logical cores");
                let want_mem = format!("of {}", procfs::format_bytes(mem_total));
                r.check(
                    "overview: shows the real core count and memory total (no host name)",
                    cores > 0 && has(&want_cores) && has(&want_mem),
                    format!("want {want_cores:?} and {want_mem:?}"),
                );
                let core_badges = t.iter().filter(|x| x.starts_with("CPU ") && x[4..].parse::<u32>().is_ok()).count();
                r.check("overview: one per-core cell per logical core", core_badges == cores, format!("{core_badges}"));
            }
            "processes" => {
                let rows = t.iter().filter(|x| x.starts_with("PID ")).count();
                r.check("processes: the default limit shows 15 rows", rows == 15, format!("rows={rows}"));
                let mut entries: Vec<gtk::Entry> = Vec::new();
                if let Some(w) = widget_of(&view, "search") {
                    find_all(&w, &mut entries);
                }
                if let Some(e) = entries.first() {
                    e.set_text(&own_comm);
                }
                let me = format!("PID {}", std::process::id());
                let found = pump_until(Duration::from_secs(10), || {
                    queries_done(&view, source) && texts(&view.widget()).contains(&me)
                });
                let after = texts(&view.widget());
                let others = after.iter().filter(|x| x.starts_with("PID ")).count();
                r.check(
                    "processes: typing a search re-queries and finds this test process",
                    found && others >= 1 && codes(&view).is_empty(),
                    format!("search={own_comm:?} want {me:?}, rows={others} diags={:?}", codes(&view)),
                );
                if let Some(e) = entries.first() {
                    e.set_text("");
                }
                pump_until(Duration::from_secs(10), || {
                    texts(&view.widget()).iter().filter(|x| x.starts_with("PID ")).count() == 15
                });
            }
            "storage" => {
                let want = format!("{} file systems", mounts.len());
                r.check(
                    "storage: one card per real mounted block file system, root included",
                    has(&want) && t.iter().any(|x| x == "/"),
                    format!("want {want:?}, mounts={:?}", mounts.iter().map(|m| &m.mount).collect::<Vec<_>>()),
                );
            }
            _ => {}
        }
        gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
        let file = format!("artifacts/screenshots/system/{id}.png");
        r.check(&format!("{id}: captured {file} ({title})"), capture(&window, &file), "");
        shots.push(file);
        scroller.set_child(None::<&gtk::Widget>);
        drop(view);
        pump_for(Duration::from_millis(50));
    }

    // A Mutation may never call a system tool: every tool is registered query-only.
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    system::register_tools(&view).unwrap();
    scroller.set_child(Some(&view.widget()));
    for tool in ["system_overview", "cpu_usage", "memory", "disks", "processes"] {
        view.reset();
        view.set_program(&format!("root = Button(\"Run\", @Run(m))\nm = Mutation(\"{tool}\", {{}})")).unwrap();
        pump_for(Duration::from_millis(50));
        let button = view.widget_for_key("@root").and_then(|w| w.downcast::<gtk::Button>().ok());
        if let Some(b) = &button {
            b.emit_clicked();
        }
        pump_for(Duration::from_millis(100));
        let diags = codes(&view);
        r.check(
            &format!("mutation calling {tool} is refused with tool-not-allowed"),
            button.is_some() && diags.iter().any(|d| d.starts_with("tool-not-allowed")),
            format!("{diags:?}"),
        );
    }
    window.close();
    pump_for(Duration::from_millis(50));
    r.finish(json!({
        "provenance": system::PROVENANCE,
        "programs": system::PROGRAMS.iter().map(|p| p.0).collect::<Vec<_>>(),
        "screenshots": shots,
        "expected": {"cores": cores, "memTotalBytes": mem_total, "blockMounts": mounts.len()},
    }));
}
