//! Minimum openui-gtk host: two programs on one component registry, one host tool.
use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, ViewOptions, sync_tool};

const GREETER: &[&str] = &[
    "root = Card([title, name, greet",
    "])\ntitle = Title(\"Hello from OpenUI\")\n$name = \"\"\nname = Input($name, \"Your name\")\n",
    "greet = Button(\"Greet\", Action([@Run(save)]))\nsave = Mutation(\"save_name\", {name: $name})\n",
];
const SECOND: &str = "root = Card([Title(\"Second program\", \"md\"), Text(\"Same registry, separate state.\")])";

fn main() -> gtk::glib::ExitCode {
    let app = gtk::Application::builder().application_id("dev.openui.gtk.Hello").build();
    app.connect_activate(|app| {
        let library = Library::intelligent_ui(); // one registry, shared by both views
        let greeter = OpenUiView::new(library.clone(), ViewOptions::default());
        let save = sync_tool(|call| {
            println!("save_name called with {}", call.args);
            Ok(serde_json::json!({ "ok": true }))
        });
        greeter.register_tool("save_name", save).unwrap();
        for chunk in GREETER {
            greeter.push(chunk).unwrap(); // streamed, as a model would send it
        }
        greeter.finish().unwrap();
        let second = OpenUiView::new(library, ViewOptions::default());
        second.set_program(SECOND).unwrap(); // a whole program at once
        let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
        column.append(&greeter.widget());
        column.append(&second.widget());
        gtk::ApplicationWindow::builder().application(app).title("hello").child(&column).build().present();
    });
    app.run()
}
