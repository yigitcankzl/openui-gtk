//! Placeholder for the libadwaita Live Workbench (milestone M6). For now it opens one window
//! with a short offline program so the `adwaita` feature build is exercised end to end.

use adw::prelude::*;
use openui_gtk::{Library, OpenUiView, ViewOptions};

const PROGRAM: &str = r#"root = Card([title, note])
title = Title("openui-gtk workbench")
note = Text("The full workbench arrives in milestone M6. This window is rendered by the SDK.")
"#;

fn main() -> gtk::glib::ExitCode {
    let app = adw::Application::builder().application_id("dev.openui.gtk.Demo").build();
    app.connect_activate(|app| {
        let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
        view.set_program(PROGRAM).expect("program accepted");
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("openui-gtk demo")
            .default_width(640)
            .default_height(400)
            .content(&view.widget())
            .build();
        window.present();
    });
    app.run()
}
