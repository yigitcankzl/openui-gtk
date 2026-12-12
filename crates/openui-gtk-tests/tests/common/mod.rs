//! Helpers shared by the GTK integration suites (each suite is its own `harness = false`
//! binary because GTK must run on the main thread).

#![allow(dead_code)]

use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use openui_gtk::OpenUiView;
use serde_json::json;

/// Runs the main loop until nothing is pending.
pub fn pump() {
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
pub fn pump_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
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

/// Runs the main loop for `d`.
pub fn pump_for(d: Duration) {
    pump_until(d, || false);
}

/// The first descendant of type `T` (depth-first), the widget itself included.
pub fn find<T: IsA<gtk::Widget>>(w: &gtk::Widget) -> Option<T> {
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

/// Every descendant of type `T`, depth-first.
pub fn find_all<T: IsA<gtk::Widget>>(w: &gtk::Widget) -> Vec<T> {
    let mut out = Vec::new();
    fn walk<T: IsA<gtk::Widget>>(w: &gtk::Widget, out: &mut Vec<T>) {
        if let Some(t) = w.downcast_ref::<T>() {
            out.push(t.clone());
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

/// Visible label texts under `w`.
pub fn visible_texts(w: &gtk::Widget) -> Vec<String> {
    find_all::<gtk::Label>(w)
        .into_iter()
        .filter(|l| l.is_visible() && l.parent().is_none_or(|p| p.is_visible()))
        .map(|l| l.text().to_string())
        .collect()
}

/// The key of the node written as statement `id` in the last rendered tree.
pub fn key_of(view: &OpenUiView, id: &str) -> Option<String> {
    fn walk(n: &openui_gtk::RenderNode, id: &str) -> Option<String> {
        if n.statement.as_deref() == Some(id) {
            return Some(n.key.to_string());
        }
        n.children().into_iter().find_map(|c| walk(c.node, id))
    }
    walk(&view.render_tree()?, id)
}

/// The widget mounted for statement `id`.
pub fn widget_of(view: &OpenUiView, id: &str) -> Option<gtk::Widget> {
    view.widget_for_key(&key_of(view, id)?)
}

/// The `GtkText` an entry delegates to (where key bindings and input methods write).
pub fn text_of_entry(entry: &gtk::Entry) -> gtk::Text {
    entry.delegate().and_downcast::<gtk::Text>().expect("GtkEntry delegates to GtkText")
}

/// Replaces an entry's text the way a person does: select all, Backspace (the `backspace`
/// key-binding signal), then type (`insert-at-cursor`, the signal key bindings and input
/// methods use).
pub fn type_into(entry: &gtk::Entry, text: &str) {
    entry.grab_focus();
    let t = text_of_entry(entry);
    if !entry.text().is_empty() {
        entry.select_region(0, -1);
        t.emit_by_name::<()>("backspace", &[]);
    }
    if !text.is_empty() {
        t.emit_insert_at_cursor(text);
    }
}

/// PASS/FAIL/SKIP report written to `artifacts/test-results/<suite>.json`.
pub struct Report {
    pub suite: &'static str,
    pub results: Vec<(String, &'static str, String)>,
}

impl Report {
    pub fn new(suite: &'static str) -> Self {
        Self { suite, results: Vec::new() }
    }

    pub fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        let status = if ok { "PASS" } else { "FAIL" };
        println!("{status} {name}{}", if detail.is_empty() { String::new() } else { format!(" -- {detail}") });
        self.results.push((name.to_string(), status, detail));
    }

    pub fn skip(&mut self, name: &str, why: &str) {
        println!("SKIP {name} -- {why}");
        self.results.push((name.to_string(), "SKIP", why.to_string()));
    }

    /// Writes the result file and exits non-zero on any failure.
    pub fn finish(self, extra: serde_json::Value) {
        let failed = self.results.iter().filter(|(_, s, _)| *s == "FAIL").count();
        let passed = self.results.iter().filter(|(_, s, _)| *s == "PASS").count();
        let skipped = self.results.iter().filter(|(_, s, _)| *s == "SKIP").count();
        let dir = openui_gtk_tests::fixtures::repo_root().join("artifacts/test-results");
        std::fs::create_dir_all(&dir).unwrap();
        let doc = json!({
            "suite": self.suite,
            "display": std::env::var("DISPLAY").ok(),
            "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
            "gtk_runtime_version": format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()),
            "passed": passed, "failed": failed, "skipped": skipped,
            "extra": extra,
            "checks": self.results.iter().map(|(n, s, d)| json!({"check": n, "status": s, "detail": d})).collect::<Vec<_>>(),
        });
        std::fs::write(dir.join(format!("{}.json", self.suite)), serde_json::to_string_pretty(&doc).unwrap() + "\n")
            .unwrap();
        println!("{}: {passed} passed, {failed} failed, {skipped} skipped", self.suite);
        if failed > 0 {
            std::process::exit(1);
        }
    }
}

/// GTK init for headless runs (Cairo renderer under Xvfb, no sound).
pub fn init_gtk() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        // Xvfb has no GL; the Cairo renderer is the honest headless choice.
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    gtk::init().expect("GTK init (run under xvfb-run)");
}

/// Saves the X display region of `window` (top-left, no window manager under Xvfb).
/// Best effort: needs ffmpeg and an X11 display.
pub fn capture(window: &gtk::Window, rel_path: &str) -> bool {
    let Ok(display) = std::env::var("DISPLAY") else { return false };
    pump_for(Duration::from_millis(400));
    let (w, h) = (window.width().max(1), window.height().max(1));
    let path = openui_gtk_tests::fixtures::repo_root().join(rel_path);
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let status = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "x11grab", "-draw_mouse", "0", "-video_size", &format!("{w}x{h}")])
        .args(["-i", &format!("{display}+0,0"), "-frames:v", "1"])
        .arg(&path)
        .status();
    println!("info: screenshot {rel_path}: {status:?}");
    status.is_ok_and(|s| s.success())
}
