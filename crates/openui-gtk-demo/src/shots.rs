//! `--workbench-screenshots DIR`: drives the real Workbench (real recordings, real database,
//! real SDK) into a few states and saves each window as a PNG. Run it under Xvfb.

use std::path::Path;
use std::time::Duration;

use adw::prelude::*;
use openui_gtk::Theme;
use openui_gtk::transport::PlayerState;

use crate::studio::StreamState;
use crate::workbench::{self, Workbench};
use crate::{pump_until, save_png};

fn index_of(wb: &Workbench, id: &str) -> usize {
    wb.entries.borrow().iter().position(|e| e.recording.id == id).unwrap_or(0)
}

/// Selects the first tree node whose statement is `stmt`.
fn select_statement(wb: &Workbench, stmt: &str) {
    let key = wb.replay.inspector.nodes().into_iter().find(|n| n.statement.as_deref() == Some(stmt)).map(|n| n.key);
    wb.replay.select(key);
    wb.replay.refresh();
}

pub fn run(dir: &Path, db: &Path) -> gtk::glib::ExitCode {
    if let Err(e) = adw::init() {
        eprintln!("libadwaita init failed: {e}");
        return gtk::glib::ExitCode::FAILURE;
    }
    let _ = std::fs::create_dir_all(dir);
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
    if let Err(e) = wb.triage.borrow_mut().reset() {
        eprintln!("reset: {e}");
    }
    let window = adw::Window::builder().default_width(1480).default_height(920).content(&wb.root).build();
    window.present();
    pump_until(Duration::from_secs(2), || window.width() > 0);
    let mut failed = 0;
    let mut shot = |name: &str| {
        pump_until(Duration::from_millis(350), || false);
        let path = dir.join(name);
        match save_png(window.upcast_ref(), &path) {
            Ok(()) => println!("wrote {}", path.display()),
            Err(e) => {
                failed += 1;
                eprintln!("{name}: {e}");
            }
        }
    };

    // 1. Replay mid-stream, light, inspector open on the tree with a selected node.
    wb.set_theme(Theme::Light);
    wb.stack.set_visible_child_name("recordings");
    wb.set_speed(2.0);
    wb.play_recording(index_of(&wb, "inventory-restock"));
    let total = wb.player.borrow().as_ref().map_or(1, |p| p.recording().chunks.len());
    pump_until(Duration::from_secs(30), || {
        wb.player.borrow().as_ref().is_some_and(|p| p.position() * 100 >= total * 62)
    });
    wb.toggle_pause();
    pump_until(Duration::from_millis(200), || false);
    select_statement(&wb, "searchBox");
    shot("01-replay-midstream-light.png");

    // 2. Finished: queries ran against the demo DB.
    wb.set_speed(0.0);
    wb.toggle_pause();
    pump_until(Duration::from_secs(10), || wb.replay.stream_state() == StreamState::Done);
    pump_until(Duration::from_secs(5), || wb.replay.view.query_status("items").is_some_and(|s| s.has_result));
    select_statement(&wb, "restockCard");
    shot("02-inventory-complete-light.png");
    wb.replay.show_page("effects");
    shot("03-effects-light.png");

    // 3. Dark theme, same program state, metrics page.
    wb.set_theme(Theme::Dark);
    wb.replay.show_page("metrics");
    shot("04-inventory-metrics-dark.png");
    wb.replay.show_page("tree");
    select_statement(&wb, "rows");
    shot("05-inventory-tree-dark.png");

    // 4. Stock dashboard (Table + Chart), light.
    wb.set_theme(Theme::Light);
    wb.play_recording(index_of(&wb, "inventory-dashboard"));
    pump_until(Duration::from_secs(10), || wb.replay.stream_state() == StreamState::Done);
    pump_until(Duration::from_secs(5), || wb.replay.view.query_status("summary").is_some_and(|s| s.has_result));
    select_statement(&wb, "chart");
    shot("06-inventory-dashboard-light.png");
    wb.set_theme(Theme::Dark);

    // 5. System overview, dark, inspector hidden.
    wb.play_recording(index_of(&wb, "system-overview"));
    pump_until(Duration::from_secs(10), || {
        wb.player.borrow().as_ref().is_some_and(|p| p.state() == PlayerState::Finished)
    });
    pump_until(Duration::from_secs(5), || wb.replay.view.query_status("cpu").is_some_and(|s| s.has_result));
    wb.set_inspector_visible(false);
    shot("07-system-overview-dark.png");
    wb.set_inspector_visible(true);

    // 6. The third host: the triage board replayed against the triage tracker, light.
    wb.set_theme(Theme::Light);
    wb.play_recording(index_of(&wb, "triage-board"));
    pump_until(Duration::from_secs(10), || wb.replay.stream_state() == StreamState::Done);
    pump_until(Duration::from_secs(5), || wb.replay.view.query_status("issues").is_some_and(|s| s.has_result));
    select_statement(&wb, "table");
    shot("10-triage-board-light.png");

    // 7. Live tab (off without environment) and the gallery, light.
    wb.set_theme(Theme::Light);
    wb.stack.set_visible_child_name("live");
    shot("08-live-tab-light.png");
    wb.stack.set_visible_child_name("gallery");
    shot("09-gallery-light.png");

    window.destroy();
    if failed > 0 { gtk::glib::ExitCode::FAILURE } else { gtk::glib::ExitCode::SUCCESS }
}

/// Renders `window` and its open `popover` (a separate surface: an X grab without a
/// compositor would paint its transparent shadow black) into one PNG.
fn save_png_with_popover(window: &gtk::Widget, popover: &gtk::Popover, path: &Path) -> Result<(), String> {
    use gtk::graphene::{Point, Rect};
    let (w, h) = (window.width(), window.height());
    let snapshot = gtk::Snapshot::new();
    gtk::WidgetPaintable::new(Some(window)).snapshot(&snapshot, w as f64, h as f64);
    let surface = popover.surface().ok_or("the popover is not shown")?;
    let popup = surface.downcast::<gtk::gdk::Popup>().map_err(|_| "not a popup surface")?;
    snapshot.save();
    snapshot.translate(&Point::new(popup.position_x() as f32, popup.position_y() as f32));
    gtk::WidgetPaintable::new(Some(popover)).snapshot(&snapshot, popover.width() as f64, popover.height() as f64);
    snapshot.restore();
    let node = snapshot.to_node().ok_or("empty snapshot")?;
    let renderer = window.native().and_then(|n| n.renderer()).ok_or("no renderer")?;
    let texture = renderer.render_texture(node, Some(&Rect::new(0.0, 0.0, w as f32, h as f32)));
    texture.save_to_png(path).map_err(|e| e.to_string())
}

/// `--export-screenshots DIR`: the Export menu (disabled with nothing rendered, enabled after a
/// replay), the toast after "Save program (.oui)", and `openui-gtk-run` showing the exported
/// file (its own `--screenshot`). Run under Xvfb; the runner binary must be built next to this one.
pub fn export_shots(dir: &Path, db: &Path) -> gtk::glib::ExitCode {
    if let Err(e) = adw::init() {
        eprintln!("libadwaita init failed: {e}");
        return gtk::glib::ExitCode::FAILURE;
    }
    let _ = std::fs::create_dir_all(dir);
    let scratch = std::env::temp_dir().join(format!("openui-export-shots-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&scratch);
    let wb = match workbench::build(db) {
        Ok(wb) => wb,
        Err(e) => {
            eprintln!("{e}");
            return gtk::glib::ExitCode::FAILURE;
        }
    };
    let _ = wb.db.borrow_mut().reset();
    let (w, h) = (1480, 920);
    let window = adw::Window::builder().default_width(w).default_height(h).content(&wb.root).build();
    window.present();
    pump_until(Duration::from_secs(2), || window.width() > 0);
    wb.set_theme(Theme::Light);
    let mut failed = 0;
    let mut report = |name: &str, result: Result<(), String>| match result {
        Ok(()) => println!("wrote {}", dir.join(name).display()),
        Err(e) => {
            failed += 1;
            eprintln!("{name}: {e}");
        }
    };
    let menu_shot = |name: &str| {
        pump_until(Duration::from_millis(500), || false);
        match wb.export_button.popover() {
            Some(p) => save_png_with_popover(window.upcast_ref(), &p, &dir.join(name)),
            None => Err("no popover".into()),
        }
    };

    // 1. Nothing rendered yet: the menu's items are disabled.
    wb.stack.set_visible_child_name("recordings");
    wb.export_button.popup();
    report("01-export-menu-disabled.png", menu_shot("01-export-menu-disabled.png"));
    wb.export_button.popdown();

    // 2. After a replay: enabled.
    wb.set_speed(0.0);
    wb.play_recording(index_of(&wb, "inventory-restock"));
    pump_until(Duration::from_secs(10), || wb.replay.stream_state() == StreamState::Done);
    openui_gtk_run::runner::settle(&wb.replay.view, Duration::from_secs(10));
    wb.set_inspector_visible(false);
    wb.export_button.popup();
    report("02-export-menu.png", menu_shot("02-export-menu.png"));
    wb.export_button.popdown();

    // 3. Save program (.oui): the toast names the file.
    let oui = scratch.join("inventory-restock.oui");
    wb.export_oui_with_toast(&oui);
    pump_until(Duration::from_millis(600), || false);
    report("03-export-saved-toast.png", save_png(window.upcast_ref(), &dir.join("03-export-saved-toast.png")));
    window.destroy();
    pump_until(Duration::from_millis(300), || false);

    // 4. The runner opens the exported file in its own window.
    let runner = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("openui-gtk-run")));
    match runner.filter(|r| r.is_file()) {
        Some(runner) => {
            let png = dir.join("04-runner-window.png");
            let out = std::process::Command::new(&runner)
                .arg("--screenshot")
                .arg(&png)
                .arg(&oui)
                .env_remove("DBUS_SESSION_BUS_ADDRESS")
                .output();
            match out {
                Ok(o) if o.status.success() => report("04-runner-window.png", Ok(())),
                Ok(o) => report("04-runner-window.png", Err(String::from_utf8_lossy(&o.stderr).to_string())),
                Err(e) => report("04-runner-window.png", Err(e.to_string())),
            }
        }
        None => {
            failed += 1;
            eprintln!("openui-gtk-run is not built next to this binary");
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    if failed > 0 { gtk::glib::ExitCode::FAILURE } else { gtk::glib::ExitCode::SUCCESS }
}
