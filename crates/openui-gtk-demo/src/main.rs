//! openui-gtk demo: a libadwaita component gallery generated from the pinned spec (the full
//! Live Workbench is milestone M6).
//!
//! ```text
//! cargo run -p openui-gtk-demo                          # gallery window
//! cargo run -p openui-gtk-demo -- --screenshots DIR     # every page, light and dark, as PNG
//! ```

mod gallery;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use openui_gtk::{Library, OpenUiView, Theme};

fn main() -> gtk::glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--screenshots") {
        let dir = PathBuf::from(args.get(i + 1).map_or("artifacts/screenshots/gallery", String::as_str));
        let only = args.iter().position(|a| a == "--only").and_then(|j| args.get(j + 1)).cloned();
        return screenshots(&dir, only.as_deref());
    }
    let app = adw::Application::builder().application_id("dev.openui.gtk.Demo").build();
    app.connect_activate(build_window);
    app.run_with_args(&args[..1])
}

fn build_window(app: &adw::Application) {
    gallery::install_chrome_css();
    let library = Library::intelligent_ui();
    let views: Rc<RefCell<Vec<OpenUiView>>> = Rc::default();
    let theme = Rc::new(std::cell::Cell::new(Theme::System));

    let content_scroller = gtk::ScrolledWindow::new();
    content_scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    let clamp = adw::Clamp::builder().maximum_size(900).tightening_threshold(700).build();
    content_scroller.set_child(Some(&clamp));

    let show = {
        let library = library.clone();
        let views = views.clone();
        let theme = theme.clone();
        let clamp = clamp.clone();
        move |component: &str| {
            let (page, page_views) = gallery::page(&library, component, theme.get());
            clamp.set_child(Some(&page));
            *views.borrow_mut() = page_views;
        }
    };

    let list = gtk::ListBox::new();
    list.add_css_class("navigation-sidebar");
    for (name, _) in gallery::PAGES {
        let row = gtk::Label::new(Some(name));
        row.set_xalign(0.0);
        list.append(&row);
    }
    let show_row = show.clone();
    list.connect_row_selected(move |_, row| {
        if let Some(i) = row.map(|r| r.index()) {
            show_row(gallery::PAGES[i as usize].0);
        }
    });
    let sidebar_scroller = gtk::ScrolledWindow::new();
    sidebar_scroller.set_child(Some(&list));
    let sidebar_view = adw::ToolbarView::new();
    sidebar_view.add_top_bar(&adw::HeaderBar::builder().title_widget(&adw::WindowTitle::new("Components", "")).build());
    sidebar_view.set_content(Some(&sidebar_scroller));

    let theme_names = ["System", "Light", "Dark", "High contrast"];
    let theme_pick = gtk::DropDown::from_strings(&theme_names);
    theme_pick.set_tooltip_text(Some("Theme"));
    {
        let views = views.clone();
        let theme = theme.clone();
        theme_pick.connect_selected_notify(move |d| {
            let (t, scheme) = match d.selected() {
                1 => (Theme::Light, adw::ColorScheme::ForceLight),
                2 => (Theme::Dark, adw::ColorScheme::ForceDark),
                3 => (Theme::HighContrast, adw::ColorScheme::Default),
                _ => (Theme::System, adw::ColorScheme::Default),
            };
            adw::StyleManager::default().set_color_scheme(scheme);
            theme.set(t);
            for v in views.borrow().iter() {
                let _ = v.set_theme(t);
            }
        });
    }
    let content_header = adw::HeaderBar::builder()
        .title_widget(&adw::WindowTitle::new("openui-gtk gallery", "Intelligent UI components, rendered natively"))
        .build();
    content_header.pack_end(&theme_pick);
    let content_view = adw::ToolbarView::new();
    content_view.add_top_bar(&content_header);
    content_view.set_content(Some(&content_scroller));

    let split = adw::NavigationSplitView::new();
    split.set_sidebar(Some(&adw::NavigationPage::new(&sidebar_view, "Components")));
    split.set_content(Some(&adw::NavigationPage::new(&content_view, "Gallery")));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("openui-gtk gallery")
        .default_width(1180)
        .default_height(820)
        .content(&split)
        .build();
    list.select_row(list.row_at_index(0).as_ref());
    window.present();
}

/// Runs the main loop until `done()` or the timeout.
fn pump_until(timeout: Duration, mut done: impl FnMut() -> bool) {
    let ctx = gtk::glib::MainContext::default();
    let start = Instant::now();
    while start.elapsed() < timeout {
        while ctx.iteration(false) {}
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Renders `widget` (already shown in a window) to a PNG with the window's renderer.
fn save_png(widget: &gtk::Widget, path: &Path) -> Result<(), String> {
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

/// Writes `<dir>/<Component>-<light|dark>.png` for every gallery page.
fn screenshots(dir: &Path, only: Option<&str>) -> gtk::glib::ExitCode {
    if let Err(e) = adw::init() {
        eprintln!("libadwaita init failed: {e}");
        return gtk::glib::ExitCode::FAILURE;
    }
    gallery::install_chrome_css();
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
