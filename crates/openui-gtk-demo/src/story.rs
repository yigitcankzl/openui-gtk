//! `--story EVENTS`: drives the real Workbench (and then the real `openui-gtk-run`) through
//! the beats of the story video (`video/`, `scripts/capture-story.sh`) while the capture script
//! records the X display. Unlike `--tour` there are no captions and no burned-in cards: the
//! recording is cut into clean clips per beat, and every clip is placed by the Remotion
//! composition as a cropped floating card.
//!
//! Everything on screen is real: the authored hero recordings (`sales-dashboard`,
//! `ops-board`) replay through the live push path with native motion on, the Acknowledge
//! click is a real X11 pointer press (the pointer glides there on an eased curve, one
//! `xdotool mousemove` per frame), the theme switch is the Workbench's, and the last beat is
//! the shipped `openui-gtk-run` binary with the shipped `sales-mcp` server on the same SQLite
//! file, resized by the X server so its grid reflows.
//!
//! `EVENTS` gets one JSON object per line: `{"t": unix ms, "id": scene, "scale": N, "rects":
//! {name: [x, y, w, h]}}`, rectangles in logical pixels of the X screen (multiply by `scale`
//! for capture pixels). The composition reads them to crop and to time its beats. Run it under
//! Xvfb, never on a user's desktop.

use std::cell::Cell;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use adw::prelude::*;
use openui_gtk::Theme;
use serde_json::{Map, Value, json};

use crate::pump_until;
use crate::studio::StreamState;
use crate::tour::{atspi, descendants, index_of, key_of, label_texts, wait, window_named, xdo};
use crate::workbench::{self, Workbench};

/// Window title of the Workbench during the story capture.
pub const TITLE: &str = "OpenUI GTK Workbench";

/// Where the pointer rests between beats: below the window, outside every crop.
const PARK: (f64, f64) = (40.0, 10.0);

struct Story {
    file: std::fs::File,
    scale: f64,
    /// Pointer position in logical pixels.
    pointer: Cell<(f64, f64)>,
}

fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// `[x, y, w, h]` of `w` in logical screen pixels (the window sits at the screen origin).
fn rect(window: &adw::Window, w: &gtk::Widget) -> Option<Value> {
    let b = w.compute_bounds(window)?;
    let (sx, sy) = window.surface_transform();
    Some(json!([
        (sx + f64::from(b.x())).round(),
        (sy + f64::from(b.y())).round(),
        f64::from(b.width()).round(),
        f64::from(b.height()).round()
    ]))
}

impl Story {
    fn event(&mut self, id: &str, rects: Map<String, Value>) {
        let line = json!({"t": now_ms() as u64, "id": id, "scale": self.scale, "rects": rects});
        let _ = writeln!(self.file, "{line}");
        let _ = self.file.flush();
        println!("story: {id}");
    }

    fn mark(&mut self, id: &str) {
        self.event(id, Map::new());
    }

    /// The studio's regions plus `extra` named widgets, as one event.
    fn snapshot(&mut self, id: &str, wb: &Workbench, window: &adw::Window, extra: &[(&str, Option<gtk::Widget>)]) {
        let mut rects = Map::new();
        if let Some(r) = rect(window, window.upcast_ref()) {
            rects.insert("window".into(), r);
        }
        for (name, w) in wb.replay.regions() {
            if let Some(r) = rect(window, &w) {
                rects.insert(name.into(), r);
            }
        }
        for (name, w) in extra {
            if let Some(r) = w.as_ref().and_then(|w| rect(window, w)) {
                rects.insert((*name).into(), r);
            }
        }
        self.event(id, rects);
    }

    fn move_to(&self, x: f64, y: f64) {
        let s = self.scale;
        xdo(&["mousemove", &((x * s).round() as i32).to_string(), &((y * s).round() as i32).to_string()]);
        self.pointer.set((x, y));
    }

    /// Glides the real pointer to (x, y) on an eased, slightly arched path in about `ms`.
    fn glide(&self, x: f64, y: f64, ms: u64) {
        let (x0, y0) = self.pointer.get();
        let (dx, dy) = (x - x0, y - y0);
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        // The arch: a sideways offset of 8% of the distance, largest half way.
        let (nx, ny) = (-dy / len * 0.08 * len, dx / len * 0.08 * len);
        let start = Instant::now();
        let total = Duration::from_millis(ms);
        loop {
            let p = (start.elapsed().as_secs_f64() / total.as_secs_f64()).min(1.0);
            // easeInOutCubic
            let e = if p < 0.5 { 4.0 * p * p * p } else { 1.0 - (-2.0 * p + 2.0).powi(3) / 2.0 };
            let arch = (std::f64::consts::PI * e).sin();
            self.move_to(x0 + dx * e + nx * arch, y0 + dy * e + ny * arch);
            if p >= 1.0 {
                break;
            }
            wait(12);
        }
    }

    /// A real button press: down, a short hold so the native press-scale shows, up.
    fn press(&self) {
        xdo(&["mousedown", "1"]);
        wait(170);
        xdo(&["mouseup", "1"]);
    }
}

fn center_of(window: &adw::Window, w: &gtk::Widget) -> Option<(f64, f64)> {
    let b = w.compute_bounds(window)?;
    let (sx, sy) = window.surface_transform();
    Some((sx + f64::from(b.x() + b.width() / 2.0), sy + f64::from(b.y() + b.height() / 2.0)))
}

/// Waits until the view's motion (springs, count-ups, chart grow-in) has settled.
fn settle(wb: &Workbench, max_ms: u64) {
    let view = wb.replay.view.clone();
    pump_until(Duration::from_millis(max_ms), || view.running_animations() == 0);
}

/// Scrolls the surface's scrolled window to `y` with an eased, real adjustment change.
fn scroll_to(surface: &gtk::Widget, y: f64, ms: u64) {
    let Some(scroller) = surface.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>()
    else {
        return;
    };
    let adj = scroller.vadjustment();
    let target = y.clamp(0.0, (adj.upper() - adj.page_size()).max(0.0));
    let from = adj.value();
    let start = Instant::now();
    loop {
        let p = (start.elapsed().as_secs_f64() * 1000.0 / ms as f64).min(1.0);
        let e = if p < 0.5 { 4.0 * p * p * p } else { 1.0 - (-2.0 * p + 2.0).powi(3) / 2.0 };
        adj.set_value(from + (target - from) * e);
        if p >= 1.0 {
            break;
        }
        wait(12);
    }
}

fn widget_of(wb: &Workbench, stmt: &str) -> Option<gtk::Widget> {
    key_of(wb, stmt).and_then(|k| wb.replay.view.widget_for_key(&k))
}

pub fn run(events: &Path, db: &Path, width: i32, height: i32) -> gtk::glib::ExitCode {
    let file = match OpenOptions::new().create(true).truncate(true).write(true).open(events) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("cannot write {}: {e}", events.display());
            return gtk::glib::ExitCode::FAILURE;
        }
    };
    if let Err(e) = adw::init() {
        eprintln!("libadwaita init failed: {e}");
        return gtk::glib::ExitCode::FAILURE;
    }
    let wb = match workbench::build(db) {
        Ok(wb) => wb,
        Err(e) => {
            eprintln!("{e}");
            return gtk::glib::ExitCode::FAILURE;
        }
    };
    // Seed data in every demo database (the Workbench's reset would show a toast).
    let reset = wb.db.borrow_mut().reset().map_err(|e| e.to_string());
    let reset = reset.and_then(|()| wb.triage.borrow_mut().reset().map_err(|e| e.to_string()));
    if let Err(e) = reset.and_then(|()| wb.sales.borrow_mut().reset().map_err(|e| e.to_string())) {
        eprintln!("story: reset: {e}");
    }
    let window =
        adw::Window::builder().title(TITLE).default_width(width).default_height(height).content(&wb.root).build();
    window.present();
    pump_until(Duration::from_secs(3), || window.width() > 0);
    wb.set_theme(Theme::Light);
    wb.set_inspector_visible(true);
    wb.stack.set_visible_child_name("recordings");
    wait(800);
    let Some(wid) = window_named(TITLE) else {
        eprintln!("story: window not found by xdotool (needs an X11 display)");
        return gtk::glib::ExitCode::FAILURE;
    };
    xdo(&["windowmove", &wid, "0", "0"]);
    xdo(&["windowfocus", "--sync", &wid]);
    let mut s = Story { file, scale: f64::from(window.scale_factor()), pointer: Cell::new((0.0, 0.0)) };
    s.move_to(PARK.0, f64::from(height) + PARK.1);
    wait(1500);
    let dir = db.parent().filter(|p| !p.as_os_str().is_empty()).map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let ok = beats(&wb, &window, &mut s, &dir, height);
    s.mark("end");
    wait(400);
    window.destroy();
    if ok { gtk::glib::ExitCode::SUCCESS } else { gtk::glib::ExitCode::FAILURE }
}

fn beats(wb: &Rc<Workbench>, window: &adw::Window, s: &mut Story, dir: &Path, height: i32) -> bool {
    let view = wb.replay.view.clone();

    // Beat 2: the Sales overview builds itself at 1x while its source streams in; the
    // inspector rows flip from created to updated; the status bar ends "Complete".
    s.snapshot("sales-pre", wb, window, &[]);
    wait(600);
    wb.set_speed(1.0);
    wb.play_recording(index_of(wb, "sales-dashboard"));
    s.snapshot("sales-start", wb, window, &[]);
    pump_until(Duration::from_secs(30), || wb.replay.stream_state() == StreamState::Done);
    s.snapshot(
        "sales-done",
        wb,
        window,
        &[("kpis", widget_of(wb, "kpis")), ("trend", widget_of(wb, "trendCard")), ("header", widget_of(wb, "header"))],
    );
    settle(wb, 5000);
    s.mark("sales-settled");
    wait(4600);
    let oui = dir.join("sales-dashboard.oui");
    if let Err(e) = wb.export_oui_to(&oui) {
        eprintln!("story: export {}: {e}", oui.display());
        return false;
    }
    s.mark("sales-end");

    // Beat 3: the incident board; the pointer glides to Acknowledge and presses it; the
    // Mutation writes the alert, the queries re-run, the open count drops.
    wb.set_speed(4.0);
    wb.play_recording(index_of(wb, "ops-board"));
    s.mark("ops-start");
    pump_until(Duration::from_secs(20), || wb.replay.stream_state() == StreamState::Done);
    pump_until(Duration::from_secs(5), || view.query_status("alerts").is_none_or(|q| q.has_result));
    settle(wb, 5000);
    // Bring the alert list into view with a real, eased scroll of the surface.
    let surface = view.widget();
    if let Some(card) = widget_of(wb, "alertsCard") {
        let y = card.compute_bounds(&surface).map_or(0.0, |b| f64::from(b.y()) - 24.0);
        scroll_to(&surface, y, 900);
        s.mark("ops-scrolled");
    }
    wait(500);
    let ack = descendants::<gtk::Button>(&surface)
        .into_iter()
        .find(|b| label_texts(b.upcast_ref()).iter().any(|l| l == "Acknowledge"));
    let Some(ack) = ack else {
        eprintln!("story: no Acknowledge button");
        return false;
    };
    let open_before = widget_of(wb, "alertsKpi").map(|w| label_texts(&w)).unwrap_or_default();
    s.snapshot(
        "ops-ready",
        wb,
        window,
        &[
            ("ack", Some(ack.clone().upcast())),
            ("alertsKpi", widget_of(wb, "alertsKpi")),
            ("alertsCard", widget_of(wb, "alertsCard")),
            ("kpis", widget_of(wb, "kpis")),
        ],
    );
    wait(1400);
    let Some((x, y)) = center_of(window, ack.upcast_ref()) else { return false };
    s.mark("ops-glide");
    s.glide(x + 6.0, y + 3.0, 1100);
    wait(260);
    s.mark("ops-press");
    s.press();
    s.mark("ops-release");
    let acked = pump_until(Duration::from_secs(6), || {
        widget_of(wb, "alertsKpi").map(|w| label_texts(&w)).unwrap_or_default() != open_before
    });
    println!("story: open alerts {:?} -> {:?}", open_before, widget_of(wb, "alertsKpi").map(|w| label_texts(&w)));
    if !acked {
        eprintln!("story: Acknowledge did not change the open alerts");
        return false;
    }
    s.mark("ops-acked");
    settle(wb, 3000);
    wait(1600);
    s.glide(PARK.0 + 700.0, f64::from(height) + PARK.1, 900);
    s.mark("ops-end");

    // Beat 4a: the same board, light to dark (widgets and state kept).
    wait(700);
    s.snapshot("theme-light", wb, window, &[]);
    wait(900);
    wb.set_theme(Theme::Dark);
    s.mark("theme-dark");
    wait(1600);
    s.mark("theme-end");

    // Beat 4a': back to the top of the board, then the window narrows (eased) and the grids
    // reflow from 4 columns to 2 (the board's header row sets the minimum width, so 2 is the
    // narrowest); one event per frame carries the surface's rectangle.
    scroll_to(&surface, 0.0, 700);
    wait(300);
    s.snapshot("size-start", wb, window, &[("kpis", widget_of(wb, "kpis"))]);
    let full = window.width();
    for (to, ms, hold) in [(1400, 900u64, 3000u64)] {
        let from = window.width();
        let start = Instant::now();
        loop {
            let p = (start.elapsed().as_secs_f64() * 1000.0 / ms as f64).min(1.0);
            let e = if p < 0.5 { 4.0 * p * p * p } else { 1.0 - (-2.0 * p + 2.0).powi(3) / 2.0 };
            window.set_default_size(from + ((to - from) as f64 * e).round() as i32, height);
            wait(16);
            s.snapshot("size", wb, window, &[]);
            if p >= 1.0 {
                break;
            }
        }
        wait(hold);
    }
    s.mark("size-end");
    window.set_default_size(full, height);

    // Beat 4b: one command; the runner opens the exported file as its own app with live data
    // from sales-mcp on the same SQLite file.
    run_beat(s, window, dir)
}

/// The `openui-gtk-run` child; terminated when dropped (its MCP server exits on stdin close).
struct Runner(std::process::Child);

impl Drop for Runner {
    fn drop(&mut self) {
        let _ = Command::new("kill").args(["-TERM", &self.0.id().to_string()]).status();
        let _ = self.0.wait();
    }
}

fn run_beat(s: &mut Story, window: &adw::Window, dir: &Path) -> bool {
    let bin_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let (run_bin, mcp_bin) = (bin_dir.join("openui-gtk-run"), bin_dir.join("sales-mcp"));
    if !run_bin.is_file() || !mcp_bin.is_file() {
        eprintln!("story: openui-gtk-run and sales-mcp must sit next to {}", bin_dir.display());
        return false;
    }
    window.set_visible(false);
    wait(300);
    s.mark("command");
    let child = Command::new(&run_bin)
        .current_dir(dir)
        .arg("sales-dashboard.oui")
        .arg("--mcp")
        .arg(format!("'{}' --db demo.db", mcp_bin.display()))
        .spawn();
    let _runner = match child {
        Ok(c) => Runner(c),
        Err(e) => {
            eprintln!("story: cannot start {}: {e}", run_bin.display());
            return false;
        }
    };
    let Some(rwid) = window_named("Sales: Sales dashboard") else {
        eprintln!("story: runner window never appeared");
        return false;
    };
    let sc = s.scale;
    let (rx, ry, rh) = (120.0, 70.0, 860.0);
    let place = |w: f64| {
        xdo(&["windowsize", &rwid, &((w * sc) as i32).to_string(), &((rh * sc) as i32).to_string()]);
    };
    xdo(&["windowmove", &rwid, &((rx * sc) as i32).to_string(), &((ry * sc) as i32).to_string()]);
    place(1240.0);
    let live = atspi("openui-gtk-run", 15, &["label|Live data from MCP server*"]);
    if live.is_none() {
        eprintln!("story: the runner never showed live MCP data");
        return false;
    }
    wait(1800);
    let size = |s: &mut Story, id: &str, w: f64| {
        let mut rects = Map::new();
        rects.insert("runner".into(), json!([rx, ry, w.round(), rh]));
        s.event(id, rects);
    };
    size(s, "runner-ready", 1240.0);
    wait(5200);
    s.mark("runner-end");
    true
}
