//! `--tour MARKERS`: drives the real Workbench through the demo-video storyboard
//! (`submission/VIDEO_SCRIPT.md`) at human pace while `scripts/capture-demo.sh` records the
//! X display. Everything on screen is the shipped Workbench: authored recordings replayed
//! through the same push path as live mode, the real demo SQLite database, the real
//! inspector. Keyboard and mouse input is sent as real X11 events with `xdotool` (typing
//! into the search field, the Restock click, Tab navigation), so it travels through the X
//! server, GDK and GTK like a user's input.
//!
//! The last scene leaves the Workbench: the real Export menu saves the restock board as a
//! `.oui` file (through the file dialog; `scripts/capture-demo.sh` sets `GDK_DEBUG=no-portals`
//! so the dialog is GTK's own, in this process), then the tour starts the real
//! `openui-gtk-run` binary on it with `--mcp` and the `inventory-mcp` server (both found next
//! to this executable) over the same demo database, and clicks Restock in that window. That
//! window belongs to another process, so its widgets are located over AT-SPI with
//! `scripts/tour-atspi.py` (path in `OPENUI_TOUR_ATSPI`).
//!
//! Each scene appends one line to `MARKERS`: `<unix ms>\t<scene id>\t<caption>[\t<card>]`; the
//! capture script turns them into burned-in captions (and the optional card text into a
//! centred command card). Run it under Xvfb, never on a user's desktop.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adw::prelude::*;
use gtk::{gdk, gio};
use openui_gtk::Theme;
use openui_gtk_run::oui;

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

    /// A scene whose caption comes with a command card (4th column).
    fn mark_card(&mut self, id: &str, caption: &str, card: &str) {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let _ = writeln!(self.file, "{ms}\t{id}\t{caption}\t{card}");
        let _ = self.file.flush();
        println!("tour: {id}");
    }
}

/// The `openui-gtk-run` child process; terminated (and reaped) when dropped.
struct Runner(Child);

impl Drop for Runner {
    fn drop(&mut self) {
        // SIGTERM; its MCP server sees stdin close and exits on its own.
        let _ = Command::new("kill").args(["-TERM", &self.0.id().to_string()]).status();
        let _ = self.0.wait();
    }
}

pub(crate) fn wait(ms: u64) {
    pump_until(Duration::from_millis(ms), || false);
}

/// Runs xdotool while the GTK main loop keeps running (GTK must answer the X server).
pub(crate) fn xdo(args: &[&str]) -> bool {
    let Ok(mut child) = Command::new("xdotool").args(args).spawn() else { return false };
    let mut status = None;
    pump_until(Duration::from_secs(30), || {
        status = child.try_wait().ok().flatten();
        status.is_some()
    });
    status.is_some_and(|s| s.success())
}

/// Runs a command to completion while the GTK main loop keeps running; its stdout on success.
pub(crate) fn output(cmd: &mut Command, timeout: Duration) -> Option<String> {
    let mut child = cmd.stdout(Stdio::piped()).spawn().ok()?;
    let mut status = None;
    pump_until(timeout, || {
        status = child.try_wait().ok().flatten();
        status.is_some()
    });
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    status.is_some_and(|s| s.success()).then_some(out)
}

/// The X window id of the (last) window titled exactly `title`, waiting up to 10 s for it.
pub(crate) fn window_named(title: &str) -> Option<String> {
    let mut cmd = Command::new("xdotool");
    cmd.args(["search", "--sync", "--name", &format!("^{}$", regex_escape(title))]);
    output(&mut cmd, Duration::from_secs(10))?.lines().last().map(str::to_string)
}

fn regex_escape(s: &str) -> String {
    s.chars().fold(String::new(), |mut out, c| {
        if "\\.^$|?*+()[]{}".contains(c) {
            out.push('\\');
        }
        out.push(c);
        out
    })
}

fn window_id() -> Option<String> {
    window_named(TITLE)
}

pub(crate) fn index_of(wb: &Workbench, id: &str) -> usize {
    wb.entries.borrow().iter().position(|e| e.recording.id == id).unwrap_or(0)
}

pub(crate) fn key_of(wb: &Workbench, stmt: &str) -> Option<String> {
    wb.replay.inspector.nodes().into_iter().find(|n| n.statement.as_deref() == Some(stmt)).map(|n| n.key)
}

fn select_statement(wb: &Workbench, stmt: &str) {
    wb.replay.select(key_of(wb, stmt));
    wb.replay.refresh();
}

pub(crate) fn descendants<T: IsA<gtk::Widget>>(root: &gtk::Widget) -> Vec<T> {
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

pub(crate) fn label_texts(w: &gtk::Widget) -> Vec<String> {
    descendants::<gtk::Label>(w).iter().map(|l| l.text().to_string()).collect()
}

/// Moves the real pointer to the centre of `widget` (in toplevel `window`, X id `wid`) and
/// clicks it (button 1).
fn click(window: &impl IsA<gtk::Widget>, wid: &str, widget: &gtk::Widget) -> bool {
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
    // The capture display has no compositor, so a popover's shadow margin would show as a
    // black frame around the Export menu: no shadow, no arrow for the recording.
    let css = gtk::CssProvider::new();
    css.load_from_string("popover.menu > contents { box-shadow: none; }");
    gtk::style_context_add_provider_for_display(
        &gtk::prelude::WidgetExt::display(window.upcast_ref::<gtk::Widget>()),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
    );
    if let Some(p) = wb.export_button.popover() {
        p.set_has_arrow(false);
    }
    wait(800);
    let Some(wid) = window_id() else {
        eprintln!("tour: window not found by xdotool (needs an X11 display)");
        return gtk::glib::ExitCode::FAILURE;
    };
    xdo(&["windowfocus", "--sync", &wid]);
    xdo(&["mousemove", "--window", &wid, &(width - 40).to_string(), &(height - 60).to_string()]);
    wait(600);
    let mut runner = None;
    let ok = scenes(&wb, &window, &wid, &mut m, width, height, db, &mut runner);
    m.mark("end", "");
    wait(600);
    drop(runner);
    window.destroy();
    if ok { gtk::glib::ExitCode::SUCCESS } else { gtk::glib::ExitCode::FAILURE }
}

#[allow(clippy::too_many_arguments)]
fn scenes(
    wb: &Rc<Workbench>,
    window: &adw::Window,
    wid: &str,
    m: &mut Markers,
    width: i32,
    height: i32,
    db: &Path,
    runner: &mut Option<Runner>,
) -> bool {
    let view = wb.replay.view.clone();
    // Iterating on the last scene: OPENUI_TOUR_FROM=export skips the others.
    if std::env::var("OPENUI_TOUR_FROM").as_deref() == Ok("export") {
        return export_and_run(wb, window, wid, m, db, runner);
    }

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
    wait(2500);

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
    wait(3400);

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
    wait(3100);

    // 5. Theme, resize, keyboard.
    m.mark("theme", "Theme switch keeps every widget instance and its state  dark  high contrast  light");
    wb.set_theme(Theme::Dark);
    wait(1800);
    wb.set_theme(Theme::HighContrast);
    wait(1700);
    wb.set_theme(Theme::Light);
    wait(700);
    m.mark("resize", "Resize  the same native widgets reflow to the new width");
    window.set_default_size(width * 2 / 3, height);
    wait(2300);
    window.set_default_size(width, height);
    wait(1000);
    m.mark("keyboard", "Keyboard  Tab walks the native focus chain of the generated UI");
    if let Some(first) = descendants::<gtk::ToggleButton>(&view.widget()).into_iter().next() {
        first.grab_focus();
    }
    for _ in 0..7 {
        xdo(&["key", "Tab"]);
        wait(400);
    }
    wait(500);

    // 6. Inspector: native type, key, statement and reuse per node.
    m.mark("inspector", "Inspector  native GType, stable key and source statement per node  select to outline it");
    for stmt in ["chart", "table", "filters"] {
        select_statement(wb, stmt);
        wait(1200);
    }
    wb.replay.show_page("metrics");
    wb.replay.refresh();
    m.mark("metrics", "Metrics  created, updated and reused widgets  chunk to widgets latency from RenderStats");
    wait(2700);
    wb.replay.show_page("tree");

    // 7. Export and use: Export menu -> .oui file -> openui-gtk-run --mcp, a real restock.
    export_and_run(wb, window, wid, m, db, runner)
}

/// The centre of `w`, a widget inside the popover `pop`, in the X window coordinates of the
/// popover's parent surface (the toplevel): popup position + shadow offset + widget bounds.
fn popover_point(pop: &gtk::Popover, w: &gtk::Widget) -> Option<(i32, i32)> {
    let b = w.compute_bounds(pop)?;
    let (sx, sy) = pop.surface_transform();
    let popup = pop.surface()?.downcast::<gdk::Popup>().ok()?;
    let x = popup.position_x() + (sx + f64::from(b.x() + b.width() / 2.0)) as i32;
    let y = popup.position_y() + (sy + f64::from(b.y() + b.height() / 2.0)) as i32;
    Some((x, y))
}

/// A widget of another process found over AT-SPI: window-relative box and accessible name.
pub(crate) struct Found {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) name: String,
}

/// Looks up `queries` (`ROLE|NAME`, NAME may end in `*`) in the app `app` over AT-SPI with
/// `scripts/tour-atspi.py`, waiting up to `secs`. `None` unless every query matched.
pub(crate) fn atspi(app: &str, secs: u32, queries: &[&str]) -> Option<Vec<Found>> {
    let script =
        std::env::var_os("OPENUI_TOUR_ATSPI").map_or_else(|| PathBuf::from("scripts/tour-atspi.py"), PathBuf::from);
    let mut cmd = Command::new("python3");
    cmd.arg("-I").arg(&script).arg(app).arg(secs.to_string()).args(queries);
    let out = output(&mut cmd, Duration::from_secs(u64::from(secs) + 10))?;
    out.lines()
        .map(|l| {
            let (geo, name) = l.split_once('\t')?;
            let n: Vec<i32> = geo.split(' ').filter_map(|v| v.parse().ok()).collect();
            (n.len() == 4).then(|| Found { x: n[0], y: n[1], w: n[2], h: n[3], name: name.to_string() })
        })
        .collect()
}

/// Moves the real pointer to the centre of `f` in X window `wid` and clicks it.
fn click_found(wid: &str, f: &Found) -> bool {
    let (x, y) = (f.x + f.w / 2, f.y + f.h / 2);
    xdo(&["mousemove", "--window", wid, &x.to_string(), &y.to_string()]) && {
        wait(450);
        xdo(&["click", "1"])
    }
}

/// The finished restock board -> Export -> Save program (.oui)… (the real menu and file dialog)
/// -> `openui-gtk-run FILE --mcp "inventory-mcp --db DB"` in its own window -> one restock
/// clicked there, answered by the MCP server from the same SQLite file.
fn export_and_run(
    wb: &Rc<Workbench>,
    window: &adw::Window,
    wid: &str,
    m: &mut Markers,
    db: &Path,
    runner: &mut Option<Runner>,
) -> bool {
    let view = wb.replay.view.clone();
    let dir = db.parent().filter(|p| !p.as_os_str().is_empty()).map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let db_name = db.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    // a. The restock board once more (dark theme: the runner window will stand out), then Export.
    wb.set_theme(Theme::Dark);
    m.mark("export", "Export  Save program (.oui) writes the finished screen as a plain OpenUI Lang file");
    wb.set_speed(4.0);
    wb.play_recording(index_of(wb, "inventory-restock"));
    pump_until(Duration::from_secs(20), || wb.replay.stream_state() == StreamState::Done);
    pump_until(Duration::from_secs(5), || view.query_status("items").is_some_and(|s| s.has_result));
    pump_until(Duration::from_secs(3), || wb.export_enabled());
    click(window, wid, wb.export_button.upcast_ref());
    let pop = wb.export_button.popover();
    pump_until(Duration::from_secs(3), || pop.as_ref().is_some_and(|p| p.is_mapped()));
    wait(300);
    let item = pop.as_ref().and_then(|p| {
        descendants::<gtk::Label>(p.upcast_ref()).into_iter().find(|l| l.text().starts_with("Save program"))
    });
    match pop.as_ref().zip(item.as_ref()).and_then(|(p, l)| popover_point(p, l.upcast_ref())) {
        Some((x, y)) => {
            xdo(&["mousemove", "--window", wid, &x.to_string(), &y.to_string()]);
            wait(500);
            xdo(&["click", "1"]);
        }
        None => eprintln!("tour: Save program menu item not found"),
    }
    // GTK's own file dialog (no portal under capture-demo.sh): our folder, then a real Save click.
    let mut dialog = None;
    pump_until(Duration::from_secs(4), || {
        dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Window>().ok())
            .find(|w| w.title().as_deref() == Some("Save program") && w.is_visible());
        dialog.is_some()
    });
    let path = dir.join("inventory-restock.oui");
    match dialog {
        Some(d) => {
            #[allow(deprecated)]
            if let Some(fc) = d.dynamic_cast_ref::<gtk::FileChooser>() {
                let _ = fc.set_current_folder(Some(&gio::File::for_path(&dir)));
            }
            let did = window_named("Save program").unwrap_or_default();
            if !did.is_empty() {
                let (x, y) = ((window.width() - d.width()) / 2, (window.height() - d.height()) / 2);
                xdo(&["windowmove", &did, &x.max(0).to_string(), &y.max(0).to_string()]);
            }
            wait(700);
            let save = descendants::<gtk::Button>(d.upcast_ref())
                .into_iter()
                .find(|b| label_texts(b.upcast_ref()).iter().any(|t| t == "Save"));
            match save {
                Some(b) if !did.is_empty() => {
                    click(&d, &did, b.upcast_ref());
                }
                _ => eprintln!("tour: no Save button in the file dialog"),
            }
        }
        None => {
            eprintln!("tour: file dialog not found (portal?); saving through the same export function");
            xdo(&["key", "Escape"]);
            wb.export_oui_with_toast(&path);
        }
    }
    pump_until(Duration::from_secs(4), || path.is_file());
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!("tour: {} was not written", path.display());
        return false;
    };
    println!("tour: exported {} ({} bytes)", path.display(), text.len());
    wait(800);

    // b. One command: the runner with the inventory MCP server on the same database file.
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let bin_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let (run_bin, mcp_bin) = (bin_dir.join("openui-gtk-run"), bin_dir.join("inventory-mcp"));
    if !run_bin.is_file() || !mcp_bin.is_file() {
        eprintln!("tour: openui-gtk-run and inventory-mcp must sit next to {}", bin_dir.display());
        return false;
    }
    m.mark_card(
        "command",
        "One command opens the file as its own app  its tools come from a local MCP server",
        &format!("openui-gtk-run {file_name} --mcp \"inventory-mcp --db {db_name}\""),
    );
    let card_from = std::time::Instant::now();
    let child = Command::new(&run_bin)
        .current_dir(&dir)
        .arg(&file_name)
        .arg("--mcp")
        .arg(format!("'{}' --db '{db_name}'", mcp_bin.display()))
        .spawn();
    match child {
        Ok(c) => *runner = Some(Runner(c)),
        Err(e) => {
            eprintln!("tour: cannot start {}: {e}", run_bin.display());
            return false;
        }
    }
    let title = oui::parse(&text).header.and_then(|h| h.title).unwrap_or_else(|| "inventory-restock".into());
    let Some(rwid) = window_named(&title) else {
        eprintln!("tour: runner window '{title}' never appeared");
        return false;
    };
    // No window manager on the capture display: place and size it ourselves.
    // Flush right, tall enough to cover the Workbench's "Saved" toast.
    xdo(&["windowsize", &rwid, "1320", "920"]);
    xdo(&["windowmove", &rwid, "600", "45"]);
    let Some(found) = atspi("openui-gtk-run", 15, &["push button|Restock *", "push button|Restock"]) else {
        eprintln!("tour: runner rows or Restock button not found over AT-SPI");
        return false;
    };
    let rest = Duration::from_millis(2100).saturating_sub(card_from.elapsed());
    wait(rest.as_millis() as u64);

    // c. A restock through the runner's real widgets: the MCP server writes the SQLite file.
    m.mark("runner", "openui-gtk-run  a separate native window  rows live from the inventory-mcp server");
    let item_name = found[0].name.trim_start_matches("Restock ").to_string();
    let filter = inventory::Filter { search: item_name.clone(), ..Default::default() };
    let sku_before = wb.db.borrow().list_items(&filter, 1).ok().and_then(|rows| {
        rows.first().map(|r| (r["sku"].as_str().unwrap_or("").to_string(), r["on_hand"].as_i64().unwrap_or(-1)))
    });
    wait(400);
    click_found(&rwid, &found[0]);
    wait(450);
    click_found(&rwid, &found[1]);
    let result = atspi("openui-gtk-run", 8, &["label|Restocked *"]).and_then(|f| f.into_iter().next()).map(|f| f.name);
    println!("tour: runner result: {result:?}");
    if let Some((sku, before)) = &sku_before {
        let after = wb.db.borrow().on_hand(sku).unwrap_or(-1);
        println!("tour: database {sku} ({item_name}) on hand {before} -> {after}");
    }
    let Some(result) = result else { return false };
    m.mark(
        "mcp-restocked",
        &format!("{}  restock_item ran in the MCP server  one SQLite write", result.replace(':', "")),
    );
    wait(1900);
    m.mark("mcp-claim", "Exported screen + any MCP server = a native app with real data");
    wait(2400);
    true
}
