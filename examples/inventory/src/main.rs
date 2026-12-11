//! Standalone inventory host: the authored inventory programs over the seeded SQLite demo
//! database, with a confirmation dialog for destructive tools and a reset button.
//!
//! ```text
//! cargo run -p inventory                 # uses $XDG_DATA_HOME/openui-gtk/inventory-demo.sqlite
//! cargo run -p inventory -- --db FILE    # another demo database file
//! ```

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::prelude::*;
use inventory::{Inventory, PROGRAMS, SharedInventory};
use openui_gtk::{ConfirmRequest, ConfirmResponder, Library, OpenUiView, ViewOptions};

fn main() -> gtk::glib::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let path = args
        .iter()
        .position(|a| a == "--db")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(inventory::db::default_path);
    let app = gtk::Application::builder().application_id("dev.openui.gtk.Inventory").build();
    app.connect_activate(move |app| build(app, &path));
    app.run_with_args(&args[..1])
}

/// Asks a person before a destructive tool runs (the view's confirm handler).
fn confirm_dialog(window: &gtk::Window) -> impl Fn(ConfirmRequest, ConfirmResponder) + 'static {
    let window = window.downgrade();
    move |request: ConfirmRequest, answer: ConfirmResponder| {
        let (heading, body, approve) =
            inventory::confirmation_text(&request.tool, &request.args).unwrap_or_else(|| {
                (format!("Run {}?", request.tool), "This changes the demo database.".into(), "Run".into())
            });
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(heading)
            .detail(body)
            .buttons(["Cancel", approve.as_str()])
            .cancel_button(0)
            .default_button(0)
            .build();
        let answer = RefCell::new(Some(answer));
        dialog.choose(window.upgrade().as_ref(), gtk::gio::Cancellable::NONE, move |r| {
            if let Some(a) = answer.borrow_mut().take() {
                if r == Ok(1) { a.approve() } else { a.deny() }
            }
        });
    }
}

fn build(app: &gtk::Application, path: &std::path::Path) {
    let db: SharedInventory = match Inventory::open(path) {
        Ok(db) => Rc::new(RefCell::new(db)),
        Err(e) => {
            eprintln!("cannot open {}: {e}", path.display());
            return;
        }
    };
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Inventory")
        .default_width(1180)
        .default_height(820)
        .build();
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    inventory::register_tools(&view, &db).expect("tools");
    view.set_confirm_handler(confirm_dialog(window.upcast_ref()));

    let titles: Vec<&str> = PROGRAMS.iter().map(|p| p.1).collect();
    let pick = gtk::DropDown::from_strings(&titles);
    let refresh = gtk::Button::from_icon_name("view-refresh-symbolic");
    refresh.set_tooltip_text(Some("Refresh queries"));
    let reset = gtk::Button::with_label("Reset demo DB");
    reset.set_tooltip_text(Some(&format!("Re-seed {}", path.display())));
    let header = gtk::HeaderBar::new();
    header.pack_start(&pick);
    header.pack_end(&reset);
    header.pack_end(&refresh);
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
