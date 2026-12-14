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
    // Charts drawn final at once (no grow-in caught mid-way).
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(false);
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

/// The hero screens: `(recording id, file stem, a query whose result means "loaded")`.
pub const HERO: &[(&str, &str, &str)] = &[
    ("sales-dashboard", "sales-dashboard", "overview"),
    ("ops-board", "ops-board", "ops"),
    ("inventory-dashboard", "inventory-dashboard", "summary"),
];

/// `--hero-screenshots DIR [--hero-width W] [--hero-font-scale S]`: each hero program (the
/// authored recording's program, run against freshly reset demo databases through the real
/// host tools) in its own window at `W` px (default 1014, the width the Workbench's center
/// panel gives a view on a 1920x1080 screen), light and dark, at its natural height; then each
/// one replayed in the Workbench's Recordings tab (1920x1080 without and with the inspector,
/// 1480x920). `S` scales every font (1.25 is the desktop's large-text setting).
/// Animations are off, so every PNG is the settled final frame. Run under Xvfb with `--db`
/// pointing at a scratch inventory file (the triage and sales stores go next to it), on a
/// screen wider than 3000 px: Xvfb's pointer starts at the screen's center, which then lies
/// outside every window, so no chart shows a hover tooltip.
pub fn hero_shots(dir: &Path, db: &Path, width: i32, font_scale: f64) -> gtk::glib::ExitCode {
    if let Err(e) = adw::init() {
        eprintln!("libadwaita init failed: {e}");
        return gtk::glib::ExitCode::FAILURE;
    }
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(false);
        if font_scale != 1.0 {
            s.set_gtk_xft_dpi((96.0 * 1024.0 * font_scale).round() as i32);
        }
    }
    let _ = std::fs::create_dir_all(dir);
    let wb = match workbench::build(db) {
        Ok(wb) => wb,
        Err(e) => {
            eprintln!("{e}");
            return gtk::glib::ExitCode::FAILURE;
        }
    };
    for result in [
        wb.db.borrow_mut().reset().map_err(|e| e.to_string()),
        wb.triage.borrow_mut().reset().map_err(|e| e.to_string()),
        wb.sales.borrow_mut().reset().map_err(|e| e.to_string()),
    ] {
        if let Err(e) = result {
            eprintln!("reset: {e}");
            return gtk::glib::ExitCode::FAILURE;
        }
    }
    let mut failed = 0;
    let mut report = |name: &str, result: Result<(), String>| match result {
        Ok(()) => println!("wrote {}", dir.join(name).display()),
        Err(e) => {
            failed += 1;
            eprintln!("{name}: {e}");
        }
    };
    let program = |id: &str| wb.entries.borrow().iter().find(|e| e.recording.id == id).map(|e| e.recording.full_text());
    let style = adw::StyleManager::default();
    for (id, stem, ready) in HERO {
        let Some(source) = program(id) else {
            report(stem, Err(format!("no recording {id}")));
            continue;
        };
        for (theme, scheme, suffix) in
            [(Theme::Light, adw::ColorScheme::ForceLight, "light"), (Theme::Dark, adw::ColorScheme::ForceDark, "dark")]
        {
            style.set_color_scheme(scheme);
            let view = openui_gtk::OpenUiView::new(wb.library.clone(), openui_gtk::ViewOptions::default());
            inventory::register_tools(&view, &wb.db).expect("inventory tools");
            sales::register_tools(&view, &wb.sales).expect("sales tools");
            let _ = view.set_theme(theme);
            let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
            page.set_margin_top(28);
            page.set_margin_bottom(28);
            page.set_margin_start(32);
            page.set_margin_end(32);
            page.append(&view.widget());
            let window = gtk::Window::builder().default_width(width + 64).default_height(1600).child(&page).build();
            window.present();
            let _ = view.set_program(&source);
            pump_until(Duration::from_secs(10), || {
                view.query_status(ready).is_some_and(|s| s.has_result && !s.loading) && view.pending_tool_calls() == 0
            });
            pump_until(Duration::from_millis(400), || false);
            // Crop at where the content ends (the lowest card), so the PNG is the whole screen
            // and nothing more.
            let bottom = content_bottom(&view.widget(), &view.widget());
            let name = format!("{stem}-{suffix}.png");
            report(&name, save_framed(&view.widget(), &dir.join(&name), bottom, (32, 28)));
            window.destroy();
            pump_until(Duration::from_millis(100), || false);
        }
    }
    style.set_color_scheme(adw::ColorScheme::Default);

    // The same programs replayed in the Workbench's Recordings tab: maximized on a 1920x1080
    // screen with the inspector hidden and shown (the default), and at the 1480x920 default
    // window size.
    let window = adw::Window::builder().default_width(1920).default_height(1080).content(&wb.root).build();
    window.present();
    pump_until(Duration::from_secs(2), || window.width() > 0);
    wb.stack.set_visible_child_name("recordings");
    wb.set_speed(0.0);
    for (prefix, (w, h), inspector) in [
        ("workbench", (1920, 1080), false),
        ("workbench-inspector", (1920, 1080), true),
        ("workbench-1480", (1480, 920), true),
    ] {
        window.set_default_size(w, h);
        pump_until(Duration::from_secs(2), || window.width() == w && window.height() == h);
        wb.set_inspector_visible(inspector);
        for (id, stem, ready) in HERO {
            for (theme, suffix) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
                wb.set_theme(theme);
                wb.play_recording(index_of(&wb, id));
                pump_until(Duration::from_secs(10), || wb.replay.stream_state() == StreamState::Done);
                openui_gtk_run::runner::settle(&wb.replay.view, Duration::from_secs(10));
                pump_until(Duration::from_secs(5), || wb.replay.view.query_status(ready).is_some_and(|s| s.has_result));
                pump_until(Duration::from_millis(400), || false);
                println!("{prefix} {id}: the replayed view is {} px wide", wb.replay.view.widget().width());
                let name = format!("{prefix}-{stem}-{suffix}.png");
                report(&name, save_png(window.upcast_ref(), &dir.join(&name)));
            }
        }
    }
    window.destroy();
    if failed > 0 { gtk::glib::ExitCode::FAILURE } else { gtk::glib::ExitCode::SUCCESS }
}

/// The lowest bottom edge of a mapped card (or chart, table) under `root`, in `window`
/// coordinates.
fn content_bottom(root: &gtk::Widget, window: &gtk::Widget) -> i32 {
    let mut bottom = 0.0f32;
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if !w.is_mapped() {
            continue;
        }
        if ["openui-card", "openui-chart", "openui-table"].iter().any(|c| w.has_css_class(c))
            && let Some(b) = w.compute_bounds(window)
        {
            bottom = bottom.max(b.y() + b.height());
        }
        let mut c = w.first_child();
        while let Some(child) = c {
            c = child.next_sibling();
            stack.push(child);
        }
    }
    bottom.ceil() as i32
}

/// Renders the top `height` px of `view` with a margin of `(x, y)` px around it in the view's
/// own background color (sampled near its top-left corner), so the frame matches every theme.
fn save_framed(view: &gtk::Widget, path: &Path, height: i32, (mx, my): (i32, i32)) -> Result<(), String> {
    let (w, h) = (view.width(), view.height().min(height.max(1)));
    if w <= 0 || h <= 0 {
        return Err(format!("view has no size ({w}x{h})"));
    }
    let snapshot = gtk::Snapshot::new();
    gtk::WidgetPaintable::new(Some(view)).snapshot(&snapshot, w as f64, view.height() as f64);
    let node = snapshot.to_node().ok_or("empty snapshot")?;
    let renderer = view.native().and_then(|n| n.renderer()).ok_or("no renderer")?;
    let texture = renderer.render_texture(node, Some(&gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
    let stride = texture.width() as usize * 4;
    let mut pixels = vec![0u8; stride * texture.height() as usize];
    // GDK's default memory format is premultiplied BGRA on little-endian: Cairo's ARGB32.
    texture.download(&mut pixels, stride);
    // A pixel just inside the corner (the outermost one can be an edge highlight).
    let at = 3 * stride + 3 * 4;
    let canvas = (pixels[at + 2] as f64 / 255.0, pixels[at + 1] as f64 / 255.0, pixels[at] as f64 / 255.0);
    let inner = gtk::cairo::ImageSurface::create_for_data(
        pixels,
        gtk::cairo::Format::ARgb32,
        texture.width(),
        texture.height(),
        stride as i32,
    )
    .map_err(|e| e.to_string())?;
    let out = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, w + 2 * mx, h + 2 * my)
        .map_err(|e| e.to_string())?;
    let cr = gtk::cairo::Context::new(&out).map_err(|e| e.to_string())?;
    cr.set_source_rgb(canvas.0, canvas.1, canvas.2);
    cr.paint().map_err(|e| e.to_string())?;
    cr.set_source_surface(&inner, mx as f64, my as f64).map_err(|e| e.to_string())?;
    cr.paint().map_err(|e| e.to_string())?;
    drop(cr);
    out.flush();
    let (ow, oh, ostride) = (out.width(), out.height(), out.stride() as usize);
    let data = out.take_data().map_err(|e| e.to_string())?;
    let bytes = gtk::glib::Bytes::from(&data[..]);
    let texture = gtk::gdk::MemoryTexture::new(ow, oh, gtk::gdk::MemoryFormat::B8g8r8a8Premultiplied, &bytes, ostride);
    texture.save_to_png(path).map_err(|e| e.to_string())
}

/// Placeholders on the live mounted widgets of a view (sized shimmer blocks for statements a
/// list names before they arrive).
fn pending_count(view: &openui_gtk::OpenUiView) -> usize {
    fn walk(n: &openui_gtk::RenderNode, view: &openui_gtk::OpenUiView) -> usize {
        let me = usize::from(
            n.component == openui_gtk::PENDING_COMPONENT && view.widget_for_key(&n.key.to_string()).is_some(),
        );
        me + n.children().iter().map(|c| walk(c.node, view)).sum::<usize>()
    }
    view.render_tree().map_or(0, |t| walk(&t, view))
}

/// `--placeholder-shots DIR`: plays the authored restock board and the four live-model
/// recordings in the real Workbench (default options: placeholders on), pauses after a fifth
/// of the stream at a moment with placeholders on screen (half way if the program never shows
/// one), saves the window, then plays to the end and checks that none is left. Writes
/// `DIR/report.json`.
pub fn placeholder_shots(dir: &Path, db: &Path) -> gtk::glib::ExitCode {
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
    let window = adw::Window::builder().default_width(1480).default_height(920).content(&wb.root).build();
    window.present();
    pump_until(Duration::from_secs(2), || window.width() > 0);
    wb.set_theme(Theme::Light);
    wb.stack.set_visible_child_name("recordings");
    let mut report = Vec::new();
    let mut ok = true;
    for id in [
        "inventory-restock",
        "live-default-coffee-kpis",
        "live-default-laptops",
        "live-iui-cooking-signup",
        "live-iui-lisbon-trip",
    ] {
        let Some(index) = wb.entries.borrow().iter().position(|e| e.recording.id == id) else {
            eprintln!("{id}: not in the recordings list");
            ok = false;
            continue;
        };
        wb.set_speed(1.0);
        wb.play_recording(index);
        let total = wb.player.borrow().as_ref().map_or(1, |p| p.recording().chunks.len()).max(1);
        let progress = || wb.player.borrow().as_ref().map_or(total, |p| p.position());
        let finished = || wb.player.borrow().as_ref().is_none_or(|p| p.state() == PlayerState::Finished);
        // Pause where placeholders are on screen after a fifth of the stream; if none are left
        // once paused (they were replaced in between), play on and try again. Programs written
        // inline (no statement referenced before it is defined) never show one: shot at half way.
        let mut seen = 0usize;
        let mut at = None;
        let mut in_shot = 0usize;
        loop {
            pump_until(Duration::from_secs(120), || {
                if finished() {
                    return true;
                }
                let n = pending_count(&wb.replay.view);
                seen = seen.max(n);
                n > 0 && progress() * 5 >= total
            });
            if finished() {
                break;
            }
            wb.toggle_pause();
            pump_until(Duration::from_millis(300), || false);
            in_shot = pending_count(&wb.replay.view);
            if in_shot > 0 {
                at = Some(progress());
                break;
            }
            wb.toggle_pause();
        }
        let shot = format!("{id}-midstream.png");
        let mut saved = false;
        if at.is_none() {
            // Replay from the start and stop half way for the inline case.
            wb.set_speed(1.0);
            wb.play_recording(index);
            pump_until(Duration::from_secs(120), || finished() || progress() * 2 >= total);
            if !finished() {
                wb.toggle_pause();
                pump_until(Duration::from_millis(300), || false);
                at = Some(progress());
            }
        }
        if at.is_some() {
            match save_png(window.upcast_ref(), &dir.join(&shot)) {
                Ok(()) => saved = true,
                Err(e) => eprintln!("{shot}: {e}"),
            }
            wb.toggle_pause();
        }
        wb.set_speed(0.0);
        pump_until(Duration::from_secs(60), finished);
        pump_until(Duration::from_secs(10), || wb.replay.stream_state() == StreamState::Done);
        pump_until(Duration::from_millis(300), || false);
        let left = pending_count(&wb.replay.view);
        let end = format!("{id}-end.png");
        let _ = save_png(window.upcast_ref(), &dir.join(&end));
        let pass = saved && left == 0;
        ok &= pass;
        println!(
            "{} {id}: {in_shot} placeholders in the mid-stream shot (chunk {:?} of {total}), up to {seen} during the \
             stream, {left} left at the end",
            if pass { "PASS" } else { "FAIL" },
            at
        );
        report.push(serde_json::json!({
            "recording": id, "chunks": total, "pausedAtChunk": at, "placeholdersInShot": in_shot,
            "maxPlaceholders": seen, "placeholdersAtEnd": left, "midstream": saved.then_some(shot), "end": end,
            "pass": pass,
        }));
    }
    let doc = serde_json::json!({
        "what": "placeholders (on by default) in the real Workbench, mid-stream and at the end",
        "options": "ViewOptions::default()",
        "recordings": report,
    });
    let _ = std::fs::write(dir.join("report.json"), serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n");
    if ok { gtk::glib::ExitCode::SUCCESS } else { gtk::glib::ExitCode::FAILURE }
}
