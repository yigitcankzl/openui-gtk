# Changelog

All notable changes to openui-gtk. The format follows Keep a Changelog; versions follow
SemVer (0.x: the public API in docs/API.md may still change with a decision entry).

## [Unreleased]

## [0.2.0] (prepared 2026-12-14, not published; notes in docs/RELEASE-0.2.0.md)

### Changed

- **Placeholders are on by default.** `ViewOptions::default()` now shows a sized shimmer
  placeholder for every statement a list names before it arrives (`with_placeholders(false)`
  restores the old behaviour).
- The patched parser is now its own crate, **`openui-gtk-lang`** 0.2.0 (a fork of wenod's MIT
  `openui-lang` 0.1.1 with four patches), in `crates/openui-gtk-lang`. The Library specs moved
  into `crates/openui-gtk/specs/` (symlinked from `specs/`). Both crates pass
  `cargo publish --workspace --dry-run`.
- Accessibility: single sliders, chips and option cards, accordion items, and the inner toggle
  of dropdowns, date pickers and popovers now carry an accessible name.

### Added

- **Every-prefix differential test** (`differential_prefixes`): 156 programs streamed one
  character at a time and parsed fresh at every prefix, against hashed upstream summaries
  (112,256 states).
- **Frame-cost benchmark** at 200, 900 and 2,000 statements (`scripts/frame-cost.sh`).
- GTK suite `gtk_proof`: AT-SPI names for every focusable control of the default-library
  pages, and real X11 typing into a field while the rest of the form streams in.
- **AppImage** of the Workbench (`scripts/appimage.sh`, linuxdeploy + GTK plugin).
- CI: a macOS job (Homebrew GTK 4) for the headless suites; the release job runs the publish
  dry run.
- Hosted demo: an optional live-model gate with per-visitor, daily and size limits
  (`packaging/demo-live/`); the Workbench shows the allowance and offers recorded answers at
  the limit (`OPENUI_QUOTA_URL`).

### Added (judge-fixes)

- **OpenUI's default component library** (`@openuidev/react-ui` 0.20.3, 82 components) on
  native GTK. `Library::openui_default()`, `Library::openui_default_prompt_options()` and
  `Library::openui_default_examples()` are new. 82/82 render (68 full, 14 partial); the mapping
  table is `docs/DEFAULT-LIBRARY.md`. The spec, prompt options and examples are vendored in
  `specs/openui-default/` (`scripts/gen-default-spec.mjs`), with 11 byte-exact prompt goldens.
- New Cairo charts: horizontal bar, radar, radial and single stacked bar. Line and area charts
  now draw linear and step curves as well as monotone.
- **Streaming placeholders:** `ViewOptions::with_placeholders(true)` draws a sized shimmer block
  for each statement a list names before it arrives, then the real widget replaces it under the
  same key. Opt-in at first, on by default in 0.2.0. Patch 0004 adds the runtime part.
- `OpenUiView::set_library` and `OpenUiView::library`.
- Workbench: a Live tab library switch (Intelligent UI / OpenUI default) with the matching
  system prompt. Recordings store their library, and replays switch to it. Placeholders are on.
- **Live model recordings** in `recordings/`, made with `scripts/record-live.sh`
  (`crates/openui-gtk-demo/examples/record_live.rs`).
- New GTK suite `gtk_default_library`. It renders every component and the upstream examples,
  checks the interactions and placeholders, and writes the screenshots in `docs/shots/default/`.
- README: an install route with `cargo add --git` and an embed example, which is also a
  doctest in `lib.rs`.

### Added

- **Story video** (`artifacts/demo/openui-gtk-story.mp4`, 52.5 s with voice-over and
  music): `openui-gtk-demo --story EVENTS` drives the Workbench and `openui-gtk-run` through
  the beats (no captions; JSON events with crop rectangles), `scripts/capture-story.sh` records
  them at 2x under Xvfb, `video/` holds the Remotion composition, the clip cutter and the mix,
  `scripts/render-story.sh` does everything in one command. `Studio::regions()` names the
  studio's parts for cropping.
- Workbench: `OPENUI_GTK_WORKBENCH_START=<recording id>` (file stem, e.g. `sales-dashboard`)
  plays that recording on launch, for kiosk and live-demo setups.
- **Native motion** (`motion.rs`, docs/DESIGN.md): widgets created by a render fade in and rise
  with a damped spring, staggered 35 ms between siblings; numeric `Title`/`Text`/`Badge` text
  counts up (exact final text, never while streaming); children of the SDK layout slide to new
  places when the child list changes (FLIP); buttons, pressables, radio cards, segments and
  pills scale slightly while pressed. One tick callback per view, only while something moves;
  no re-render. `ViewOptions::with_motion`, `set_default_motion`/`default_motion`,
  `OPENUI_GTK_MOTION=0`, `OpenUiView::finish_motion`, `OpenUiView::running_animations`,
  counters `animations` and `animations_started`. Follows `gtk-enable-animations` live.
- New GTK suite `gtk_motion` (22 checks) in `scripts/test-all.sh`.

### Changed

- **Design system** (`theme.rs`): new identity (warm stone neutrals, iris violet accent),
  tokens for fills, text on fills, tints, rings, raised surfaces, fields and layered shadows;
  heavier, larger title scale with tabular figures; 16 px card radius with soft two-layer
  shadows; restyled fields (focus ring + halo), buttons, segmented control, choice pills, radio
  cards, pressables, checks, sliders, tables, quotes and code; harmonized chart series. Card
  padding 24 px (18 px nested; was 20 / 16). High contrast keeps AAA text and drops shadows.
  New contrast unit tests cover text, fills, badge tints, rings and chart series per scheme.
- Workbench chrome maps libadwaita's named colors to the same tokens in light and dark.
- Every existing GTK suite runs with motion off (`set_default_motion(false)` at start-up).

### Added (earlier, unreleased)

- **Hero screens.** New example host `examples/sales` (synthetic two-year weekly sales and a
  service-health store in SQLite) with two authored programs: a **Sales dashboard** (KPI row,
  weekly revenue vs last year, top products, revenue by region; range SegmentedControl) and an
  **Incident board** (service grid, 24-hour p95 latency chart, alert list whose **Acknowledge**
  Mutation writes the alert and an event row in one transaction). `sales-mcp` serves the same
  seven tools over MCP stdio. The inventory **Stock dashboard** is rewritten as a hero screen
  (KPI row with units, stock value, restock count and largest category; chart and table side by
  side). All three replay in the Workbench Recordings tab (11 authored recordings).
  `openui-gtk-demo --hero-screenshots DIR` writes light/dark PNGs of each screen and the
  Workbench replaying it; `scripts/hero-contact-sheet.py` builds the contact sheet.
- **Chart polish** (Cairo, no new props): rounded-top gradient bars with value labels placed
  outside, inside or hidden so they never collide; monotone cubic curves (no overshoot) with
  gradient area fills; donut with gaps and a big center total; dashed grid, right-aligned tick
  labels, hover guide and band highlight; legend chips with values; a shadowed hover card;
  grow-in on first data and eased updates when the shape is unchanged, off when
  `gtk-enable-animations` is false (tests turn it off or fast-forward with
  `testing::chart_finish_motion`). The accessible data table alternative is unchanged.

- **Export and use.** The Workbench's header bar has an **Export** menu (disabled while nothing
  is rendered or a stream runs): **Save program (.oui)…** writes the program with a `#`-comment
  provenance header, **Export as Rust app…** writes a ready Cargo project (program embedded as
  an escaped string literal, one typed stub per `Query`/`Mutation` tool returning a documented
  placeholder, destructive-looking mutations registered with `ToolOptions::destructive()` and
  a confirmation dialog, `--check`, README). Both use `GtkFileDialog` and report the path in a
  toast. Headless: `openui-gtk-demo --replay ID --export-oui FILE --export-app DIR --dump-tree
  FILE`.
- New crate `crates/openui-gtk-run`: the `.oui` format, the `openui-gtk-run FILE.oui` runner
  (own native window; tools it does not provide fail with a `tool-not-provided` diagnostic and
  a banner, no crash; `--export-app`, `--desktop` launcher on request, `--dump-tree`,
  `--screenshot`), shipped in the binary package with a sample `.oui`.
- SDK (additive): `program_tools(source) -> Vec<ProgramTool>` with `ProgramTool { name, kind,
  statements, args: Vec<ProgramToolArg { key, sample }>, defaults }` lists the host tools a
  program calls without a view.
- **MCP tool bridge.** `openui-gtk-run screen.oui --mcp "COMMAND ARGS"` serves the tools a
  screen calls from a Model Context Protocol server (stdio, JSON-RPC 2.0; a hand-written client,
  D-024): only referenced tools are exposed (`--mcp-allow` narrows), the server's `inputSchema`
  is the argument schema, call sites decide query/mutation, destructive tools
  (`destructiveHint` or a destructive-looking name) ask through a dialog (deny by default),
  `--mcp` repeats (collisions are errors), `--mcp-env KEY` passes variables (values redacted),
  `--mcp-timeout SECS`. Library: `mcp::{McpClient, ClientOptions, split_command,
  map_call_result}`, `mcp_bridge::{McpBridge, BridgeOptions, set_confirm_dialog}`,
  `runner::build_with`. New demo server `inventory-mcp` (the inventory database over MCP;
  shipped in the binary package with `inventory-editor.oui`), `inventory::call_tool`.
  Tests: `mcp-protocol` (scripted fake server: errors, malformed lines, crash mid-call,
  timeout, cancellation, size limit, environment) and `mcp_gtk` (real server, real widgets,
  before/after database checks, confirmation denied and approved, screenshots in
  `artifacts/screenshots/mcp/`).
- Tests: `export-unit` (tool discovery on all recordings, `.oui` round trips, literal escaping
  checked by compiling a probe with `rustc`), `runner_gtk`, `export_gtk` (all 9 recordings
  round-trip into the runner with equal render trees; generated inventory, triage and
  adversarial projects build offline and open a window).

### Changed

- `Table`: the minimum visible height when a container offers only the minimum is now about
  six 40 px rows (was 52 px rows), so short tables in stretched grid rows leave no blank band.
- Chart x-axis labels are kept inside the drawing (the first and last are no longer cut).

### Fixed

- KPI rows squeezed at 1920x1080 (Workbench maximized, inspector open) under a larger font:
  `+19.…` delta badges, `$14.48M` broken over two lines and captions wrapping in some cards
  only. `Badge` no longer ellipsizes text of up to 24 characters (longer text ellipsizes at no
  fewer than 24); `Title` wraps at word boundaries only, so its minimum width is its longest
  word; `Grid` with `minChildWidth` also keeps every column at least as wide as the widest
  cell's minimum width and balances wrapped rows (four cells: 4, 2 or 1 per row, never 3 + 1).
- Hero programs: compact money (`$14.5M`, `$136K`), the KPI comparison inside the delta badge
  (`+19.5% vs last year`), the sales products/region row at `minChildWidth` 480 (the product
  table no longer clips names beside the inspector), and a shorter ops uptime caption.
- `--hero-screenshots` also captures the Workbench at 1920x1080 with the inspector shown and at
  1480x920, and takes `--hero-font-scale S` (1.25 is the desktop's large-text setting).

## [0.1.0] - 2026-12-11

First release candidate. Local only: not published to crates.io, no remote release.

### Added

- **SDK** (`crates/openui-gtk`): `OpenUiView` streams OpenUI Lang into native GTK4 widgets
  (`push`, `push_bytes`, `finish`, `set_program`, `apply_patch`, `cancel`, `reset`), keyed
  reconciliation that keeps widget identity, focus, caret, selection and scroll across chunks,
  patches and theme changes, a frame-paced scheduler with backpressure, and `RenderStats`.
- **Components**: 46 of the 52 components of the pinned Intelligent UI library at `full`,
  4 `partial` (`Math` TeX subset, `Image` web URLs need a host fetcher, `Pressable` tokens
  only, `Checkbox` required marker), 2 `missing` by design (`YouTube`, `HtmlView` need a web
  view). Layout on a custom height-for-width container, forms on stock GTK controls,
  `Table` on `GtkColumnView`, `Chart`/`Svg`/`Math`/`Image` drawn with Cairo and Pango,
  `Markdown` via pulldown-cmark, Lucide 0.575 icons.
- **Runtime**: vendored openui-lang 0.1.1 with two additive patches (library functions,
  evaluation step budget); all 59 Intelligent UI library functions in pure Rust (45 full,
  14 partial with documented edge cases); built-in actions `@Set`, `@Reset`, `@Run`,
  `@ToAssistant`, `@OpenUrl`; `Query`, `Mutation`, `Action`.
- **Tools**: allowlisted host tools with timeouts, concurrency limits, a JSON Schema subset,
  per-kind allowlists, cancellation, stale-reply filtering and one confirmation API for
  destructive tools (`ToolOptions::destructive()` + `OpenUiView::set_confirm_handler`, deny by
  default; the earlier `with_confirmation` wrapper was removed before release, D-022).
- **Hardening**: limits (source bytes, statements, nesting, evaluation steps, nodes, depth,
  list items, image bytes/pixels, concurrent fetches, tool calls), URL policy, markup and CSS
  injection tests, secret redaction, AT-SPI accessibility checks, high contrast themes.
- **Prompt generator**: system prompt from the pinned spec, byte-identical to lang-core 1.3.0
  on 30 goldens.
- **Transport** (feature `live`): OpenAI-compatible SSE client on a worker thread, replay
  player, recording format `openui-gtk-recording/1`.
- **Workbench** (`crates/openui-gtk-demo`): libadwaita app with Gallery, Live and Recordings
  tabs, source stream view, inspector (tree, state, effects, metrics, problems), themes,
  speed control, demo database reset; `--tour` for the scripted demo video.
- **Examples**: `hello` (34 lines), `inventory` (SQLite read/write tools), `system` (read-only
  `/proc`), `triage` (SQLite issue tracker, the third data host), `custom-component` (host
  components and callbacks). Nine authored recordings replay them in the Workbench.
- **Evidence**: conformance runners (L1 59/59, L2 12/12 runtime and native), differential test
  against upstream lang-core, 4,903 function goldens, 10,153-run stream fuzz, GTK suites under
  Xvfb, benchmarks, coverage ledger, `scripts/evidence-manifest.py`.
- **Release tooling**: `scripts/package.sh` (source and binary tarballs, checksums),
  `scripts/capture-demo.sh` (demo video on a private Xvfb), `packaging/INSTALL.md`, an
  unbuilt local Flatpak manifest, CI workflow (not run remotely yet).

### Known limitations

See docs/LIMITATIONS.md. In short: no live model evaluation yet, the 14 language built-in
functions are not individually ledgered, parsing runs on the main thread (2,000-statement
programs flush in 26-97 ms p95 in burst mode), tested on Ubuntu 24.04 / X11 only.

[0.1.0]: https://github.com/TODO/openui-gtk/releases/tag/v0.1.0
