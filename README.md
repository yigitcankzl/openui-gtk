# openui-gtk

**Stream AI-generated interfaces directly into native GTK4 applications. No browser, no WebView, just GTK.**

**Try it live (no install): [openui-gtk.yigitcankzl.dev](https://openui-gtk.yigitcankzl.dev)**, real native GTK4 on Linux, the screen streamed to your browser.

**Two component libraries:** OpenUI's default library, **82/82 components rendered natively**
(68 full, 14 partial, [mapping table](docs/DEFAULT-LIBRARY.md)), and the Intelligent UI
library (52). **Real model:** 4 live answers from `qwen3-next-80b-instruct`, 2 per library,
recorded in [`recordings/live/`](recordings/live/) and replayable in the Workbench
([results](docs/EVALS.md#4-live-model-recordings)).

**Demo video (52 s, voiceover):** [`artifacts/demo/openui-gtk-story.mp4`](artifacts/demo/openui-gtk-story.mp4) · [YouTube](https://youtu.be/yyW6t0bCe48)

![An OpenUI Lang program streaming into native GTK4 widgets in the openui-gtk Workbench while the user types into the search field](artifacts/demo/openui-gtk-streaming.gif)

*Offline replay of an authored fixture (not model output) streaming into real GTK4 widgets.
The search field is typed into with real X11 key events while new controls stream in; it keeps
its text, caret and focus. Longer feature tour (87 s, captions, no audio; it ends with Export and the
runner on a local MCP server): [`artifacts/demo/openui-gtk-demo.mp4`](artifacts/demo/openui-gtk-demo.mp4).*

openui-gtk is a Rust SDK that renders [OpenUI Lang](https://github.com/thesysdev/openui) in
any GTK4 application. The host passes a component library, the model's text (whole or as it
streams) and the tools the program may call; openui-gtk builds native widgets (`GtkEntry`,
`GtkDropDown`, `GtkColumnView`, Cairo charts, libadwaita styling) and keeps every widget's
identity while the program streams in, so what the user is doing is never torn down.

- **Native, not emulated.** Real GTK controls: keyboard navigation, input methods, AT-SPI
  accessibility, system dark mode and high contrast, RTL, all from the toolkit.
- **Streaming that respects the user.** A keyed reconciler updates in place; typing, caret,
  selection, focus, scroll, open popups and slider drags survive later chunks, patches and
  theme switches.
- **The host stays in control.** Query and Mutation reach only tools the host registered (with
  schemas, timeouts, kinds, confirmation for destructive ones); model text is never executed
  as code, HTML or CSS; size, depth and step limits keep the last good UI.
- **Measured.** Every number below is produced by a script in this repository and recorded in
  [`artifacts/evidence-manifest.json`](artifacts/evidence-manifest.json).

## At a glance

| | Result | Evidence |
| --- | --- | --- |
| OpenUI conformance, L1 (parse + evaluate) | **59/59** pinned upstream fixtures | [`conformance-l1.json`](artifacts/test-results/conformance-l1.json) |
| OpenUI conformance, L2 (interactions) | **12/12** through real GTK widgets, 12/12 on the runtime API | [`conformance-l2-native.json`](artifacts/test-results/conformance-l2-native.json) |
| Components (OpenUI default library, react-ui 0.20.3) | **82/82 rendered**: 68 full, 14 partial | [`gtk-default-library.json`](artifacts/test-results/gtk-default-library.json), [DEFAULT-LIBRARY](docs/DEFAULT-LIBRARY.md) |
| Components (pinned Intelligent UI library) | **48 full, 2 partial, 2 missing** of 52 | [`coverage.json`](artifacts/coverage.json), [COVERAGE](docs/COVERAGE.md) |
| Component props | **206 full, 3 partial, 5 missing** of 214 | same |
| Library functions | **59/59 implemented** (56 full, 3 partial), 6,986 of 6,989 upstream goldens equal, 0 differ (3 skipped: lone UTF-16 surrogates) | [`functions-goldens.json`](artifacts/test-results/functions-goldens.json) |
| Language built-ins (`@Count` ... `@Each`) | **14/14 full**, 1,172 of 1,172 upstream goldens equal | [`builtin-goldens.json`](artifacts/test-results/builtin-goldens.json) |
| Differential vs upstream lang-core 1.3.0 | 7,474 states, **0 new mismatches** | [`differential-upstream.json`](artifacts/test-results/differential-upstream.json) |
| Streaming fuzz | **10,153** seeded chunkings, **0 failures**, 93,212 intermediate renders checked | [`stream-fuzz.json`](artifacts/test-results/stream-fuzz.json) |
| Keyed vs rebuild-all, 200 statements | p95 apply **1.47 ms vs 8.21 ms**; at 60 tokens/s **0 vs 1,207** missed frames | [BENCH](docs/BENCH.md) |
| GTK suites under Xvfb | **20 suites, 566 checks, 0 failures** (real widgets; xdotool input; AT-SPI) | [`test-results/`](artifacts/test-results/) |

## Gallery: hero screens

Three one-screen programs written in OpenUI Lang with spec components only (KPI cards, Cairo
charts, a native table, badges, buttons), drawing real data from host tools over SQLite. Each
one is an authored fixture (not model output) that replays in the Workbench's **Recordings** tab.

![Sales dashboard: four KPI cards, weekly revenue area chart against last year, top products table and revenue-by-region donut](artifacts/screenshots/hero/sales-dashboard-light.png)

![Incident board: service health grid, p95 latency line chart and an alert list whose Acknowledge button writes the database](artifacts/screenshots/hero/ops-board-dark.png)

![Stock dashboard: units, stock value, restock and top-category KPIs, a units-per-category bar chart and the lowest-stock table](artifacts/screenshots/hero/inventory-dashboard-light.png)

- **Sales dashboard** (`examples/sales`, also served by `sales-mcp`): the 13/26/52-week
  segmented control re-queries every card.
- **Incident board**: **Acknowledge** runs a `Mutation` that updates the alert and appends an
  event row in one SQLite transaction, then re-runs the alert and service queries.
- **Stock dashboard** (`examples/inventory`): the inventory database's totals, chart and table.

Light and dark side by side: [contact sheet](artifacts/screenshots/hero/contact-sheet.png).
Charts have rounded bars with value labels, monotone curves with gradient fills, a donut with
its total in the center, legend chips, a hover card and a grow-in that respects
`gtk-enable-animations`. Run them yourself with `cargo run -p sales` (the program switcher has both
screens) or `cargo run -p openui-gtk-demo` → **Recordings**. Regenerate the screenshots with
`openui-gtk-demo --hero-screenshots artifacts/screenshots/hero` under Xvfb.

## Quickstart (offline, three commands)

Ubuntu 24.04: `sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libssl-dev`
and Rust >= 1.92 ([rustup](https://rustup.rs)). Then, in a clone of this repository:

```bash
./scripts/check-env.sh                    # toolchain + GTK/libadwaita versions
cargo run --locked -p openui-gtk-demo     # the Workbench: no network, no API key
./scripts/test-all.sh                     # every suite (GTK ones need xvfb-run)
cargo run --locked -p openui-gtk-run -- screen.oui   # open an exported program in its own window
```

In the Workbench open **Recordings**, play *Inventory: Restock board*, type into Search while
it streams, then restock an item and watch the effects and metrics pages. The *Triage* recordings replay
a second host, an issue tracker on its own SQLite file, where closing an issue asks first.
Walkthrough, live
mode and embedding: [docs/QUICKSTART.md](docs/QUICKSTART.md). Prebuilt Linux x86_64 binaries:
`./scripts/package.sh` → `dist/` ([install notes](packaging/INSTALL.md)).

## Export and use

A screen the model (or a replay) built in the Workbench is not stuck there. **Export →
Save program (.oui)…** writes the OpenUI Lang program with a provenance header (generator,
recording or live model, date, tools it calls); **Export → Export as Rust app…** writes a
ready Cargo project: the program embedded as a string literal, one typed stub per
`Query`/`Mutation` tool answering a documented placeholder (`// TODO: connect your data`),
destructive-looking mutations behind a confirmation dialog, and a README.

```bash
openui-gtk-run screen.oui                   # its own native window; missing tools say so, no crash
openui-gtk-run --export-app my-app screen.oui && cd my-app && cargo run
openui-gtk-demo --replay inventory-restock --export-oui s.oui --export-app app   # headless (Xvfb)
```

**Real data, zero code.** Point the runner at any stdio MCP server that offers the screen's
tools; the inventory demo database ships as one (`inventory-mcp`):

```bash
openui-gtk-run inventory-restock.oui --mcp "inventory-mcp --db stock.sqlite"
```

The table fills with SQLite rows and **Restock** writes through the server. Only tools the
program references are exposed (`--mcp-allow` narrows), the server's `inputSchema` becomes the
argument schema, and destructive tools ask through a dialog first (deny by default). The
server is chosen by whoever runs the command, never by the model
([SECURITY](docs/SECURITY.md#mcp-servers-openui-gtk-run---mcp),
[screenshots](artifacts/screenshots/mcp/), [`mcp-gtk.json`](artifacts/test-results/mcp-gtk.json)).

Tested end to end: all 9 recordings round-trip through `.oui` into the runner with equal render
trees, and generated projects for an inventory and a triage screen build with `cargo build
--offline` and open a real window ([`export-gtk.json`](artifacts/test-results/export-gtk.json),
[screenshots](artifacts/screenshots/export/)). Details: [QUICKSTART](docs/QUICKSTART.md#6-export-and-use).

## Use it in your project

```bash
cargo add openui-gtk
```

The crate (it re-exports `gtk4` as `openui_gtk::gtk`) and its parser crate `openui-gtk-lang` pass
`cargo publish --dry-run` and are about to be published (RELEASING.md). Until `cargo add
openui-gtk` finds them on crates.io, use the git route:

```bash
cargo add --git https://github.com/yigitcankzl/openui-gtk openui-gtk
```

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

This exact program is compiled by the crate's doctests (`crates/openui-gtk/src/lib.rs`).
Use `Library::intelligent_ui()` for the Intelligent UI library; stream model text with
`view.push(chunk)` and `view.finish()`.

## Minimal host

[`examples/hello/src/main.rs`](examples/hello/src/main.rs) (34 lines, `cargo run --locked -p hello`):

```rust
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
```

Two programs share one component registry: one streamed in chunks, one set at once. Own components:
[`examples/custom-component`](examples/custom-component). Three data hosts use the same API with
real tools: [`examples/inventory`](examples/inventory) (SQLite stock),
[`examples/triage`](examples/triage) (SQLite issue tracker, destructive close behind
`set_confirm_handler`) and [`examples/system`](examples/system) (read-only `/proc`). API:
[docs/API.md](docs/API.md).

## How it works

```text
 model / replay / file ──push(chunk)──▶ OpenUiView ──▶ UTF-8 decoder + limits
                                           │
                       frame scheduler (≤ 1 parse per frame, backpressure)
                                           ▼
                 vendored OpenUI Lang runtime (parse, evaluate, state, Query/Mutation)
                                           ▼
                    keyed RenderNode tree (statement identity, never text hashes)
                                           ▼
          reconciler: skip identical subtrees, update in place, minimal child moves
                                           ▼
             ComponentFactory per component ──▶ native GTK4 widgets in one root
                                           │
   user input ──▶ bindings ($state, forms, action plans) ──▶ allowlisted host tools ──▶ re-render
```

Details, module map and widget mapping: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md);
decisions with their reasons: [docs/DECISIONS.md](docs/DECISIONS.md).

## Live and offline

| Mode | What it is | Status |
| --- | --- | --- |
| **Replay** (default) | `recordings/*.json`: hand-written OpenUI Lang programs cut into chunks with synthetic timing, labelled "Authored fixture · not model output" everywhere they appear. Same `push` path as live. | used for the GIF, the video and the tests |
| **Live** | Workbench Live tab: OpenAI-compatible SSE (`OPENUI_MODEL`, `OPENAI_BASE_URL`, `OPENAI_API_KEY`), system prompt generated from the pinned spec, recordings saved with the model id and without the key | tested against local mock servers, and run against a real model: 4 answers from `qwen3-next-80b-instruct` (2 per library) streamed in full and rendered, in [`recordings/live/`](recordings/live/) ([EVALS](docs/EVALS.md#4-live-model-recordings)) |

Tests never need a network or a model.

## Spec coverage

Pinned: thesysdev/openui `1d57534` (OpenUI Lang 1.1, conformance fixtures 1.0, Intelligent UI
LibrarySpec; hashes in [UPSTREAM.md](UPSTREAM.md)). From
[`artifacts/coverage.json`](artifacts/coverage.json) (a status is `full` only with named tests):

| Kind | Total | Full | Partial | Missing |
| --- | ---: | ---: | ---: | ---: |
| Components | 52 | 48 | 2 | 2 |
| Component props | 214 | 206 | 3 | 5 |
| Library functions | 59 | 56 | 3 | 0 |
| Built-in actions (`@Set`, `@Reset`, `@Run`, `@ToAssistant`, `@OpenUrl`) | 5 | 5 | 0 | 0 |
| Reserved forms (`Query`, `Mutation`, `Action`) | 3 | 3 | 0 | 0 |
| Language built-in functions (`@Count`, `@Filter`, `@Each`, ...) | 14 | 14 | 0 | 0 |

Partial: `Math` (native TeX layout: 754 of KaTeX's 925 commands typeset, not KaTeX itself),
`Image` (web URLs load only through a host fetcher, a security choice); `@Slice`, `@Pad`,
`@Split` when a cut falls inside a UTF-16 surrogate pair (UTF-8 text cannot hold the lone
half). Missing: `YouTube` and `HtmlView` need a web view, which this project does not use. The
14 language built-ins and the 59 library functions are checked against goldens generated by
running the pinned upstream code in Node (dates through a port of V8's date parser, sorting
through a port of V8's TimSort, Infinity and NaN as in JavaScript).

## Performance

Release build, headless Xvfb (no compositor, no vsync), Cairo renderer, shared machine
(numbers carry load noise; method and all tables in [docs/BENCH.md](docs/BENCH.md)):

| 200 statements | keyed p95 apply | rebuild-all p95 apply | missed frames at 60 tokens/s (keyed / rebuild-all) |
| --- | ---: | ---: | ---: |
| flat | 1.47 ms | 8.21 ms | 0 / 1,207 |
| nested | 1.90 ms | 7.29 ms | not run |
| form | 14.92 ms | 45.58 ms | 0 / 798 |
| table-like | 6.20 ms | 34.18 ms | not run |

The table is the M4 run. A re-run on this release candidate gives the same picture with
flat 1.27 vs 4.93 ms and 0 / 877 missed frames, form 11.30 vs 36.11 ms and 0 / 537
([BENCH, release candidate re-run](docs/BENCH.md#release-candidate-re-run-010)).
A one-statement edit applies in 0.4-2.4 ms keyed vs 7.5-41 ms rebuilt. Target (< 8 ms p95 at
200 statements) is met for flat, nested and table-like; missed for form and chart-like in
64-byte bursts. At 2,000 statements the whole-program parse per render dominates (flush p95
26-97 ms).

## Tests

`./scripts/test-all.sh` (exit 0 on this release): fmt, clippy `-D warnings`, builds, unit and
doc tests, function and prompt goldens, conformance, differential, fixture hashes, coverage
ledger check, the MCP client against a scripted fake server, 20 GTK suites under Xvfb (566 checks: 11 SDK suites, the inventory, system, triage, sales and custom-component hosts, the Workbench, the runner, Export and use with generated projects built and run, and `--mcp` against the real inventory-mcp server), a clean-host build of a throwaway host crate, rustdoc,
secret scan and license audit. `./scripts/fuzz.sh` runs the full stream fuzz. GTK suites run
real widgets under Xvfb; one suite drives them with real X11 keyboard and mouse events
(xdotool), another reads the AT-SPI accessibility tree.

## Supported and tested

| | Tested | Minimum |
| --- | --- | --- |
| OS | Ubuntu 24.04 x86_64, X11 / Xvfb | Linux with GTK 4.14 |
| GTK | 4.14.5 | 4.14 (`v4_14`) |
| libadwaita | 1.5.0 | 1.5 (only the `adwaita` feature and the Workbench) |
| Rust | 1.100.1 | 1.92 (declared, from gtk4-rs 0.11; not built with 1.92 itself) |

Wayland, other distributions, Windows and macOS have not been tested and are not claimed.

## Limitations

One line each; details in [docs/LIMITATIONS.md](docs/LIMITATIONS.md).

- Live model evaluation is small: 4 recorded answers from one model ([EVALS](docs/EVALS.md#4-live-model-recordings)).
- Parsing runs on the main thread; very large programs (2,000 statements) flush in 26-97 ms.
- `YouTube`/`HtmlView` are not rendered (no web view by design); `Math` is a TeX subset.
- Not on crates.io yet (git dependency works; steps in [NOTES](NOTES.md)): the vendored runtime carries four patches.
- CI workflow written but not run remotely; Orca screen reader session not done.

## Documentation

[QUICKSTART](docs/QUICKSTART.md) · [ARCHITECTURE](docs/ARCHITECTURE.md) · [API](docs/API.md) ·
[COVERAGE](docs/COVERAGE.md) · [BENCH](docs/BENCH.md) · [EVALS](docs/EVALS.md) ·
[SECURITY](docs/SECURITY.md) · [ACCESSIBILITY](docs/ACCESSIBILITY.md) ·
[LIMITATIONS](docs/LIMITATIONS.md) · [DECISIONS](docs/DECISIONS.md) · [UPSTREAM](UPSTREAM.md) ·
[CHANGELOG](CHANGELOG.md) · [CONTRIBUTING](CONTRIBUTING.md) · [RELEASING](RELEASING.md) ·
[STATUS](STATUS.md)

## License and credits

MIT ([LICENSE](LICENSE)). Third-party material and licenses: [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES).

- [OpenUI](https://github.com/thesysdev/openui) by Thesys (MIT): the language, spec,
  conformance fixtures and Intelligent UI LibrarySpec this renderer implements.
- [openui-lang](https://github.com/wenod/openui-lang) by Vinod Ponmanadiyil (MIT): the Rust
  port of `@openuidev/lang-core` vendored here as the parser/runtime, with two additive
  patches ([PATCHES](crates/openui-gtk-lang/PATCHES.md)).
- [gtk4-rs and libadwaita-rs](https://gtk-rs.org) (MIT), GTK, libadwaita, Cairo and Pango.
- [Lucide](https://lucide.dev) icons 0.575 (ISC), [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) (MIT).

Built for the Burn The Chat buildathon, Renderer track.
