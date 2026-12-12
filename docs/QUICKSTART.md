# Quickstart

Tested on Ubuntu 24.04 with GTK 4.14.5, libadwaita 1.5.0 and Rust 1.100.1. Other Linux
distributions with GTK >= 4.14 and libadwaita >= 1.5 should work but were not tried; Windows
and macOS were not tried.

## 1. Prerequisites

```bash
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libssl-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh      # Rust >= 1.92
# optional, for the headless test suites and the demo capture:
sudo apt install xvfb xauth dbus xdotool x11-xserver-utils ffmpeg python3 at-spi2-core gir1.2-atspi-2.0 python3-gi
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

## 6. Export and use

Take a screen out of the Workbench and use it on its own.

1. Replay a recording (or generate one live) until it has rendered. The header bar's
   **Export** menu is disabled while nothing is rendered or a stream is still running.
2. **Save program (.oui)…** writes the program as a `.oui` file: plain OpenUI Lang, optionally
   preceded by `#` comment lines (format `# openui-gtk program v1`, then `title`,
   `generated-by`, `source` (recording id and whether it is an authored fixture or live model
   output), `date`, `tools`). OpenUI Lang ignores `#` comments, so the file is a valid program
   for any renderer. Open it with the runner:

   ```bash
   cargo run --locked -p openui-gtk-run -- inventory-restock.oui      # or dist: bin/openui-gtk-run
   openui-gtk-run --desktop inventory-restock.oui   # optional: a launcher in ~/.local/share/applications
   ```

   The runner uses the public SDK only and provides no tools: queries show the program's
   declared defaults, and a banner plus a `tool-not-provided` diagnostic name each tool the
   program called ("Tool "list_items" is not provided by this host"); a button whose mutation
   is missing shows that error in the screen. Nothing crashes.
3. **Export as Rust app…** (or `openui-gtk-run --export-app DIR FILE.oui`) writes a Cargo
   project into a new folder:

   - `Cargo.toml`: `openui-gtk` by path to this checkout (`$OPENUI_GTK_SDK_PATH` overrides;
     the git alternative is in a comment), `serde_json`, a `[workspace]` table so it builds
     anywhere.
   - `src/main.rs`: a GTK window with the program embedded as an escaped string literal (it
     is parsed at run time; nothing from the model is compiled as code) and `--check`
     (render once, print a JSON summary, exit 0 when rendered).
   - `src/tools.rs`: one typed argument struct and stub per tool found in the program (keys
     and types inferred from the call sites), registered query-only or mutation-only; each
     stub returns a documented placeholder (a query's declared defaults, `{"ok": true}` for
     a mutation) under `// TODO: connect your data`. Mutations whose names look destructive
     (`delete`, `close`, `discontinue`, `remove`, ...) are registered with
     `ToolOptions::destructive()` and ask through a dialog first.
   - `README.md` with run steps and a table of the tools.

   ```bash
   cd inventory-restock-app && cargo run
   xvfb-run -a cargo run -- --check
   ```

4. **Real data with zero code: `--mcp`.** If an MCP server offers the tools the screen calls,
   the runner serves them from it. The inventory demo database comes as such a server
   (`inventory-mcp`, stdio):

   ```bash
   cargo build --locked -p openui-gtk-run -p inventory --bins
   target/debug/openui-gtk-run inventory-restock.oui \
       --mcp "target/debug/inventory-mcp --db /tmp/stock.sqlite"
   # dist: bin/openui-gtk-run share/openui-gtk/examples/inventory-restock.oui --mcp "bin/inventory-mcp --db /tmp/stock.sqlite"
   ```

   The table fills with rows from the SQLite file; **Restock** writes to it through the server.
   Only tools the program references are exposed (`--mcp-allow list_items,stock_summary`
   narrows further); each one keeps the server's `inputSchema` as its argument schema and the
   kind of its call site. Destructive tools (`destructiveHint: true`, or a destructive-looking
   name on a tool not marked read-only) open a confirmation dialog: **Cancel** is the default,
   and closing the dialog denies. Try it with `inventory-editor.oui` and **Discontinue**.
   `--mcp` can be given several times (a tool offered by two servers is an error);
   `--mcp-env KEY` passes one environment variable to the servers (they otherwise get only
   `HOME LOGNAME PATH SHELL TERM USER`); `--mcp-timeout SECS` sets the per-call timeout
   (default 30). Tools no server offers keep the "not provided" banner. The command is split
   like a shell would but never run through one. Trust model: docs/SECURITY.md, "MCP servers".

5. Headless, for scripts and tests (needs a display, e.g. `xvfb-run -a`):

   ```bash
   cargo run --locked -p openui-gtk-demo -- --replay inventory-restock \
       --export-oui screen.oui --export-app screen-app --dump-tree tree.txt
   ```

   `--replay` takes a recording id or a recording file; `--dump-tree` writes the render tree of
   the exported program in a view with no host tools (what `openui-gtk-run --dump-tree`
   must reproduce).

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
cargo build -p openui-gtk-run && xvfb-run -a cargo run -p openui-gtk-demo -- --export-screenshots /tmp/export-shots
```
