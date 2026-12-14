//! OpenUI GTK Workbench: a libadwaita showcase for openui-gtk.
//!
//! ```text
//! cargo run -p openui-gtk-demo                                   # the Workbench
//! cargo run -p openui-gtk-demo -- --db FILE                      # another demo database
//! cargo run -p openui-gtk-demo -- --screenshots DIR              # gallery pages as PNG
//! cargo run -p openui-gtk-demo -- --workbench-screenshots DIR    # Workbench states as PNG
//! cargo run -p openui-gtk-demo -- --export-screenshots DIR       # Export menu + runner window (Xvfb)
//! cargo run -p openui-gtk-demo -- --hero-screenshots DIR --db FILE # hero screens, light and dark (Xvfb)
//! cargo run -p openui-gtk-demo -- --author-recordings recordings # rewrite the authored fixtures
//! cargo run -p openui-gtk-demo -- --tour MARKERS [--size WxH]     # scripted demo tour (Xvfb, see scripts/capture-demo.sh)
//! cargo run -p openui-gtk-demo -- --story EVENTS [--size WxH]   # story-video beats (Xvfb, see scripts/capture-story.sh)
//! cargo run -p openui-gtk-demo -- --replay ID [--export-oui FILE] [--export-app DIR] [--dump-tree FILE]
//!                                                  # headless export after a replay (Xvfb)
//! ```
//!
//! Live mode reads `OPENUI_MODEL`, `OPENAI_BASE_URL` and `OPENAI_API_KEY` from the
//! environment; without them the Live tab stays off and everything else works offline.

use std::path::{Path, PathBuf};
use std::time::Duration;

use adw::prelude::*;
use openui_gtk::{Library, Theme};
use openui_gtk_demo::{chrome, export, gallery, pump_until, recordings, save_png, shots, story, tour, workbench};

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

fn db_path(args: &[String]) -> PathBuf {
    arg_value(args, "--db")
        .or_else(|| std::env::var("OPENUI_INVENTORY_DB").ok())
        .map(PathBuf::from)
        .unwrap_or_else(inventory::db::default_path)
}

fn main() -> gtk::glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(dir) = arg_value(&args, "--author-recordings") {
        return match recordings::write_authored(Path::new(&dir)) {
            Ok(paths) => {
                for p in paths {
                    println!("wrote {}", p.display());
                }
                gtk::glib::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                gtk::glib::ExitCode::FAILURE
            }
        };
    }
    // Still screenshots show the settled design: no motion in the capture modes.
    if args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--screenshots" | "--export-screenshots" | "--workbench-screenshots" | "--hero-screenshots"
        )
    }) {
        openui_gtk::set_default_motion(false);
    }
    if args.iter().any(|a| a == "--screenshots") {
        let dir =
            PathBuf::from(arg_value(&args, "--screenshots").unwrap_or_else(|| "artifacts/screenshots/gallery".into()));
        return screenshots(&dir, arg_value(&args, "--only").as_deref());
    }
    if let Some(dir) = arg_value(&args, "--export-screenshots") {
        return shots::export_shots(Path::new(&dir), &db_path(&args));
    }
    if let Some(dir) = arg_value(&args, "--hero-screenshots") {
        let width = arg_value(&args, "--hero-width").and_then(|w| w.parse().ok()).unwrap_or(1014);
        let scale = arg_value(&args, "--hero-font-scale")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|s| (0.5..=3.0).contains(s))
            .unwrap_or(1.0);
        return shots::hero_shots(Path::new(&dir), &db_path(&args), width, scale);
    }
    if let Some(dir) = arg_value(&args, "--placeholder-shots") {
        return shots::placeholder_shots(Path::new(&dir), &db_path(&args));
    }
    if let Some(dir) = arg_value(&args, "--workbench-screenshots") {
        return shots::run(Path::new(&dir), &db_path(&args));
    }
    if let Some(markers) = arg_value(&args, "--tour") {
        let (w, h) = arg_value(&args, "--size")
            .and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
            .unwrap_or((1920, 980));
        return tour::run(Path::new(&markers), &db_path(&args), w, h);
    }
    if let Some(events) = arg_value(&args, "--story") {
        let (w, h) = arg_value(&args, "--size")
            .and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
            .unwrap_or((1900, 1000));
        return story::run(Path::new(&events), &db_path(&args), w, h);
    }
    if let Some(replay) = arg_value(&args, "--replay") {
        let opts = export::CliExport {
            replay,
            oui: arg_value(&args, "--export-oui").map(PathBuf::from),
            app: arg_value(&args, "--export-app").map(PathBuf::from),
            tree: arg_value(&args, "--dump-tree").map(PathBuf::from),
        };
        return export::run_cli(&db_path(&args), &opts);
    }
    let db = db_path(&args);
    let app = adw::Application::builder().application_id("dev.openui.gtk.Workbench").build();
    app.connect_activate(move |app| match workbench::build(&db) {
        Ok(wb) => {
            let window = adw::ApplicationWindow::builder()
                .application(app)
                .title("OpenUI GTK Workbench")
                .default_width(1480)
                .default_height(920)
                .content(&wb.root)
                .build();
            // The window owns the workbench: it lives until the window closes.
            window.connect_close_request(move |_| {
                let _ = &wb;
                gtk::glib::Propagation::Proceed
            });
            window.present();
        }
        Err(e) => eprintln!("cannot open the demo database: {e}"),
    });
    app.run_with_args(&args[..1])
}

/// Writes `<dir>/<Component>-<light|dark>.png` for every gallery page.
fn screenshots(dir: &Path, only: Option<&str>) -> gtk::glib::ExitCode {
    if let Err(e) = adw::init() {
        eprintln!("libadwaita init failed: {e}");
        return gtk::glib::ExitCode::FAILURE;
    }
    chrome::install();
    let _ = std::fs::create_dir_all(dir);
    let library = Library::intelligent_ui();
    let width = 900;
    let mut failed = 0;
    for (theme, scheme, suffix) in
        [(Theme::Light, adw::ColorScheme::ForceLight, "light"), (Theme::Dark, adw::ColorScheme::ForceDark, "dark")]
    {
        adw::StyleManager::default().set_color_scheme(scheme);
        for (component, _) in gallery::PAGES {
            if only.is_some_and(|o| o != *component) {
                continue;
            }
            let (page, views) = gallery::page(&library, component, theme);
            let window = gtk::Window::builder().decorated(false).default_width(width).default_height(200).build();
            window.set_child(Some(&page));
            window.present();
            pump_until(Duration::from_millis(400), || page.width() > 0);
            let (_, nat, _, _) = page.measure(gtk::Orientation::Vertical, width);
            window.set_default_size(width, nat.max(100));
            pump_until(Duration::from_millis(600), || page.height() >= nat);
            pump_until(Duration::from_millis(150), || false);
            let path = dir.join(format!("{component}-{suffix}.png"));
            match save_png(window.upcast_ref(), &path) {
                Ok(()) => println!("wrote {}", path.display()),
                Err(e) => {
                    failed += 1;
                    eprintln!("{component} {suffix}: {e}");
                }
            }
            for v in &views {
                let problems: Vec<String> =
                    v.diagnostics().iter().map(|d| format!("{}: {}", d.code, d.message)).collect();
                if !problems.is_empty() {
                    eprintln!("{component} {suffix} diagnostics: {problems:?}");
                }
            }
            window.destroy();
            drop(views);
        }
    }
    if failed > 0 { gtk::glib::ExitCode::FAILURE } else { gtk::glib::ExitCode::SUCCESS }
}
