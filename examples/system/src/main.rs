//! Standalone read-only system inspector: pick an authored program, it renders live `/proc`
//! data through the `system` tools in one `OpenUiView`.

use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, ViewOptions};

fn main() -> gtk::glib::ExitCode {
    let app = gtk::Application::builder().application_id("dev.openui.gtk.System").build();
    app.connect_activate(|app| {
        let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
        system::register_tools(&view).expect("register the system tools");
        view.set_program(system::PROGRAMS[0].2).expect("set the first program");

        let titles: Vec<&str> = system::PROGRAMS.iter().map(|p| p.1).collect();
        let switcher = gtk::DropDown::from_strings(&titles);
        let v = view.clone();
        switcher.connect_selected_notify(move |d| {
            if let Some((_, _, source)) = system::PROGRAMS.get(d.selected() as usize) {
                v.reset();
                if let Err(e) = v.set_program(source) {
                    eprintln!("set_program failed: {e}");
                }
            }
        });
        let refresh = gtk::Button::with_label("Refresh");
        let v = view.clone();
        refresh.connect_clicked(move |_| v.refresh());

        let header = gtk::HeaderBar::new();
        header.pack_start(&switcher);
        header.pack_end(&refresh);
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.set_margin_top(24);
        page.set_margin_bottom(24);
        page.set_margin_start(24);
        page.set_margin_end(24);
        page.append(&view.widget());
        let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&page).build();
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("System inspector")
            .default_width(1000)
            .default_height(760)
            .child(&scroller)
            .build();
        window.set_titlebar(Some(&header));
        window.present();
    });
    app.run()
}
