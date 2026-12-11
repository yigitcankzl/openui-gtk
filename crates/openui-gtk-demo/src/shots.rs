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
