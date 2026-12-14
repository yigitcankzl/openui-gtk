# openui-gtk

Stream AI-generated [OpenUI Lang](https://github.com/thesysdev/openui) interfaces into native
GTK4 widgets. No browser, no WebView, just GTK.

```bash
cargo add openui-gtk
```

System packages (Ubuntu 24.04): `libgtk-4-dev libadwaita-1-dev pkg-config` (GTK >= 4.14,
libadwaita >= 1.5 for the optional `adwaita` feature). Rust >= 1.92.

```rust,no_run
use openui_gtk::gtk::{self, prelude::*};
use openui_gtk::{Library, OpenUiView, ViewOptions};

fn main() -> gtk::glib::ExitCode {
    let app = gtk::Application::builder().application_id("org.example.Embed").build();
    app.connect_activate(|app| {
        let view = OpenUiView::new(Library::openui_default(), ViewOptions::default());
        view.set_program(r#"root = Card([CardHeader("Hello"), TextContent("Native GTK.")])"#).unwrap();
        gtk::ApplicationWindow::builder().application(app).child(&view.widget()).build().present();
    });
    app.run()
}
```

Stream model text with `view.push(chunk)` and `view.finish()`. Widgets keep their identity
while the program streams in, so typing, caret and focus survive every chunk, and statements a
list names before they arrive show sized placeholders (on by default).

- Two component libraries: OpenUI's default library (`@openuidev/react-ui` 0.20.3, 82
  components) and the Intelligent UI library.
- Query and Mutation call only tools the host registered; model text is never run as code.
- Features: `adwaita` (libadwaita styling), `transport` (recording replay, SSE decoder),
  `live` (OpenAI-compatible SSE client).

The parser and runtime are [`openui-gtk-lang`](https://crates.io/crates/openui-gtk-lang), a
patched fork of wenod's MIT [`openui-lang`](https://github.com/wenod/openui-lang).

Repository, Workbench, tests and evidence: <https://github.com/yigitcankzl/openui-gtk>.
API guide: [docs/API.md](https://github.com/yigitcankzl/openui-gtk/blob/main/docs/API.md).
License: MIT. The embedded OpenUI specs are MIT, Copyright Thesys Inc. (`specs/*/LICENSE`).
