//! OpenUI GTK Workbench (library part, shared by the binary and its GTK test).
//!
//! The Workbench is host code: it uses only the public `openui-gtk` API (with the
//! `adwaita` and `live` features) and the inventory and system example hosts.

use std::path::Path;
use std::time::{Duration, Instant};

use gtk::prelude::*;

pub mod chrome;
pub mod export;
pub mod gallery;
pub mod quota;
pub mod recordings;
pub mod shots;
pub mod story;
pub mod studio;
pub mod tour;
pub mod workbench;

/// Runs the main loop until `done()` or the timeout.
pub fn pump_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let ctx = gtk::glib::MainContext::default();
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

/// Renders `widget` (already shown in a window) to a PNG with the window's renderer.
pub fn save_png(widget: &gtk::Widget, path: &Path) -> Result<(), String> {
    let (w, h) = (widget.width(), widget.height());
    if w <= 0 || h <= 0 {
        return Err(format!("widget has no size ({w}x{h})"));
    }
    let paintable = gtk::WidgetPaintable::new(Some(widget));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, w as f64, h as f64);
    let node = snapshot.to_node().ok_or("empty snapshot")?;
    let renderer = widget.native().and_then(|n| n.renderer()).ok_or("no renderer")?;
    let texture = renderer.render_texture(node, Some(&gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
    texture.save_to_png(path).map_err(|e| e.to_string())
}
