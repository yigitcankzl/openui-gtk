//! GTK suite for the host components (run under Xvfb): native widget types, in-place prop
//! updates (same widget instance), one host callback per pill click, and no crash on values
//! outside the declared schema. Results: `artifacts/test-results/custom-component-gtk.json`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use custom_component::{PROGRAM_CHUNKS, library, register_components};
use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{HostEvent, OpenUiView, RenderStats, ViewEvent, ViewOptions};
use serde_json::json;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn pump_for(d: Duration) {
    let ctx = glib::MainContext::default();
    let start = Instant::now();
    while start.elapsed() < d {
        while ctx.iteration(false) {}
        std::thread::sleep(Duration::from_millis(5));
    }
}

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

fn labels(w: &gtk::Widget) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(w: &gtk::Widget, out: &mut Vec<String>) {
        if let Some(l) = w.downcast_ref::<gtk::Label>() {
            out.push(l.text().to_string());
        }
        let mut c = w.first_child();
        while let Some(child) = c {
            walk(&child, out);
            c = child.next_sibling();
        }
    }
    walk(w, &mut out);
    out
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
            "suite": "custom-component-gtk",
            "display": std::env::var("DISPLAY").ok(),
            "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
            "gtk_runtime_version": format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()),
            "passed": passed, "failed": failed, "skipped": 0,
            "extra": extra,
            "checks": self.0.iter().map(|(n, s, d)| json!({"check": n, "status": s, "detail": d})).collect::<Vec<_>>(),
        });
        std::fs::write(dir.join("custom-component-gtk.json"), serde_json::to_string_pretty(&doc).unwrap() + "\n")
            .unwrap();
        println!("custom-component-gtk: {passed} passed, {failed} failed");
        if failed > 0 {
            std::process::exit(1);
        }
    }
}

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

/// The program from `PROGRAM_CHUNKS` with some statements replaced.
fn program_with(replace: &[(&str, &str)]) -> String {
    let mut src = PROGRAM_CHUNKS.concat();
    for (from, to) in replace {
        assert!(src.contains(from), "{from}");
        src = src.replace(from, to);
    }
    src
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    gtk::init().expect("GTK init (run under xvfb-run)");
    let mut r = Report(Vec::new());

    let library = library();
    r.check(
        "library: the spec with StatusPill and ResourceMeter loads",
        library.is_ok(),
        format!("{:?}", library.as_ref().err()),
    );
    let Ok(library) = library else { return r.finish(json!({})) };
    let view = OpenUiView::new(library, ViewOptions::default());
    register_components(&view).unwrap();
    let events: Rc<RefCell<Vec<HostEvent>>> = Rc::default();
    let stats: Rc<RefCell<Vec<RenderStats>>> = Rc::default();
    let (e, s) = (events.clone(), stats.clone());
    view.on_event(move |ev| match ev {
        ViewEvent::Host(h) => e.borrow_mut().push(h.clone()),
        ViewEvent::Rendered(st) => s.borrow_mut().push(*st),
        _ => {}
    });

    let window = gtk::Window::builder().title("Custom components").default_width(760).default_height(360).build();
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.set_margin_top(24);
    page.set_margin_bottom(24);
    page.set_margin_start(24);
    page.set_margin_end(24);
    page.append(&view.widget());
    window.set_child(Some(&page));
    window.present();
    for chunk in PROGRAM_CHUNKS {
        view.push(chunk).unwrap();
        pump_for(Duration::from_millis(10));
    }
    view.finish().unwrap();
    pump_for(Duration::from_millis(200));

    // 1. Native widget types.
    let api = widget_of(&view, "api");
    let queue = widget_of(&view, "queue");
    let mem = widget_of(&view, "mem");
    let cpu = widget_of(&view, "cpu");
    let bar = mem.as_ref().and_then(find::<gtk::LevelBar>);
    let pills_ok = api
        .as_ref()
        .is_some_and(|w| w.is::<gtk::Button>() && w.has_css_class("status-pill") && w.has_css_class("status-ok"))
        && queue.as_ref().is_some_and(|w| w.has_css_class("status-down"));
    let meter_ok = mem.as_ref().is_some_and(|w| w.is::<gtk::Box>() && w.has_css_class("resource-meter"))
        && bar.as_ref().is_some_and(|b| b.value() == 11.6 && b.max_value() == 16.0)
        && mem.as_ref().is_some_and(|w| labels(w) == ["Memory", "11.6 / 16 GiB"])
        && cpu.as_ref().is_some_and(|w| labels(w) == ["CPU", "42%"]);
    r.check(
        "render: StatusPill is a gtk::Button pill, ResourceMeter a gtk::Box with a gtk::LevelBar, no diagnostics",
        pills_ok && meter_ok && codes(&view).is_empty(),
        format!("mem labels={:?} diags={:?}", mem.as_ref().map(labels), codes(&view)),
    );
    GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
    let shot = "artifacts/screenshots/custom-component/service-health.png";
    r.check(&format!("captured {shot}"), capture(&window, shot), "");

    // 2. A prop update keeps the same widget instances.
    let db0 = widget_of(&view, "db");
    stats.borrow_mut().clear();
    view.set_program(&program_with(&[
        ("\"Database\", \"degraded\"", "\"Database\", \"ok\""),
        ("\"Memory\", 11.6, 16", "\"Memory\", 14.9, 16"),
    ]))
    .unwrap();
    pump_for(Duration::from_millis(100));
    let db1 = widget_of(&view, "db");
    let mem1 = widget_of(&view, "mem");
    let bar1 = mem1.as_ref().and_then(find::<gtk::LevelBar>);
    let replaced: usize = stats.borrow().iter().map(|s| s.replaced).sum();
    let updated: usize = stats.borrow().iter().map(|s| s.updated).sum();
    r.check(
        "update: changed props update the same StatusPill and ResourceMeter instances in place",
        db0.is_some()
            && db0 == db1
            && mem.is_some()
            && mem == mem1
            && bar == bar1
            && db1.as_ref().is_some_and(|w| w.has_css_class("status-ok") && !w.has_css_class("status-degraded"))
            && bar1.as_ref().is_some_and(|b| b.value() == 14.9)
            && mem1.as_ref().is_some_and(|w| labels(w) == ["Memory", "14.9 / 16 GiB"])
            && replaced == 0
            && updated >= 2,
        format!("updated={updated} replaced={replaced}"),
    );

    // 3. A click reaches the host callback exactly once.
    events.borrow_mut().clear();
    if let Some(b) = widget_of(&view, "api").and_then(|w| w.downcast::<gtk::Button>().ok()) {
        b.emit_clicked();
    }
    pump_for(Duration::from_millis(100));
    let after_api: Vec<(String, String)> =
        events.borrow().iter().map(|e| (e.kind.clone(), e.message.clone())).collect();
    if let Some(b) = widget_of(&view, "queue").and_then(|w| w.downcast::<gtk::Button>().ok()) {
        b.emit_clicked();
    }
    pump_for(Duration::from_millis(100));
    let all: Vec<(String, String)> = events.borrow().iter().map(|e| (e.kind.clone(), e.message.clone())).collect();
    let cc = "continue_conversation".to_string();
    r.check(
        "callback: one pill click is one host event; a pill without action sends its label",
        after_api == [(cc.clone(), "Why is the API healthy?".to_string())]
            && all == [(cc.clone(), "Why is the API healthy?".to_string()), (cc, "Queue".to_string())],
        format!("{all:?}"),
    );

    // 4. Values outside the schema do not crash the host.
    view.set_program(&program_with(&[
        ("\"Database\", \"degraded\"", "\"Database\", \"exploded\""),
        ("\"Memory\", 11.6, 16, \"GiB\"", "\"Memory\", -5, 0, \"GiB\""),
        ("\"CPU\", 42, 100, \"%\"", "\"CPU\", \"lots\", 100, \"%\""),
    ]))
    .unwrap();
    pump_for(Duration::from_millis(150));
    let db2 = widget_of(&view, "db");
    let mem2 = widget_of(&view, "mem");
    let bar2 = mem2.as_ref().and_then(find::<gtk::LevelBar>);
    events.borrow_mut().clear();
    if let Some(b) = widget_of(&view, "api").and_then(|w| w.downcast::<gtk::Button>().ok()) {
        b.emit_clicked();
    }
    pump_for(Duration::from_millis(100));
    r.check(
        "robustness: an unknown status, a negative value, max 0 and a string value render without a crash",
        db2.as_ref().is_some_and(|w| w.is::<gtk::Button>() && !w.has_css_class("status-degraded"))
            && bar2.as_ref().is_some_and(|b| b.value() >= 0.0 && b.value() <= b.max_value())
            && events.borrow().len() == 1,
        format!(
            "db classes={:?} mem labels={:?} diags={:?}",
            db2.as_ref().map(|w| w.css_classes()),
            mem2.as_ref().map(labels),
            codes(&view)
        ),
    );

    window.close();
    pump_for(Duration::from_millis(50));
    r.finish(json!({"screenshot": shot}));
}
