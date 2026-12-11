# Changelog

All notable changes to openui-gtk. The format follows Keep a Changelog; versions follow
SemVer (0.x: the public API in docs/API.md may still change with a decision entry).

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
