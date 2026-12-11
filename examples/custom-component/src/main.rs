//! Host components in a GTK window: `StatusPill` and `ResourceMeter` stream in next to built-in
//! components, and a pill click reaches a host callback that updates a label outside the view.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use custom_component::{PROGRAM_CHUNKS, library, register_components};
use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{OpenUiView, ViewEvent, ViewOptions};

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id("dev.openui.gtk.CustomComponent").build();
    app.connect_activate(|app| {
        let view = OpenUiView::new(library().expect("host library"), ViewOptions::default());
        register_components(&view).expect("register host components");

        // The host callback: every action that leaves the view lands here.
        let status = gtk::Label::builder().label("Host callback: waiting for a click").xalign(0.0).build();
        status.add_css_class("dim-label");
        let s = status.clone();
        view.on_event(move |event| {
            if let ViewEvent::Host(e) = event {
                println!("host event {}: {}", e.kind, e.message);
                s.set_text(&format!("Host callback: {} \u{2192} \"{}\"", e.kind, e.message));
            }
        });

        // Stream the program a chunk at a time, the way a model answer arrives.
        let next = Rc::new(Cell::new(0));
        let v = view.clone();
        glib::timeout_add_local(Duration::from_millis(150), move || {
            let i = next.get();
            next.set(i + 1);
            match PROGRAM_CHUNKS.get(i) {
                Some(chunk) => {
                    v.push(chunk).expect("push chunk");
                    glib::ControlFlow::Continue
                }
                None => {
                    v.finish().expect("finish stream");
                    glib::ControlFlow::Break
                }
            }
        });

        let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
        page.set_margin_top(24);
        page.set_margin_bottom(24);
        page.set_margin_start(24);
        page.set_margin_end(24);
        page.append(&view.widget());
        page.append(&status);
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Custom components")
            .default_width(760)
            .default_height(420)
            .child(&page)
            .build();
        window.present();
    });
    app.run()
}
