# openui-gtk

**Stream AI-generated interfaces into native GTK4 apps. No browser, no WebView, just GTK.**

[Live demo, no install](https://openui-gtk.yigitcankzl.dev) · [52 s video](https://youtu.be/yyW6t0bCe48) · [Full overview](docs/OVERVIEW.md) · [Release 0.2.0](docs/RELEASE-0.2.0.md)

![An OpenUI Lang program streaming into native GTK4 widgets in the openui-gtk Workbench while the user types into the search field](artifacts/demo/openui-gtk-streaming.gif)

```bash
cargo add openui-gtk
```

Until the 0.2.0 crates are on crates.io: `cargo add --git https://github.com/yigitcankzl/openui-gtk openui-gtk`.
No Rust? The Workbench as one file: `openui-gtk-0.2.0-x86_64.AppImage` ([release notes](docs/RELEASE-0.2.0.md)).

| Proof (each from a test you can rerun) | Result |
| --- | --- |
| **Coverage**: OpenUI's default library and the language fixtures | **82/82** components rendered natively (68 full, 14 partial), **59/59** conformance cases ([DEFAULT-LIBRARY](docs/DEFAULT-LIBRARY.md), [`conformance-l1.json`](artifacts/test-results/conformance-l1.json)) |
| **Streaming equals upstream**, at every character of 156 programs | **112,256 states** compared with `@openuidev/lang-core`: 112,184 equal, 72 in 2 documented cases, **0 new** ([`differential-prefixes.json`](artifacts/test-results/differential-prefixes.json)) |
| **Frame cost** of one update at 900 statements | median **11-29 ms**, p95 64-75 ms; charts p95 115 ms ([BENCH](docs/BENCH.md#frame-cost-020)) |
| **Placeholders on by default**; the user keeps typing while the UI streams | real X11 keys into a field during a one-character stream: same widget, text, caret and focus over 54 re-renders ([`gtk-proof.json`](artifacts/test-results/gtk-proof.json)) |
| **Accessible** through AT-SPI | **59/59** focusable controls named, 18/18 images and charts ([`gtk-proof.json`](artifacts/test-results/gtk-proof.json)) |

```rust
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

Stream model text with `view.push(chunk)` and `view.finish()`. System packages (Ubuntu 24.04):
`libgtk-4-dev libadwaita-1-dev pkg-config`. Rust 1.92 or newer.

**More:** [overview](docs/OVERVIEW.md) (gallery, quickstart, export, architecture, every number) ·
[quickstart](docs/QUICKSTART.md) · [API](docs/API.md) · [evaluations](docs/EVALS.md) ·
[limitations](docs/LIMITATIONS.md) · [changelog](CHANGELOG.md)

MIT. Built on [OpenUI](https://github.com/thesysdev/openui) by Thesys (MIT) and
[openui-lang](https://github.com/wenod/openui-lang) by Vinod Ponmanadiyil (MIT), forked as
`openui-gtk-lang` ([credits](docs/OVERVIEW.md#license-and-credits), [notices](THIRD_PARTY_NOTICES)).
