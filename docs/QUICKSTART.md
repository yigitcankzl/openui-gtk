# Quickstart

Tested on Ubuntu 24.04 with GTK 4.14.5, libadwaita 1.5.0 and Rust 1.100.1. Other Linux
distributions with GTK >= 4.14 and libadwaita >= 1.5 should work but were not tried; Windows
and macOS were not tried.

## 1. Prerequisites

```bash
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libssl-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh      # Rust >= 1.92
# optional, for the headless test suites and the demo capture:
sudo apt install xvfb xauth dbus xdotool ffmpeg python3 at-spi2-core gir1.2-atspi-2.0 python3-gi
```

No root? `scripts/check-env.sh` explains a user-level extraction of the -dev packages;
`source scripts/env.sh` then points `pkg-config` at it (it changes nothing when the system
packages are installed).

## 2. Three commands, all offline

```bash
./scripts/check-env.sh                    # toolchain, GTK/libadwaita versions, optional tools
cargo run --locked -p openui-gtk-demo     # the Workbench (no network, no API key)
./scripts/test-all.sh                     # every suite; GTK suites under Xvfb (needs xvfb-run)
```

On a machine without a display, run the Workbench under `xvfb-run -a` (or use the
screenshot modes in "More" below).

## 3. What to try in the Workbench

1. **Recordings** tab → pick *Inventory: Restock board* → play. The program streams in from
   an authored fixture (labelled "Authored fixture · not model output") through the same
   `push` path a live model uses. The left pane shows the source as it arrives; the centre is
   native GTK; the right pane is the inspector.
2. While it streams, click into **Search** and type: the entry keeps its text, caret and focus
   while new controls appear around it.
3. When it finishes, choose an item, drag **Quantity**, press **Restock**: a `Mutation` calls
   the `restock_item` host tool, one SQLite transaction runs, the list and the per-category
   summary re-run their queries. The **Effects** page lists every tool call with its payload
   and duration.
4. Play *Inventory: Stock dashboard (Table + Chart)*: the same database in a `GtkColumnView`
   table and a Cairo bar chart.
5. Switch the theme (sun icon), resize the window, press Tab; open **Tree** and select a node
   to outline its widget and highlight its source statement; **Metrics** shows created /
   updated / reused widgets and chunk → widget latency.
6. The *Triage* recordings replay an issue tracker host on its own SQLite file (closing an
   issue asks for confirmation first).
7. **Gallery** tab: the layout and text components with every declared prop.
8. Menu → **Reset demo database** restores the seed data of both demo databases
   (`$XDG_DATA_HOME/openui-gtk/inventory-demo.sqlite`, `triage-demo.sqlite`).

## 4. Embed it in your own GTK app

openui-gtk is not on crates.io yet (docs/LIMITATIONS.md); depend on it by path or git:

```toml
[dependencies]
openui-gtk = { git = "https://github.com/TODO/openui-gtk" }   # or { path = "../openui-gtk/crates/openui-gtk" }
gtk = { package = "gtk4", version = "0.11.5", features = ["v4_14"] }
serde_json = "1"
```

The minimum host (`examples/hello/src/main.rs`, 34 lines, `cargo run --locked -p hello`):

```rust
let library = Library::intelligent_ui();                       // pinned spec + 59 functions
let view = OpenUiView::new(library.clone(), ViewOptions::default());
let save = sync_tool(|call| {                                  // the only tool it may call
    println!("save_name called with {}", call.args);
    Ok(serde_json::json!({ "ok": true }))
});
view.register_tool("save_name", save).unwrap();
for chunk in GREETER {                                         // stream as text arrives
    view.push(chunk).unwrap();
}
view.finish().unwrap();
window.set_child(Some(&view.widget()));                        // one stable root widget
```

Next steps:
- Your own components: `examples/custom-component` (a `ComponentFactory` for `StatusPill` and
  `ResourceMeter`, a host callback, the library spec extended with them).
- Real tools with policies: `examples/inventory` and `examples/triage` (queries-only and
  mutations-only tools, JSON schema, destructive tools declared with
  `ToolOptions::default().destructive()` and confirmed through `view.set_confirm_handler`).
- Events: `view.on_event(...)` receives `continue_conversation`, `open_url` and library action
  events, and `RenderStats` after each render.
- Limits and security options: `docs/SECURITY.md`; the full API: `docs/API.md` and
  `cargo doc -p openui-gtk --open`.

## 5. Live mode (optional, needs a model endpoint)

```bash
OPENUI_MODEL=<model id> OPENAI_BASE_URL=<https://.../v1> OPENAI_API_KEY=<key> \
  cargo run --locked -p openui-gtk-demo
```

Any OpenAI-compatible chat completions endpoint with SSE streaming works in principle; the
transport was tested only against local mock servers (docs/EVALS.md). The key is read from
the environment only, never logged and never written into a saved recording.

## More

```bash
cargo run --locked -p inventory                     # standalone inventory host
cargo run --locked -p system                        # read-only /proc inspector
cargo run --locked -p custom-component              # host components + callback
cargo run --locked -p triage                        # SQLite issue tracker (third host)
./scripts/fuzz.sh                                   # 10,153-run stream fuzz
./scripts/bench.sh                                  # release benchmarks (docs/BENCH.md)
./scripts/package.sh                                # dist/: source + binary tarballs, checksums
./scripts/capture-demo.sh                           # the demo video, recorded on a private Xvfb
xvfb-run -a -s "-screen 0 1920x1200x24" cargo run -p openui-gtk-demo -- --workbench-screenshots /tmp/shots
```
