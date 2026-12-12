//! Standalone sales and ops host: the authored sales dashboard and incident board over the
//! seeded SQLite demo store, with a light/dark switch and a reset button.
//!
//! ```text
//! cargo run -p sales                 # uses $XDG_DATA_HOME/openui-gtk/sales-demo.sqlite
//! cargo run -p sales -- --db FILE    # another demo store file
//! ```

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, Theme, ViewOptions};
use sales::{PROGRAMS, SharedStore, Store};

fn main() -> gtk::glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let path = args
        .iter()
        .position(|a| a == "--db")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(sales::db::default_path);
    let app = gtk::Application::builder().application_id("dev.openui.gtk.Sales").build();
    app.connect_activate(move |app| build(app, &path));
    app.run_with_args(&args[..1])
}

fn build(app: &gtk::Application, path: &std::path::Path) {
    let db: SharedStore = match Store::open(path) {
        Ok(db) => Rc::new(RefCell::new(db)),
        Err(e) => {
            eprintln!("cannot open {}: {e}", path.display());
            return;
        }
    };
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Sales and ops")
        .default_width(1280)
        .default_height(940)
        .build();
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    sales::register_tools(&view, &db).expect("tools");

    let titles: Vec<&str> = PROGRAMS.iter().map(|p| p.1).collect();
    let pick = gtk::DropDown::from_strings(&titles);
    let refresh = gtk::Button::from_icon_name("view-refresh-symbolic");
    refresh.set_tooltip_text(Some("Refresh queries"));
    let dark = gtk::ToggleButton::builder().icon_name("weather-clear-night-symbolic").tooltip_text("Dark").build();
    let v = view.clone();
    dark.connect_toggled(move |b| {
        let _ = v.set_theme(if b.is_active() { Theme::Dark } else { Theme::Light });
    });
    let reset = gtk::Button::with_label("Reset demo data");
    reset.set_tooltip_text(Some(&format!("Re-seed {}", path.display())));
    let header = gtk::HeaderBar::new();
    header.pack_start(&pick);
    header.pack_end(&reset);
    header.pack_end(&refresh);
    header.pack_end(&dark);
    window.set_titlebar(Some(&header));

    let show = {
        let view = view.clone();
        move |i: usize| {
            view.reset();
            let _ = view.set_program(PROGRAMS[i].3);
        }
    };
    show(0);
    pick.connect_selected_notify(move |d| show(d.selected() as usize));
    let v = view.clone();
    refresh.connect_clicked(move |_| v.refresh());
    let v = view.clone();
    reset.connect_clicked(move |_| {
        if let Err(e) = db.borrow_mut().reset() {
            eprintln!("reset failed: {e}");
        }
        v.refresh();
    });

    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).build();
    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    page.append(&view.widget());
    scroller.set_child(Some(&page));
    window.set_child(Some(&scroller));
    window.present();
}
