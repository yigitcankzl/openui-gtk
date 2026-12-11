//! Minimum openui-gtk host: stream a small program into a GTK window, with one host tool.

use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, ViewOptions, sync_tool};

const CHUNKS: &[&str] = &[
    "root = Card([title, name, greet",
    "])\ntitle = Title(\"Hello from OpenUI\")\n$name = \"\"\n",
    "name = Input($name, \"Your name\")\ngreet = Button(\"Greet\", Action([@Run(save), @Set($saved, $name)]))\n",
    "save = Mutation(\"save_name\", {name: $name})\n$saved = \"\"\n",
];

fn main() -> gtk::glib::ExitCode {
    let app = gtk::Application::builder().application_id("dev.openui.gtk.Hello").build();
    app.connect_activate(|app| {
        let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
        view.register_tool(
            "save_name",
            sync_tool(|call| {
                println!("save_name called with {}", call.args);
                Ok(serde_json::json!({ "ok": true }))
            }),
        )
        .unwrap();
        for chunk in CHUNKS {
            view.push(chunk).unwrap();
        }
        view.finish().unwrap();
        let window = gtk::ApplicationWindow::builder().application(app).title("hello").child(&view.widget()).build();
        window.present();
    });
    app.run()
}
