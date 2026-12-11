//! `--tour MARKERS`: drives the real Workbench through the demo-video storyboard
//! (`submission/VIDEO_SCRIPT.md`) at human pace while `scripts/capture-demo.sh` records the
//! X display. Everything on screen is the shipped Workbench: authored recordings replayed
//! through the same push path as live mode, the real demo SQLite database, the real
//! inspector. Keyboard and mouse input is sent as real X11 events with `xdotool` (typing
//! into the search field, the Restock click, Tab navigation), so it travels through the X
//! server, GDK and GTK like a user's input.
//!
//! Each scene appends one line to `MARKERS`: `<unix ms>\t<scene id>\t<caption>`; the capture
//! script turns them into burned-in captions. Run it under Xvfb, never on a user's desktop.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adw::prelude::*;
use openui_gtk::Theme;

use crate::pump_until;
use crate::studio::StreamState;
use crate::workbench::{self, Workbench};

/// Window title used to find the window with `xdotool search --name`.
pub const TITLE: &str = "OpenUI GTK Workbench";

struct Markers {
    file: std::fs::File,
}

impl Markers {
    fn mark(&mut self, id: &str, caption: &str) {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let _ = writeln!(self.file, "{ms}\t{id}\t{caption}");
        let _ = self.file.flush();
        println!("tour: {id}");
    }
}

fn wait(ms: u64) {
    pump_until(Duration::from_millis(ms), || false);
}

/// Runs xdotool while the GTK main loop keeps running (GTK must answer the X server).
fn xdo(args: &[&str]) -> bool {
    let Ok(mut child) = Command::new("xdotool").args(args).spawn() else { return false };
    let mut status = None;
    pump_until(Duration::from_secs(30), || {
        status = child.try_wait().ok().flatten();
        status.is_some()
    });
    status.is_some_and(|s| s.success())
}

fn window_id() -> Option<String> {
    let out = Command::new("xdotool").args(["search", "--name", &format!("^{TITLE}$")]).output().ok()?;
    String::from_utf8(out.stdout).ok()?.lines().next().map(str::to_string)
}

fn index_of(wb: &Workbench, id: &str) -> usize {
    wb.entries.borrow().iter().position(|e| e.recording.id == id).unwrap_or(0)
}

fn key_of(wb: &Workbench, stmt: &str) -> Option<String> {
    wb.replay.inspector.nodes().into_iter().find(|n| n.statement.as_deref() == Some(stmt)).map(|n| n.key)
}

fn select_statement(wb: &Workbench, stmt: &str) {
    wb.replay.select(key_of(wb, stmt));
    wb.replay.refresh();
}

fn descendants<T: IsA<gtk::Widget>>(root: &gtk::Widget) -> Vec<T> {
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(t) = w.downcast_ref::<T>() {
            out.push(t.clone());
        }
        let mut child = w.last_child();
        while let Some(c) = child {
            stack.push(c.clone());
            child = c.prev_sibling();
        }
    }
    out
}

fn label_texts(w: &gtk::Widget) -> Vec<String> {
    descendants::<gtk::Label>(w).iter().map(|l| l.text().to_string()).collect()
}

/// Moves the real pointer to the centre of `widget` and clicks it (button 1).
fn click(window: &adw::Window, wid: &str, widget: &gtk::Widget) -> bool {
    let Some(b) = widget.compute_bounds(window) else { return false };
    let (x, y) = ((b.x() + b.width() / 2.0) as i32, (b.y() + b.height() / 2.0) as i32);
    xdo(&["mousemove", "--window", wid, &x.to_string(), &y.to_string()]) && {
        wait(450);
        xdo(&["click", "1"])
    }
}

/// Drags `scale` to `target` with real pointer events (GTK maps the press and motion to a value).
fn drag_slider(window: &adw::Window, wid: &str, scale: &gtk::Scale, target: f64) {
    let Some(b) = scale.compute_bounds(window) else { return };
    let adj = scale.adjustment();
    let (lo, hi) = (adj.lower(), adj.upper());
    let pad = 12.0; // knob radius: the value range ends half a knob inside the widget
    let x_of = |v: f64| (b.x() + pad + (b.width() - 2.0 * pad) * ((v - lo) / (hi - lo)) as f32) as i32;
    let y = (b.y() + b.height() / 2.0) as i32;
    let (from, to) = (x_of(adj.value()), x_of(target));
    xdo(&["mousemove", "--window", wid, &from.to_string(), &y.to_string()]);
    wait(400);
    xdo(&["mousedown", "1"]);
    for i in 1..=14 {
        let x = from + (to - from) * i / 14;
        xdo(&["mousemove", "--window", wid, &x.to_string(), &y.to_string()]);
        wait(55);
    }
    xdo(&["mouseup", "1"]);
    wait(300);
}

pub fn run(markers: &Path, db: &Path, width: i32, height: i32) -> gtk::glib::ExitCode {
    let file = match OpenOptions::new().create(true).truncate(true).write(true).open(markers) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("cannot write {}: {e}", markers.display());
            return gtk::glib::ExitCode::FAILURE;
        }
    };
    let mut m = Markers { file };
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
    if let Err(e) = wb.db.borrow_mut().reset() {
        eprintln!("reset: {e}");
    }
    let window =
        adw::Window::builder().title(TITLE).default_width(width).default_height(height).content(&wb.root).build();
    window.present();
    pump_until(Duration::from_secs(3), || window.width() > 0);
    wb.set_theme(Theme::Light);
    wb.stack.set_visible_child_name("recordings");
    wait(800);
    let Some(wid) = window_id() else {
        eprintln!("tour: window not found by xdotool (needs an X11 display)");
        return gtk::glib::ExitCode::FAILURE;
    };
    xdo(&["windowfocus", "--sync", &wid]);
    xdo(&["mousemove", "--window", &wid, &(width - 40).to_string(), &(height - 60).to_string()]);
    wait(600);
    let ok = scenes(&wb, &window, &wid, &mut m, width, height);
    m.mark("end", "");
    wait(300);
    window.destroy();
    if ok { gtk::glib::ExitCode::SUCCESS } else { gtk::glib::ExitCode::FAILURE }
}

fn scenes(wb: &Rc<Workbench>, window: &adw::Window, wid: &str, m: &mut Markers, width: i32, height: i32) -> bool {
    let view = wb.replay.view.clone();

    // 1. Replay: an authored fixture streams into native widgets, source on the left.
    m.mark("start", "Replay of an authored OpenUI Lang fixture (not model output) through the live push path");
    wb.set_speed(0.5);
    wb.play_recording(index_of(wb, "inventory-restock"));
    wait(3500);
    m.mark("stream", "Left  the source as it streams    Centre  native GTK4 widgets    Right  live inspector");

    // 2. Type into the search field while the rest of the program keeps streaming in.
    let entry_ready = pump_until(Duration::from_secs(20), || {
        key_of(wb, "searchBox")
            .and_then(|k| view.widget_for_key(&k))
            .is_some_and(|w| !descendants::<gtk::Text>(&w).is_empty())
            && key_of(wb, "statusBox").is_some()
    });
    if !entry_ready {
        eprintln!("tour: search field never appeared");
        return false;
    }
    wait(400);
    let text = key_of(wb, "searchBox")
        .and_then(|k| view.widget_for_key(&k))
        .and_then(|w| descendants::<gtk::Text>(&w).into_iter().next());
    let Some(text) = text else { return false };
    if !click(window, wid, text.upcast_ref()) {
        eprintln!("tour: click into the search field failed");
    }
    m.mark("typing", "Typing into a native GtkEntry while new controls stream in  focus and caret stay put");
    xdo(&["type", "--delay", "420", "hard hat"]);
    let typed = text.text().to_string();
    println!("tour: typed '{typed}', focus kept: {}", text.has_focus());
    pump_until(Duration::from_secs(40), || wb.replay.stream_state() == StreamState::Done);
    pump_until(Duration::from_secs(5), || view.query_status("items").is_some_and(|s| s.has_result));
    m.mark("done", "Stream finished  the same GtkEntry still holds the text  queries ran on the local SQLite file");
    wait(3200);

    // 3. Restock through the native form: a Mutation writes the database, queries re-run.
    m.mark("restock", "Drag, click  Restock runs a Mutation → host tool → SQLite write → queries re-run");
    let surface = view.widget();
    let dropdown = descendants::<gtk::DropDown>(&surface).into_iter().find(|d| {
        d.model().is_some_and(|model| model.n_items() >= 1)
            && key_of(wb, "restockCard").and_then(|k| view.widget_for_key(&k)).is_some_and(|card| d.is_ancestor(&card))
    });
    if let Some(d) = &dropdown {
        d.set_selected(0);
    }
    wait(900);
    // Drag the quantity slider with the real pointer (press, move, release).
    if let Some(scale) = descendants::<gtk::Scale>(&surface).into_iter().next() {
        drag_slider(window, wid, &scale, 100.0);
        println!("tour: quantity slider at {}", scale.value());
    }
    wait(700);
    let restock_btn = descendants::<gtk::Button>(&surface)
        .into_iter()
        .filter(|b| label_texts(b.upcast_ref()).iter().any(|l| l == "Restock"))
        .last();
    match &restock_btn {
        Some(b) => {
            if !click(window, wid, b.upcast_ref()) {
                b.emit_clicked();
            }
        }
        None => eprintln!("tour: Restock button not found"),
    }
    let mut result = None;
    pump_until(Duration::from_secs(6), || {
        result = label_texts(&surface).into_iter().find(|t| t.starts_with("Restocked "));
        result.is_some()
    });
    println!("tour: restock result: {result:?}");
    let Some(result) = result else { return false };
    m.mark("restocked", &format!("{}  one SQLite transaction, then the Query re-ran", result.replace(':', "")));
    wb.replay.show_page("effects");
    wb.replay.refresh();
    wait(4200);

    // 4. The dashboard reads the same database: Table and Chart show the new stock.
    wb.replay.show_page("tree");
    m.mark("dashboard", "A second fixture streams a native GtkColumnView table and a Cairo bar chart");
    wb.set_speed(2.0);
    wb.play_recording(index_of(wb, "inventory-dashboard"));
    pump_until(Duration::from_secs(15), || wb.replay.stream_state() == StreamState::Done);
    pump_until(Duration::from_secs(5), || view.query_status("summary").is_some_and(|s| s.has_result));
    // "Restocked <name>: <before> → <after> units"
    let (name, after) = result
        .strip_prefix("Restocked ")
        .and_then(|r| r.split_once(": "))
        .map(|(n, rest)| (n.to_string(), rest.split('→').nth(1).unwrap_or("").trim().to_string()))
        .unwrap_or_default();
    wait(1500);
    // Filter the table to Safety with a real click on the segmented control.
    let safety = descendants::<gtk::ToggleButton>(&view.widget())
        .into_iter()
        .find(|b| label_texts(b.upcast_ref()).iter().any(|l| l == "Safety"));
    if let Some(b) = safety {
        click(window, wid, b.upcast_ref());
    }
    m.mark("same-db", &format!("Same SQLite file  the table and chart already read {name} at {after}"));
    wait(3600);

    // 5. Theme, resize, keyboard.
    m.mark("theme", "Theme switch keeps every widget instance and its state  dark  high contrast  light");
    wb.set_theme(Theme::Dark);
    wait(2200);
    wb.set_theme(Theme::HighContrast);
    wait(2000);
    wb.set_theme(Theme::Light);
    wait(900);
    m.mark("resize", "Resize  the same native widgets reflow to the new width");
    window.set_default_size(width * 2 / 3, height);
    wait(2600);
    window.set_default_size(width, height);
    wait(1200);
    m.mark("keyboard", "Keyboard  Tab walks the native focus chain of the generated UI");
    if let Some(first) = descendants::<gtk::ToggleButton>(&view.widget()).into_iter().next() {
        first.grab_focus();
    }
    for _ in 0..7 {
        xdo(&["key", "Tab"]);
        wait(450);
    }
    wait(600);

    // 6. Inspector: native type, key, statement and reuse per node.
    m.mark("inspector", "Inspector  native GType, stable key and source statement per node  select to outline it");
    for stmt in ["chart", "table", "filters"] {
        select_statement(wb, stmt);
        wait(1700);
    }
    wb.replay.show_page("metrics");
    wb.replay.refresh();
    m.mark("metrics", "Metrics  created, updated and reused widgets  chunk to widgets latency from RenderStats");
    wait(4000);
    wb.replay.show_page("tree");
    select_statement(wb, "chart");
    true
}
