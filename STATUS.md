# Status

> **Newest: renderer-v2 (0.2.0 prepared, not published):** see
> ["renderer-v2"](#renderer-v2-020-branch-renderer-v2-not-merged-not-pushed) at the end of this file.

> **Release candidate 0.1.0:** see ["0.1.0 release candidate (M7)"](#010-release-candidate-m7) at the
> end of this file. It supersedes the older "Specification coverage", "Measured performance",
> "Known limitations" and "Next actions" sections below, which are kept as history.

- **Phase:** M0, M1 (layout, text, theme, gallery), library functions, M2 (forms, actions,
  queries, mutations, native L2), M3 (data/media/drawing), M4 (streaming, identity,
  performance) and M6 part one (Workbench, recordings, live transport, examples, prompt
  generator) and M5 (security, limits, accessibility, CI) are on `main`. `feat/triage` (from
  `main` 12372be) adds T6.5, the third host (issue triage), folds the two confirmation APIs into
  one (D-022) and fixes the inventory restock board layout; not merged yet.
- **Date:** 2026-12-11
- **Branch:** `main` (local only, no remote); `feat/layout`, `feat/functions` and `feat/forms` merged.
- **Machine:** Ubuntu 24.04.4, 16 CPUs, 14.8 GiB RAM, rustc 1.100.1, GTK 4.14.5,
  libadwaita 1.5.0 (user-level -dev extraction in `~/.local/gtkdev`), Xvfb, xdotool, ffmpeg
  (`artifacts/environment.json`).

## Completed work (M1)

- Layout: a custom container `OpenUiLayout` (height-for-width `measure`/`size_allocate`) backs
  `Col`, `Row`, `Box`, `Card` (flex: gap in 4px steps, article flow spacing for `Col` without
  gap, align, justify incl. between, wrap, flex grow, shrink to min, px/% sizes), `Grid`
  (1-12 equal columns, `minChildWidth` drops columns as the width shrinks) and the `Carousel`
  track. `Spacer` and `Divider` are a growing box and a `GtkSeparator`.
- `Carousel`: scrolled track of focusable item frames, arrow/Home/End keys, previous/next
  buttons shown only when there is more, snap to the nearest item after scrolling stops,
  animation off when the desktop disables animations. `Popover`: `GtkMenuButton` + `GtkPopover`
  with trigger and content slots.
- Text: `Title` (heading role and level), `Text` (escaped inline Markdown to Pango: code, bold,
  italic, strike, http(s) links; maxLines with ellipsis; lists mixing strings and nodes),
  `Caption`, `Label`, `Badge` (tones, icon), `Link` (`GtkLinkButton`, click → `open_url` host
  event, unsafe URLs as plain text), `List`/`ListItem` (bullet, number, none, custom marker,
  timeline), `Quote`, `Code` (copy on click). `Icon` (M1 partial, now full with M3's Lucide set).
- Theme: generated stylesheet per scheme (light, dark, high-contrast light/dark), every rule
  scoped under `.openui-view.openui-scheme-*`; tokens for canvas, card, ink, muted, faint,
  surfaces, borders, accent, status colors and tints, radius, type scale. Model colors become
  generated classes from parsed numbers only. `System` follows the desktop dark preference
  live; an explicit theme overrides it; switching keeps widget identity and bound state.
  A new view now starts with the `System` scheme applied (before M1 it had no scheme class
  until `set_theme`). `Theme::HighContrast` is implemented.
- Reconciler: `mount_children` also runs after create/update and when a child is no longer
  under the node's widget; children reused under a replaced parent are detached through the
  old container first (root and type replacement keep child instances).
- Additive API: `NodeHandle::open_url(url) -> bool` (documented in `docs/API.md`).
- Gallery: `crates/openui-gtk-demo/gallery/*.oui` (20 components, 71 normal/optional/edge/nested
  examples) rendered through `OpenUiView`; headers come from the pinned spec. The demo is a
  libadwaita split view with a theme switcher; `openui-gtk-demo --screenshots DIR` writes every
  page in light and dark (`artifacts/screenshots/gallery/`, 40 PNGs, reviewed by eye).
- `StatusPill` host component example with a host callback (test, registry group).

## Completed work (M0)

- Upstream pinned: thesysdev/openui `1d57534909714a1006ad5614444a6bfb3532dc1d` (2026-12-10),
  OpenUI Lang 1.1 spec, 1.0 conformance fixtures (59 cases, 12 with interactions), Intelligent UI
  LibrarySpec generated from the pinned package. Hashes and licenses in `UPSTREAM.md`.
- Real spec counts (`artifacts/coverage.json`): **52 components** (incl. web-only `YouTube`,
  `HtmlView`), **214 props**, **59 library functions**, **0 library actions**, **14 built-in
  functions**, **5 built-in actions**, **3 reserved forms**. All statuses `missing` until tests
  are attached in M1-M3.
- Runtime decision (DECISIONS D-003): vendor `openui-lang` 0.1.1 with one additive patch
  (`Runtime::set_functions`). Our runner: unpatched 57/59 L1, patched 59/59 L1; 12/12 L2
  runtime-only both.
- Workspace: `crates/openui-gtk` (SDK), `crates/openui-gtk-tests` (runners, GO gate,
  `spec-inventory`), `crates/openui-gtk-demo` (placeholder adw window), `examples/hello`,
  `crates/openui-gtk-lang`. gtk4 0.11.5 (`v4_14`), libadwaita 0.9.2 (`v1_5`, optional `adwaita`
  feature). MSRV 1.92 declared.
- Public API and registry contract frozen: `docs/API.md`.
- Vertical slice: streamed Card/Title/Input/Button/Text, real GtkEntry typing → bound state,
  Query and async Mutation through registered tools, sibling chunk keeps entry instance, text,
  caret and focus; two views isolated; patch/cancel/reset/destroy lifecycle.

## M2: forms, actions, queries, mutations (merged from `feat/forms`)

- 13 native form controls: `Button`, `IconButton`, `Pressable`, `Input`, `TextArea`, `Select`,
  `SegmentedControl`, `Slider`, `Checkbox`, `RadioGroup`, `DatePicker`, `Timer`, `Form`
  (`crates/openui-gtk/src/widgets/forms/`). 9 `full`, 4 `partial` in `coverage.json`
  (Button/IconButton `icon` was a curated lucide map of 78 names, full since M3's shared Lucide
  set; Pressable `background`/`radius`:
  tokens only; Checkbox: required marker only as accessible state).
- Two-way binding with signal guards, form fields for unbound inputs, upstream validation
  semantics (blur, clear on edit, all before a send), Enter submit, refusal while streaming
  (`bindings.rs`, `session.rs`; DECISIONS D-007).
- Tool policy: `register_tool_with` + `ToolOptions` (timeout, concurrency limit, JSON Schema
  subset, per-kind allowlist), `ToolError`, cancellation, stale/late reply filtering,
  superseded query fetches, `query_status`, `refresh`, `pending_tool_calls` (D-008, API.md
  "M2 additions").
- GTK 4.14 dropdown focus bug found and worked around (D-009): it caused a ~30% SIGSEGV.
- Forms styling uses the M1 theme tokens (`FORMS_CSS` in `theme.rs`, filled per scheme incl.
  high contrast); Pressable colors/radii reuse the M1 `openui-bg-*`/`openui-radius-*` classes.
- Screenshots: `artifacts/screenshots/forms/gallery-light.png`, `gallery-dark.png`
  (libadwaita, error/disabled/selected states), `walkthrough-xdotool.png`.

M2 test results on the merged `main` (2026-12-11, `CARGO_BUILD_JOBS=4 ./scripts/test-all.sh`,
exit 0, Xvfb 1400x1100, `GSK_RENDERER=cairo`): fmt, clippy `-D warnings`, the three builds and
rustdoc ok; unit 52 passed; doctest 2; `functions_golden` 1; conformance L1 59/59 and
runtime-only L2 12/12; fixture hashes 2; coverage ledger up to date (81 full, 19 partial,
33 missing entries); GO gate 22/0/0; M1 `gtk_layout` 47/0/0; **native L2 `gtk_l2_native`
14/0/0** (12/12 cases through real GTK widgets + 2 meta checks incl. a negative control);
**`gtk_forms` 94/0/0** (signal level); **`gtk_walkthrough` 12/0/0** (real X11 keyboard and
mouse via xdotool); `gtk_forms_gallery` 3/0/0. Result files:
`artifacts/test-results/{conformance-l2-native,gtk-forms,gtk-walkthrough-xdotool,gtk-forms-gallery}.json`.

## T6.5 third host, one confirmation API, restock polish (`feat/triage`, 2026-12-11)

- **examples/triage** (third host, D-023): a seeded synthetic SQLite issue tracker (30 issues
  of a fictional notes app, comments, change history; `$XDG_DATA_HOME/openui-gtk/triage-demo.sqlite`
  or `--db FILE`). Read tools `list_issues` (search, status, priority, assignee, area),
  `get_issue` (comments + history), `triage_summary` are `queries_only`; write tools
  `update_issue` (status/assignee/priority, one transaction with history rows) and
  `add_comment` are `mutations_only` with schemas; `close_issue` is `.destructive()` and the
  only way to close. Registered through the public SDK API only; nothing shared with inventory.
- Three authored programs (labelled authored fixtures, also `recordings/triage-*.json`):
  **Triage queue** (search entry, status segments, priority/assignee selects, native Table with
  per-row Edit that loads a dynamic edit form, close with reason), **Issue detail** (comment
  thread, comment form, start progress, close as fixed, history), **Team workload** (donut and
  bar Charts, stacked per-person chart, Table of unassigned issues with per-row Assign). The
  board and detail layouts wrap below ~1100 px (checked at 720 px and in the Workbench).
- **One confirmation API (D-022):** `with_confirmation`/`Confirmation` removed; destructive tools
  use `ToolOptions::destructive()` + `OpenUiView::set_confirm_handler` (deny by default).
  Inventory, its GTK suite, the inventory app and the Workbench migrated; API.md has the
  migration, SECURITY.md updated. Hosts provide dialog text (`inventory::confirmation_text`,
  `triage::confirmation_text`).
- **Workbench:** registers the triage tools, opens the tracker next to the inventory DB
  (`workbench::triage_path`), "Reset demo database" restores both; new shot
  `artifacts/screenshots/workbench/10-triage-board-light.png`.
- **Restock board polish:** item names no longer wrap (stock count moved under the status badge,
  category dropped from the caption, name limited to one line); `recordings/inventory-restock.json`
  and the Workbench screenshots regenerated.
- Screenshots: `artifacts/screenshots/triage/{board,issue,workload}-{light,dark,narrow-light}.png`
  (looked at; fixed raw series keys in the chart legend, a squeezed table in narrow widths, a
  "1 comments" plural and a cut-off workload page).

Results of the final `CARGO_BUILD_JOBS=2 ./scripts/test-all.sh` (exit 0): fmt, clippy
`-D warnings`, builds, unit 126, doctests 5, `triage_db` 7, `inventory_db` 6, GO gate 22/0,
layout 47/0, L2 native 14/0, forms 94/0, walkthrough 12/0, forms gallery 3/0, data 42/0,
stream 51/0, security 27/0, a11y 29/0, `inventory_gtk` 12/0, `system_gtk` 19/0, `custom_gtk` 6/0,
**`workbench_gtk` 20/0** (adds triage replay and triage reset), **`triage_gtk` 31/0** (real
widgets: filters, edit before/after, close refused without handler / denied / approved,
comment, assign, reopened tracker, 9 screenshots), clean-host smoke, rustdoc, secret scan,
license audit. `triage_gtk` runs on a 1600x1600 Xvfb screen (full-page screenshots).

## M5: security, limits, accessibility, CI (`feat/hardening`, 2026-12-11)

- Limits (`Limits`, `ViewOptions::with_limits`): statements, source nesting, evaluation steps
  (vendor patch 0002), render depth, nodes, list items, tool calls in flight; image bytes,
  pixels and concurrent fetches. Refusals keep the last good UI and give `limit-*` diagnostics.
- Destructive tools: `ToolOptions::destructive()` + `set_confirm_handler`, deny by default
  (`tool-confirmation-required` / `-denied`). Since `feat/triage` the only confirmation API:
  M6's `with_confirmation` was removed (D-022).
- Policies: `@OpenUrl` only passes absolute http(s) (`unsafe-url`); secret redaction
  (`redact_secrets`, `register_secret`) applied to `diagnostics()` and the inspector.
- Fixed security bugs found by the new tests: image cache let a view without file access show
  a file another view loaded; a 60000 x 60000 PNG header made the decoder allocate the full
  image (OOM kill); `@OpenUrl` passed `javascript:`/`file:` URLs to the host.
- Accessibility fixes found through AT-SPI: GTK 4.14 Tab trap on selectable labels, paragraph
  Tab stops, RadioGroup role, Link and Flashcard names, decorative images and the required star
  exposed, RTL rows not mirrored, AA contrast of filled buttons, choices and muted text.
- Docs: `docs/SECURITY.md`, `docs/ACCESSIBILITY.md` (Orca **blocked**, manual checklist),
  `docs/LIMITATIONS.md`; API and D-018..D-021.
- CI: `.github/workflows/ci.yml` and `deny.toml`, **not run remotely** (no remote). Locally
  `test-all.sh` covers it except the release build, the MSRV toolchain and cargo-deny.
- Clean host: `scripts/clean-host-smoke.sh` builds and runs a throwaway path-dependency host in
  /tmp (own LibrarySpec, custom widget, query tool, confirmed destructive mutation,
  push/finish) and deletes it: passed. `cargo package --list`: 64 files; the verify build
  fails because the packaged manifest resolves the unpatched `openui-lang` from crates.io and
  the spec is outside the crate: publishing is **blocked** (docs/LIMITATIONS.md).
- Licenses: `scripts/license-audit.py` 139 crates, 0 problems. Secret scan
  (`scripts/secret-scan.sh --history`): no findings outside the allowlisted test files with
  fake keys.

| M5 step | Result |
| --- | --- |
| `gtk_security` (confirmation, sessions, limits, images, URI/markup/CSS, redaction, isolation, 240-case seeded fuzz; under `prlimit --as=8GB`) | **27 passed, 0 failed** |
| `gtk_a11y` (AT-SPI roles/names/states/relations, form errors, Tab order, activation, RTL, contrast/clipping/overlap over light/dark × 800/1280/1920 × 100/150/200%, high contrast AA and AAA, empty/error/loading) | **29 passed, 0 failed**; 27 screenshots in `artifacts/screenshots/a11y/` |
| unit (`--features live --lib`), doctests | 126 passed, 5 passed |
| clean-host smoke | passed |
| all other suites after the merge | pass (counts below unchanged in kind: GO gate 22, layout 47, forms 94, walkthrough 12, L2 native 14, forms gallery 3, data 42, stream 51, inventory 12, system 19, custom 6, Workbench 18) |

## M4: streaming, identity, performance (merged from `feat/stream`)

- Streaming input: `push` only appends; one parse per render covers all text received since
  the last (anything that reads the program parses first). `push_bytes` + `Utf8Decoder` for
  byte streams. Frame scheduler: one scheduled flush per view, paced to the frame clock while
  streaming, unpaced for input/replies/finish/patch, backpressure at 64 KiB unparsed, cancel
  and reset clear everything scheduled (D-015). `finish` skips the final parse when it would
  equal the last one.
- Reconciler: compares with the last rendered tree, skips identical subtrees, moves the
  fewest children (LIS), renames colliding keys with a `renderer-key-collision` warning,
  never reuses a disposed widget; Timer sources stop on replacement and drop (D-016).
- No vendor patch: measured, the parser's cost is the whole-program `build` (D-014,
  `crates/openui-gtk-lang/PATCHES.md`).
- Instrumentation: `instrumentation::counters()` (live sessions, scheduled renders, wake
  timers, Timer sources, child moves); `RenderStats` gains `skipped`, parse/build/apply µs and
  the stream sequence.
- Tests: `stream_fuzz` (12 fixtures, fast fuzz in the unit tests, full 10,153-run fuzz in
  `scripts/fuzz.sh`: 0 failures, 93,212 intermediate renders checked, one oracle error found
  and kept as a regression), `differential` against the pinned upstream lang-core (7,474
  states: 7,445 exact, 19 key-order only, 10 allowlisted known mismatches, 0 new),
  `gtk_stream` (scheduler, reconcile, preservation incl. Table row selection, popups, slider drag, Timer,
  2,000-statement stress, GTK fuzz subset of 249 runs, 120-cycle lifecycle).
- Benchmarks: `scripts/bench.sh`, `docs/BENCH.md`, `artifacts/benchmarks/`.

## Actual test results (2026-12-11, all run by `./scripts/test-all.sh`, exit 0)

| Step | Command | Result |
| --- | --- | --- |
| fmt | `cargo fmt --all --check` | ok |
| clippy | `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | ok, 0 warnings |
| builds | `cargo build -p openui-gtk --locked`, `... --features adwaita`, `cargo build --workspace --all-targets --locked` | ok |
| unit | `cargo test -p openui-gtk --features live --lib --locked` | 115 passed after the M4 merge (includes the fast stream fuzz, ~1,700 runs) |
| doctest | `cargo test -p openui-gtk --doc --locked` | 2 passed (compile-only `no_run`) |
| conformance | `cargo test -p openui-gtk-tests --test conformance --locked` | L1 59/59, L2 runtime-only 12/12, runner negative controls pass |
| stream fixtures | `cargo test -p openui-gtk --lib --locked stream_fuzz::stream_fixture_expectations` | 1 passed (12 streaming fixtures) |
| differential | `cargo test -p openui-gtk-tests --test differential --locked` | 2 passed (0 new semantic mismatches vs upstream) |
| bench workloads | `cargo test -p openui-gtk-bench --locked` | 2 passed |
| fixture hashes | `cargo test -p openui-gtk-tests --test fixture_hashes --locked` | 2 passed |
| coverage ledger | `cargo run -p openui-gtk-tests --bin spec-inventory --locked -- --check` | up to date |
| GTK GO gate | `dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" cargo test -p openui-gtk-tests --test gtk_go_gate --locked` | **22 passed, 0 failed, 0 skipped** |
| GTK M1 layout gate | `dbus-run-session -- xvfb-run -a -s "-screen 0 1280x1024x24" cargo test -p openui-gtk-tests --test gtk_layout --locked` | **47 passed, 0 failed, 0 skipped** |
| M2 suites | `gtk_l2_native`, `gtk_forms`, `gtk_walkthrough`, `gtk_forms_gallery` under `dbus-run-session -- xvfb-run` | see "M2" section |
| M6 suites | `prompt_golden`, `transport_live`, `inventory_db`, `system` lib; GTK `inventory_gtk`, `system_gtk`, `custom_gtk`, `workbench_gtk` | see "M6" section |
| M4 GTK streaming | `gtk_stream` under `dbus-run-session -- xvfb-run` | **51 passed, 0 failed, 0 skipped** (after the M4 merge, incl. Table row selection) |
| full stream fuzz (separate) | `./scripts/fuzz.sh` | 10,153 runs, 0 failures (`artifacts/test-results/stream-fuzz.json`) |
| rustdoc | `cargo doc -p openui-gtk --no-deps --locked` | ok |

GTK suites run under Xvfb with `GSK_RENDERER=cairo`. The M1 gate groups: keys (insertion,
reorder, conditional, shared reference, root and type replacement, stable text update with
reuse counts, streaming, `@Each`), layout (nested fixture with exact geometry, responsive Grid
4→2→1→4 columns, Row wrap, justify/Spacer/align, percent width, Card padding, long text,
empty children, Carousel keys/snap/buttons, Popover), props per component, safety (malformed,
unknown, wrong-typed programs, CSS-like color injection), theme (identity and entry state
across Light/Dark/HighContrast, token colors per scheme, live system follow vs override,
host widgets untouched), gallery (all 71 examples render with no diagnostics and together set
every declared prop), registry (`StatusPill`).

Result files: `artifacts/test-results/conformance-l1.json`,
`conformance-l2-runtime-only.json`, `gtk-go-gate.json`, `gtk-layout.json`; screenshots
`artifacts/screenshots/m0-go-gate.png` (captured by the gate) and
`artifacts/screenshots/gallery/<Component>-{light,dark}.png`. Logs (`*.log`) are local only.

Negative control done once by hand: forcing `Input` updates to `Replace` makes 6 GO gate checks
fail (identity, focus, patch, xdotool), so the identity checks are not vacuous.

L2 note: the 12/12 interaction result is **runtime-only** (runtime API replay). Native L2
through GTK signals is M2. The GO gate already drives real widgets (GtkText `insert-at-cursor`,
`GtkButton::clicked`, and real X11 key events via xdotool).

## M3 data, media and drawing widgets (merged from `feat/data`, 2026-12-11)

Components: `Table`, `Chart`, `Svg` + 9 shapes, `Markdown`, `Icon`, `Flashcard`,
`Celebration` **full**; `Math` and `Image` **partial**; `YouTube`, `HtmlView` **missing**
(no web view: a YouTube card with an open-in-host button, HtmlView on the SDK fallback). Details and limitations: `docs/COVERAGE.md`,
decisions D-012, API additions in `docs/API.md` (`NodeHandle::is_streaming`,
`ImageFactory`/`ImagePolicy`). New deps: `pulldown-cmark` 0.13, `pangocairo` 0.22; Lucide 0.575
path data vendored (ISC).

Merged into `main` with M1 and M2: one Lucide 0.575 icon source (`widgets/data/icon.rs`, a
symbolic paintable) now serves `Icon`, `Badge`, `Button`, `IconButton` and `Timer` (the
Adwaita maps `widgets/icons.rs` and `widgets/forms/icons.rs` are gone); Cairo drawings read the
M1 theme tokens (`theme::palette_of`); `Svg` and `Flashcard` mount child components in
`OpenUiLayout`; inline `Math` inside `Text` is checked in M1's inline row.

Results on `main` after the merge (`./scripts/test-all.sh`, exit 0, `CARGO_BUILD_JOBS=3`,
2026-12-11): fmt, clippy `-D warnings`, all builds, unit 94 passed, doctests 3, function
goldens, conformance, fixture hashes, ledger check, GTK suites at 1400x1100: GO gate 22/0,
layout 47/0, native L2 14/0, forms 94/0, xdotool walkthrough 12/0 (one earlier run dropped a
typed character under load and passed on rerun), forms gallery 3/0, **data widgets 42/0**
(17 screenshots in `artifacts/screenshots/data/`).

## M6 part one: Workbench, recordings, live transport, examples (`feat/workbench`, 2026-12-11)

What works end to end (all through the public SDK API):
- **Workbench** (`cargo run -p openui-gtk-demo`): libadwaita window with Gallery / Live /
  Recordings tabs; left pane with prompt or recording list, source stream (last chunk
  highlighted) and progress; center surface rendered only by `OpenUiView`; collapsible inspector
  (Tree with native GType, key, statement, outcome and changed props; State; Effects with
  redacted payloads and durations; Metrics with create/update/reuse counts and chunk→widgets
  latency p50/p95; Problems). Selecting a node outlines its widget and its source statement.
  Controls: copy source, reset, play/pause, restart, speed (0.25×–4×, instant), cancel, theme
  (system/light/dark/high contrast), inspector toggle, reset demo database, save live recording.
- **Recordings** (`recordings/*.json`, format `openui-gtk-recording/1`, D-013): 6 authored
  fixtures (inventory restock/editor/dashboard, system overview/processes/storage), labelled
  "Authored fixture · not model output". Replay uses the recorded timing and the same push path
  as live.
- **Live** (feature `live`): OpenAI-compatible SSE over a worker thread with a bounded channel,
  cancel, timeouts, `[DONE]`; env-only config; key redacted. System prompt from the pinned spec
  (T0.16) plus the host's tool descriptors. **No real model call was made**; tested only against
  local mock servers.
- **examples/inventory**: seeded synthetic SQLite DB, read tools (queries only) and write tools
  (mutations only, JSON schema, transactions, CHECK constraint), `discontinue_item` behind a
  confirmation dialog, reset-demo-DB button; dashboard uses native Table and Chart (M3).
- **examples/system**: read-only `/proc` inspector (no command lines, environment or host name).
- **examples/custom-component**: `StatusPill` / `ResourceMeter` plus a host callback.
- **examples/hello**: 34 lines, two programs (streamed and `set_program`) on one `Library`.

Results (run by `./scripts/test-all.sh`, exit 0):

| Suite | Result |
| --- | --- |
| `openui-gtk --features live --lib` | 109 passed |
| `prompt_golden` | 3 passed (30 byte-exact goldens vs lang-core 1.3.0) |
| `transport_live` (mock SSE servers) | 10 passed |
| `inventory_db` (before/after, restart persistence, policy) | 6 passed |
| `system` lib | 12 passed |
| `inventory_gtk` | 12 passed, 0 failed |
| `system_gtk` | 19 passed, 0 failed |
| `custom_gtk` | 6 passed, 0 failed |
| `workbench_gtk` (replay, pause/speed/cancel, inspector vs `RenderStats`, highlight, theme identity, clipboard, DB reset, live via mock) | 18 passed, 0 failed |

`examples/hello` is built by test-all and was run once headless for 20 s without errors; it has
no assertions. Screenshots: `artifacts/screenshots/workbench/` (9 PNGs: replay mid-stream light,
complete light, effects, metrics dark, tree dark, dashboard with Table + Chart, system dark,
live tab, gallery). `artifacts/screenshots/system/` is not committed (it shows local process
names).

## Measured performance

See `docs/BENCH.md` (M4, release, Xvfb). Keyed p95 apply at 200 statements: 0.95-6.2 ms for
flat/nested/table-like and form at 60 tokens/s; 14.9 ms (form, 64-byte bursts) and 14.6 ms
(chart-like) miss the 8 ms target. The vendored parser's whole-program `build` per push is the
main cost at 2,000 statements.

## Specification coverage

*(Historical, M1; superseded by the 0.1.0 section at the end.)* `artifacts/coverage.json` (133 entries): components 19 `full`, 1 `partial` (`Icon`), the rest
`missing` (M2 inputs/forms, M3 media/data/drawing, `Markdown`, `Math`). M0 prototype
factories for `Stack`, `Form`, `Input`, `Button` stay `missing` until M2 attaches prop tests.

## Known limitations

- MSRV 1.92 declared but only built with rustc 1.100.1.
- `Code` is plain monospace (no syntax highlighting).
- A child chosen by a ternary has no statement in the evaluated tree, so it gets a positional
  key (D-004); a sibling inserted before it can shift that key.
- A user scroll during a Carousel scroll animation is overridden by the animation's end value.
- Parsing runs on the main thread. It is coalesced to one parse per render (at most one per
  frame, stretched when a flush is slower), but each parse rebuilds the whole program, so
  2,000-statement programs flush in 26-97 ms (p95) while streaming fast.
- Workbench: high contrast switches the generated surface only; libadwaita 1.5 cannot force
  high contrast on the window chrome.
- Live mode is untested against a real provider (no authorization for model calls).

## Blocked external tasks

- Orca screen reader session (needs a desktop with audio; checklist in docs/ACCESSIBILITY.md).
- Remote CI run (no remote) and crates.io publishing (vendored patched dependency).
- Live model calls (need authorization).

## How to run

```bash
source scripts/env.sh
./scripts/check-env.sh
./scripts/test-all.sh
xvfb-run -a cargo run -p hello          # or on a desktop: cargo run -p hello
cargo run -p openui-gtk-demo            # Workbench (Gallery / Live / Recordings)
OPENUI_MODEL=... OPENAI_BASE_URL=... OPENAI_API_KEY=... cargo run -p openui-gtk-demo   # enables Live
cargo run -p inventory                  # standalone inventory host
cargo run -p triage                     # standalone issue triage host (third host)
xvfb-run -a -s "-screen 0 1920x1200x24" cargo run -p openui-gtk-demo -- --workbench-screenshots artifacts/screenshots/workbench
cargo run -p openui-gtk-demo -- --author-recordings recordings   # regenerate authored fixtures
xvfb-run -a -s "-screen 0 1280x4000x24" cargo run -p openui-gtk-demo -- --screenshots artifacts/screenshots/gallery
cargo run -p openui-gtk-tests --bin spec-inventory   # regenerate artifacts/coverage.json
```

## Artifact locations

`artifacts/coverage.json`, `artifacts/environment.json`, `artifacts/test-results/`,
`artifacts/evaluation/` (unpatched runtime evidence), `artifacts/screenshots/`.

## Next actions

0. Merge `feat/triage` into `main`; run the CI workflow once a remote exists.
1. M3 is merged (data, media and drawing widgets; one Lucide 0.575 icon source for Icon,
   Badge, Button, IconButton and Timer). Next: Math beyond the TeX subset, Image loading shimmer.
2. M6 rest: T6.9 multi-model evaluation (needs authorization for model calls). T8.6 (an
   interface from an independent prompt on a new data source) could reuse the triage tracker.
3. M2 follow-up: a direct IME preedit test.

## Library functions (task 03, branch `feat/functions`)

- All 59 functions of the pinned Intelligent UI spec are implemented in pure Rust
  (`crates/openui-gtk/src/functions/`) and installed by `Library::intelligent_ui()` through
  `Runtime::set_functions`. Clock, time zone and random source are injectable (`FunctionEnv`).
- Ledger (`artifacts/coverage.json`, `docs/COVERAGE.md`): **45 full, 14 partial, 0 missing**.
  Partial: date functions (non-ISO date text beyond a V8 legacy subset), `GroupBy`/`Pivot`/
  `Bucket`/`Stats` (Infinity overflow cannot cross the JSON boundary), `Slice`/`Pad`/`Split`
  (lone UTF-16 surrogates).
- Reference goldens: 4903 programs generated by `scripts/gen-function-goldens.cjs` from the
  upstream TypeScript at `1d57534909714a1006ad5614444a6bfb3532dc1d` through the upstream parser and
  evaluator (Node v24.22.2, ICU 78.3, `TZ=America/New_York`, fixed clock and `Math.random`
  sequence, seeded fuzz). Result: 4896 match (value, runtime errors, parse errors), 4 known
  deviations pinned in the test, 3 skipped (lone surrogate). Negative control done once by hand:
  perturbing `@Lerp` by 1e-9 fails its goldens (and nothing else new).
- Tests run on commit `9098778` plus the docs/ledger changes of the third commit, by
  `./scripts/test-all.sh` (exit 0, `CARGO_BUILD_JOBS=3`): fmt, clippy `-D warnings`, builds,
  unit 29 passed (14 new function tests), doctest 2, `functions_golden` 1 passed, conformance
  L1 59/59 and L2 runtime-only 12/12, fixture hashes, coverage ledger up to date, GTK GO gate
  22 passed / 0 failed / 0 skipped, rustdoc.
- Not done here: the 14 language built-in functions fixtures (T3.8 stays `partial`).

## 0.1.0 release candidate (M7)

### Release Candidate

`feat/release` (from `main` 12372be, `main` 0df2feb merged in: third host, single confirmation
API, restock polish). Version 0.1.0, 2026-12-11. Local only: no remote, nothing pushed,
published or submitted. Release material: `README.md`, `CHANGELOG.md`, `CONTRIBUTING.md`,
`RELEASING.md`, `docs/{ARCHITECTURE,QUICKSTART,EVALS}.md`, `submission/`, `packaging/`.

### Completed Work

- README with slogan, a real GIF from the Workbench, a three-command offline quickstart, the
  verbatim `examples/hello` host, architecture, measured results with evidence links,
  tested versions, license and credits.
- Docs: ARCHITECTURE (data flow, crates, widget mapping, identity), QUICKSTART, EVALS (offline
  evidence; no live model call was made), CHANGELOG 0.1.0, CONTRIBUTING, RELEASING; COVERAGE
  gains a 0.1.0 summary and an all-components table; LIMITATIONS and API refreshed (additive).
- `scripts/package.sh` → `dist/`: `git archive` source tarball, stripped Linux x86_64 release
  binaries (Workbench, hello, inventory, system, custom-component, triage), recordings, a
  launcher, `INSTALL.md`, `BUILD-INFO.json` (commit, toolchain, NEEDED libraries) and verified
  `SHA256SUMS`; removes `target/release` afterwards. Flatpak manifest in `packaging/flatpak/`
  (not built).
- `scripts/capture-demo.sh` + `openui-gtk-demo --tour`: Xvfb + ffmpeg capture of the packaged
  Workbench driven by real X11 input (xdotool typing, slider drag, clicks), captions from
  timed markers, a permanent "OFFLINE REPLAY · authored fixture, not model output" tag, title
  and closing cards, no audio. Frames were extracted and looked at.
- `scripts/evidence-manifest.py` → `artifacts/evidence-manifest.json` (`--check` verifies
  spec hashes, result files, media and `dist/` checksums).
- `submission/`: TITLE, DESCRIPTION, TECHNICAL_HIGHLIGHTS, JUDGING_EVIDENCE, SOCIAL_POST,
  VIDEO_SCRIPT, SUBMISSION_CHECKLIST (public URLs are TODO).

### Actual Test Results

Final `CARGO_BUILD_JOBS=2 ./scripts/test-all.sh` on the merged tree (code at
97bcdcc, after the merge of `main` 0df2feb): **exit 0, 39 steps, "all suites passed"**.
fmt ok; clippy `-D warnings` ok; four builds ok; unit 126/0; doctests 5/0; function goldens
4,896 of 4,903 equal (4 known, ledgered); prompt goldens 3/0; transport (local mock server)
10/0; `inventory_db` 6/0; `triage_db` 7/0; system unit 12/0; stream fixtures 1/0 (12
fixtures); conformance L1 59/59, L2 runtime 12/12; differential 0 new mismatches; bench
workloads, fixture hashes, coverage ledger ok. GTK under Xvfb, 15 suites, 429 checks, 0
failed: GO gate 22, layout 47, L2 native 14, forms 94, walkthrough (xdotool) 12, forms
gallery 3, data 42, stream 51, security 27, a11y (AT-SPI) 29, `inventory_gtk` 12,
`system_gtk` 19, `custom_gtk` 6, `workbench_gtk` 20, `triage_gtk` 31. Clean-host build ok,
rustdoc ok, secret scan (`--history`) ok, license audit ok. `git diff --check 12372be HEAD`
clean. `./scripts/fuzz.sh` exit 0: 10,153 seeded runs over 141 programs, 361,520 chunks, 93,212 renders checked, 0 failures. Packaged binaries: `--workbench-screenshots` wrote 9 PNGs (exit 0) and
each example ran 8 s under Xvfb without crashing (pre-merge build; the post-merge package was
rebuilt with `package.sh`, exit 0, and drove the demo capture). Quickstart on the merged tree: `./scripts/check-env.sh`
exit 0; `cargo run --locked -p openui-gtk-demo` under `xvfb-run` stayed up for 25 s with no
crash (stopped by `timeout`, exit 124).

### Measured Performance

`docs/BENCH.md` (release build, Xvfb, Cairo). Headline from the M4 run: flat-200 keyed p95
apply 1.47 ms vs 8.21 ms rebuild-all, 0 vs 1,207 missed frames at 60 tokens/s. Release
candidate re-run (`artifacts/benchmarks/rc-0.1.0/`, commit 651913d, `./scripts/bench.sh` exit
0, `target/release` removed afterwards): keyed vs rebuild-all burst p95 apply flat 1.27 / 4.93
ms, nested 1.68 / 4.46, table-like 4.48 / 22.47, form-198 11.30 / 36.11, chart-like 11.46 /
22.46; at 60 tokens/s 0 / 877 missed frames (flat-200) and 0 / 537 (form-198). The < 8 ms
target is met for flat, nested and table-like and missed for form and chart-like in bursts.

### Specification Coverage

`artifacts/coverage.json` (pinned upstream `1d57534`, OpenUI Lang 1.1): components 52 = 46
full, 4 partial, 2 missing (`HtmlView` has no web view by design, `YouTube` is a placeholder
card); props 214 = 199 / 10 / 5; library functions 59 = 45 full / 14 partial; built-in
actions 5/5; reserved forms 3/3. The 14 language built-ins are implemented in the vendored
runtime but ledgered `missing` because no ledger test is attached to them yet. Totals: 99
full, 18 partial, 16 missing.

### Known Limitations

Full list: `docs/LIMITATIONS.md`. In short: no live model was called (Live mode is tested
against a local mock server only); the demo is an offline replay of authored fixtures; Linux
only (tested Ubuntu 24.04, GTK 4.14.5, libadwaita 1.5.0, rustc 1.100.1); Flatpak manifest not
built; form and chart-like programs miss the 8 ms p95 target in 64-byte bursts; whole-program
parse per render dominates at 2,000 statements; libadwaita 1.5 cannot force high contrast on
window chrome; no Orca session yet.

### Blocked External Tasks

- Make the repository public and push (no remote exists; the agent may not push).
- Upload `artifacts/demo/openui-gtk-demo.mp4` (YouTube), post on X/LinkedIn, submit on
  burnthechat.com (deadline Dec 20, 11:59 PM PT).
- Remote CI run, crates.io (vendored patched `openui-lang`), live model evaluation (needs
  authorization), Orca session (needs a desktop with audio).

### How to Run

```bash
./scripts/check-env.sh
cargo run --locked -p openui-gtk-demo        # Workbench, offline
./scripts/test-all.sh                         # every suite (GTK ones under xvfb-run)
./scripts/fuzz.sh                             # full stream fuzz
./scripts/bench.sh                            # release benchmarks (BENCH_OUT=dir to keep runs apart)
./scripts/package.sh                          # dist/ tarballs + SHA256SUMS
./scripts/capture-demo.sh                     # re-record artifacts/demo/ (Xvfb + ffmpeg, no audio)
python3 -I scripts/evidence-manifest.py --check
```

### Artifact Locations

- Demo: `artifacts/demo/openui-gtk-demo.mp4` (1920x1080, no audio, committed),
  `artifacts/demo/openui-gtk-streaming.gif`, `artifacts/demo/frames/`, `artifacts/demo/markers.tsv`.
- Evidence: `artifacts/evidence-manifest.json`, `artifacts/test-results/*.json`,
  `artifacts/coverage.json`, `artifacts/benchmarks/`, `artifacts/screenshots/`.
- Packages (not committed): `dist/openui-gtk-0.1.0-src.tar.gz`,
  `dist/openui-gtk-0.1.0-linux-x86_64.tar.gz`, `dist/SHA256SUMS`, `dist/BUILD-INFO.json`.
- Submission texts: `submission/`.

### Next Actions

1. Merge `feat/release` into `main`; create the public GitHub repository and push.
2. Replace the TODO URLs in `README.md` and `submission/` (repo, video, post); if the repo name
   is not `yigitcankzl/openui-gtk`, re-run `REPO_URL=... ./scripts/capture-demo.sh` so the
   closing card shows the right URL.
3. Upload the video, post, submit (`submission/SUBMISSION_CHECKLIST.md`).
4. After the deadline: live model evaluation, ledger tests for the 14 built-ins, Orca session.

## M8 — coverage loop (`feat/m8`, from `main` 505aa62)

Local only: nothing pushed. T8.1 and T8.7 done; T8.2-T8.6 not started.

### Completed Work

- **Language built-ins (14)**: `scripts/gen-builtin-goldens.cjs` runs the pinned upstream
  evaluator in Node and writes 1,172 goldens (`tests/fixtures/local/builtins/`): empty, null,
  mixed types, NaN, negative zero, every `@Filter` operator, `@Sort` stability and mixed keys,
  nested `@Each`, seeded lists up to 1,567 items. 58 differed; vendor patch 0003
  (`crates/openui-gtk-lang/PATCHES.md`) fixes them (JS property access in field paths, V8 TimSort
  port, `Math.min/max/round` signed zero, sums from +0, integers above 2^53 as JSON integers,
  `@Each` with an empty name). 1,172 of 1,172 match; all 14 ledgered full.
- **Library functions**: a port of V8's date parser (`functions/v8_date.rs`) replaces the ISO +
  legacy subset; Infinity and NaN cross the function layer as marker strings with a per-process
  random token, so overflow and non-finite arguments behave as in JS; the goldens harness uses
  GLib's IANA America/New_York data. Goldens grew from 4,903 to 6,989 (non-finite argument sweep
  for all 59 functions, 1,199 date strings); 6,986 equal, 0 differ, 3 lone-surrogate cases
  skipped. 45 → 56 full; `Slice`, `Pad`, `Split` stay partial (UTF-16 surrogates).
- **Checkbox**: a decorative red `*` after the label when required in a Form; the check keeps
  the accessible Required state. Full.
- **Pressable**: CSS colors and pixel/length radius go through the same validated, generated
  CSS classes as Box (with readable ink); text that is not a color or length adds no class. Full.
- **Image**: a shimmer band while a host fetch is pending (still with animations off). Stays
  partial: web URLs load only through a host fetcher, by design.
- **Math**: KaTeX's symbol table generated from KaTeX 0.16.44 (`scripts/gen-katex-symbols.cjs`),
  plus `\overset`/`\underset`/`\stackrel`, `\overbrace`/`\underbrace`, `\xrightarrow` family,
  `\substack`, `\not`, `\cancel` family, phantoms and `\smash`, class commands, old font switches,
  `\mathfrak`, more accents, color macros, bra-ket; untrusted `\href`-style commands show only
  their red name, as KaTeX with `trust: false`. Typeset: 254 → 754 of the 925 commands KaTeX
  renders on its own (`tests/fixtures/local/katex/commands.json`, pinned in a unit test). Stays
  partial (not KaTeX).

### Actual Test Results

`CARGO_BUILD_JOBS=2 ./scripts/test-all.sh`: **exit 0, 39 steps, "all suites passed"**. Unit
132/0; doctests 5/0; function goldens 6,986 of 6,989 (3 skipped, 0 differ); built-in goldens
1,172/1,172; conformance L1 59/59, L2 runtime 12/12; differential 7,474 states, 0 new
mismatches; GTK under Xvfb 15 suites, 434 checks, 0 failed (forms 97, data 44, the rest
unchanged). `./scripts/fuzz.sh` exit 0: 10,153 runs, 93,212 renders, 0 failures.
`python3 -I scripts/evidence-manifest.py` regenerated; `--check` up to date.

### Specification Coverage

Components 52 = 48 full / 2 partial (`Math`, `Image`) / 2 missing (`YouTube`, `HtmlView`);
props 214 = 206 / 3 / 5; library functions 59 = 56 / 3; built-in functions 14/14; built-in
actions 5/5; reserved forms 3/3. Totals: 126 full, 5 partial, 2 missing (were 99 / 18 / 16).

### Open

- The demo video's closing card still shows "46 of 52 components full · 199 of 214 props full"
  (now 48 and 206); `submission/VIDEO_SCRIPT.md` describes the recorded video and was left as is.
- `artifacts/evidence-manifest.json` was regenerated in this worktree, which has no `dist/` (no
  release builds here), so the package checksums are no longer listed; re-run
  `scripts/package.sh` and the manifest after merging to restore them.
- Far-future local dates (after about year 3000) can differ by an hour from JS (GLib vs ICU DST).

## Export and use (`feat/export`, from `main` e031540)

Local only: nothing pushed. The 0.1.0 public API is unchanged (one additive function).

### Completed Work

- **SDK (additive):** `openui_gtk::program_tools(source) -> Vec<ProgramTool>` lists the
  `Query`/`Mutation` tools a program calls (kind, statements, argument keys with literal or
  `$state` samples, a query's literal defaults) by parsing with the pinned parser; never
  evaluates. Unit tests + doctest.
- **`crates/openui-gtk-run`** (new, in `default-members` and `dist/`): the `.oui` format
  (program text, optionally after `#` comment header lines `# openui-gtk program v1`, title,
  generated-by, source, date, tools; OpenUI Lang ignores them); the `openui-gtk-run FILE.oui`
  runner (public SDK only, own window, every discovered tool fails with `tool-not-provided`
  plus a banner; computed tool names show up through the SDK's `tool-not-registered`);
  `--export-app DIR`, `--desktop` (launcher in `$XDG_DATA_HOME/applications`, only on request),
  `--dump-tree`, `--screenshot`; the template-based Rust app generator (Cargo.toml with path
  dependency + documented git alternative + `[workspace]`, `src/main.rs` with the program as an
  escaped string literal and `--check`, `src/tools.rs` with one typed stub per tool returning a
  documented placeholder under `// TODO: connect your data`, destructive-looking mutations via
  `ToolOptions::destructive()` and a `GtkAlertDialog` confirm handler, README).
- **Workbench:** header bar **Export** menu (Save program (.oui)…, Export as Rust app…) with
  `GtkFileDialog` and a toast naming the path; disabled while nothing is rendered or a stream
  runs. Headless: `--replay ID|FILE --export-oui FILE --export-app DIR --dump-tree FILE`;
  `--export-screenshots DIR`.
- **Scripts/docs:** `test-all.sh` (+ `export-unit`, `runner_gtk`, `export_gtk`),
  `evidence-manifest.py` step list, `package.sh` (runner binary + sample `.oui`), INSTALL,
  README (section near the top + quickstart line), QUICKSTART §6, API, ARCHITECTURE,
  CHANGELOG (Unreleased), submission DESCRIPTION + TECHNICAL_HIGHLIGHTS.
- Screenshots (looked at): `artifacts/screenshots/export/01-export-menu-disabled.png`,
  `02-export-menu.png`, `03-export-saved-toast.png`, `04-runner-window.png`.

### Actual Test Results

`CARGO_BUILD_JOBS=2 ./scripts/test-all.sh`: **exit 0, 42 steps, "all suites passed"**.
New: `export-unit` 6 lib + 5 integration tests (tool discovery on all 9 recordings, `.oui`
round trips, string literals compiled with `rustc` and printed back byte for byte, generated
sources contain program text only inside literals); `runner_gtk` 9/0 (query/mutation to a
missing tool: diagnostic, banner, error shown in the screen, no crash; `--dump-tree`,
`--desktop` into a temp XDG dir, exit 2 on bad arguments); `export_gtk` 23/0 (Export disabled
with nothing rendered / while streaming / on the empty Live tab, enabled after a render; all 9
recordings exported to `.oui` byte-exact with header provenance, reopened by the runner binary,
render trees equal; the CLI; the triage app registers `close_issue` as destructive; inventory
restock, triage board and an adversarial program (quotes, backslashes, `"#`/`"###`, unicode,
keyword and non-identifier keys) generated, `cargo build --offline` into this target dir with
no warnings, `--check` (mapped window with the exact title, root widget the `OpenUiView`, root
`Col`, no error diagnostics, program byte count) and 3 s of a visible window found by
xdotool). GTK totals: 17 suites, 466 checks, 0 failed. All previous suites unchanged and green. `./scripts/package.sh` exit 0 (release build of 7 binaries incl. `openui-gtk-run`,
SHA256SUMS verified); the packaged runner opened `share/openui-gtk/examples/inventory-restock.oui`
under Xvfb with `--dump-tree` (exit 0, settled, 40 widgets). `python3 -I
scripts/evidence-manifest.py` regenerated, `--check` up to date.

### Open

- The round trip compares trees with **no host tools on either side** (queries on their
  declared defaults): the Workbench's own replay view has live tool data, so it cannot equal a
  tool-less runner. The `.oui` program text is checked byte-exact against the recording.
- Generated projects depend on this checkout by path; the git alternative is a placeholder
  until the repository is public. Building one elsewhere compiles GTK bindings from scratch.
- Tests build generated projects with the repository's `Cargo.lock` copied in (same versions,
  reuses the warm target); the exporter itself does not write a lockfile.
- Child processes in tests run without `DBUS_SESSION_BUS_ADDRESS`: under `dbus-run-session` a
  `GtkApplication` waited ~25 s for desktop portals that the headless session lacks.
- The runner is GTK-only (no libadwaita), so its look differs slightly from the Workbench.
- The demo video was not re-recorded and does not show the Export menu.


## MCP tool bridge: `openui-gtk-run --mcp` (`feat/mcp`, 2026-12-12)

- **What:** `openui-gtk-run screen.oui --mcp "inventory-mcp --db stock.sqlite"` serves the
  tools a `.oui` screen calls from any stdio MCP server, with no code. Repeatable `--mcp`,
  `--mcp-allow a,b`, `--mcp-env KEY`, `--mcp-timeout SECS`. Servers are started and listed
  before the window opens; a broken server, an unsupported protocol version or two servers
  offering the same referenced tool is a command-line error (exit 1).
- **Client** (`crates/openui-gtk-run/src/mcp.rs`, no GTK): hand-written stdio JSON-RPC 2.0
  (initialize/initialized, paginated tools/list, tools/call, ping answers, notifications
  counted, other server requests refused, `notifications/cancelled`, shutdown = close stdin,
  1.5 s, kill). Reader/writer/stderr threads, bounded write queue (64, `mcp-busy`), 8 MiB
  message cap (`mcp-payload-too-large` for the call it answers), malformed lines skipped,
  server exit fails every pending call. `rmcp` was not used (needs tokio and a large tree;
  D-024); one new direct dependency, `futures-channel` (already in the lock through glib).
- **Bridge** (`mcp_bridge.rs`): only referenced tools (`program_tools`), narrowed by
  `--mcp-allow`; `inputSchema` → `with_input_schema`; kinds from the call sites; per-call
  timeout; `destructiveHint: true` or a destructive-looking name on a tool not marked
  read-only → `ToolOptions::destructive()` + a `GtkAlertDialog` (Cancel default, closing
  denies). Results: `structuredContent`, else one JSON text, else the text; `isError` →
  `ToolError` `mcp-tool-error`. Answers reach the main loop through one-shot channels; calls
  the view abandons are cancelled on the server. Unknown tools keep the "not provided" banner.
  Cleared child environment (`HOME LOGNAME PATH SHELL TERM USER` + `--mcp-env` keys, values
  registered as secrets and redacted in stderr lines and diagnostics).
- **Runner:** `runner::build_with` (a provider registers first), an info line naming the
  server and served tools, `--dump-tree` summary gains `provided_tools`, `info`, `mcp`,
  `labels`. The "not provided" message now suggests `--mcp` too.
- **Demo server:** `inventory-mcp` (bin of `examples/inventory`): the seven inventory tools
  with input/output schemas and annotations (`discontinue_item` destructive), structured
  results; `inventory::call_tool` now holds the tool bodies shared with `register_tools`.
  Shipped by `package.sh` with `inventory-editor.oui`; dist command in `packaging/INSTALL.md`.
- **Generated Rust apps:** README paragraph only (pointing at `--mcp`); no MCP code in
  exported projects (it would depend on the unpublished runner crate).
- Docs: README "Export and use", QUICKSTART §6 step 4, API (runner crate table + binary),
  SECURITY "MCP servers" (host picks the server, never the model), DECISIONS D-024,
  CHANGELOG, INSTALL, submission DESCRIPTION + TECHNICAL_HIGHLIGHTS (one bullet each).
- Screenshots (looked at): `artifacts/screenshots/mcp/01-restock-light.png`,
  `02-restock-dark.png` (the restock board filled from the MCP server after a restock),
  `03-confirm-dialog.png`, `04-editor-after-confirm-light.png`.

### Actual Test Results

- `mcp-protocol` **28/0** (fake server = the test binary re-run with `--fake-mcp-server MODE`):
  handshake, two-page tools/list, result mapping, JSON-RPC and tool errors, out-of-order
  answers, malformed lines, server notifications and requests, timeout (+ server saw the
  cancel, late answer dropped), cancel(), environment allowlist + redaction, shutdown leaves
  no process, crash mid-call fails all pending calls, 2 MiB answer over a 1 MiB cap, failed
  starts (missing program, exit at start, silent server stopped, bad version, no tools), the
  bridge plan (referenced only, kinds, schema, destructive rules, `--mcp-allow`, collisions).
  Plus 3 `mcp` unit tests (command splitting, result mapping, limited lines) in `export-unit`.
- `mcp_gtk` **18/0** (Xvfb, real `inventory-mcp` over a temp DB): the inventory-restock
  recording exported to `.oui`, all 12 `list_items` rows and the summary badge from the
  server; restock through the native Select + Restock button: DB +25 and one movement
  (separate connection before/after), screen shows the answer and the refreshed summary;
  editor: `discontinue_item` dialog names tool and server, closing it denies (DB unchanged),
  "Run" approves (DB changed, screen says so); unknown `supplier_lookup` keeps the banner;
  binary `--dump-tree --mcp` (real rows, no diagnostics, no server process left), `--mcp-allow`,
  collision exit 1, start/argument errors.
- `CARGO_BUILD_JOBS=2 ./scripts/test-all.sh`: **exit 0, 44 steps, "all suites passed"**; GTK
  totals 18 suites, 484 checks, 0 failed (evidence manifest headline now also counts the
  runner, export and MCP GTK suites). Two earlier full runs failed and were fixed or explained:
  (1) `gtk_walkthrough` once typed "日本" as "€€" through xdotool under load (SDK untouched;
  the suite alone passed 12/0 right after); (2) `mcp_gtk` crashed with SIGSEGV at exit after
  all checks passed: the test held the alert dialog's window past its parent's destruction
  (GTK 4.14 `gtk_window_set_transient_for` on dispose); fixed in the test, 5/5 clean runs
  under gdb, then the full run above.
- `CARGO_BUILD_JOBS=2 ./scripts/package.sh` exit 0 (release build of 8 binaries incl.
  `inventory-mcp`, SHA256SUMS verified). From the unpacked package, under Xvfb with
  `--dump-tree`: `./bin/openui-gtk-run share/openui-gtk/examples/inventory-restock.oui --mcp
  "./bin/inventory-mcp --db /tmp/openui-inventory-mcp.sqlite"` settled with
  `list_items, restock_item, stock_summary` served, real rows, 0 diagnostics; the same with
  `inventory-editor.oui` served 5 tools, 0 diagnostics; no server process left afterwards.
- `python3 -I scripts/evidence-manifest.py` regenerated; `--check` up to date.

### Open

- Only the stdio transport and tools; no resources, prompts, sampling, elicitation,
  Streamable HTTP or OAuth. Server-to-client requests other than `ping` are refused.
- The SDK's schema subset is looser than full JSON Schema (`$ref`, `oneOf`, `pattern`, ...
  are ignored); the server still validates its own input.
- Annotations are hints: a server that marks a destructive tool read-only with a harmless
  name is trusted (the server is host-chosen code).
- Connection happens before the window opens (blocking, 10 s per server); a slow server
  delays the window. No reconnect after a server exits (calls fail with `mcp-server-exited`).
- No `--mcp` in `--desktop` launchers or generated Rust apps.

## Demo video: Export and use scene (`feat/video2`, 2026-12-12, from `main` 0aa20ac)

- **Video:** `artifacts/demo/openui-gtk-demo.mp4` is now **87.1 s** (was 78.1 s), 1920x1080,
  no audio, recorded from the packaged release build (`dist/`, built from c7f3511). New last scene before the closing card (1:01.5-1:18, 16.6 s):
  the restock board replays at 4× in dark theme; the pointer opens the real **Export** menu,
  clicks **Save program (.oui)…** and **Save** in GTK's file dialog (toast "Saved …"); a command
  card `openui-gtk-run inventory-restock.oui --mcp "inventory-mcp --db demo.db"`; the shipped
  `openui-gtk-run` binary opens in its own process and window with rows from the shipped
  `inventory-mcp` server on the same scratch database; one restock clicked there with real
  X11 events ("Restocked Utility knife: 0 → 25 units", `tour.log`: DB `TOO-101` 0 -> 25);
  caption "Exported screen + any MCP server = a native app with real data".
- **How:** `crates/openui-gtk-demo/src/tour.rs` (`export_and_run`; `OPENUI_TOUR_FROM=export`
  runs only that scene for iteration), `scripts/tour-atspi.py` (finds the runner's widgets over
  AT-SPI, since they live in another process), `scripts/capture-demo.sh` (optional 4th marker
  column → command card; tour runs in the scratch folder with `GDK_DEBUG=no-portals` and a
  scratch `XDG_CONFIG_HOME`, so GTK's own dialog shows no personal bookmarks; title card 4.0 s).
  No window manager/compositor on the capture display: the tour places the runner window
  itself and drops the Export popover's shadow (it rendered as a black frame).
- **Trimmed** (no message dropped): done 3.2→2.5 s, effects page 4.2→3.4, same-db 3.6→3.1,
  theme 5.1→4.2, resize 3.8→3.3, Tab 7×0.45→7×0.4, inspector 3×1.7→3×1.2, metrics 4.0→2.7,
  title 4.5→4.0. Streaming scene unchanged, so the README GIF was kept.
- **Closing card** (`evidence-manifest.py --card`) gains a line: "GTK suites 18 suites, real
  widgets under Xvfb · 484 checks · 0 failed"; it shows 48 of 52 components and 206 of 214
  props full. 9 lines, readable at 1080p (checked).
- **Review frames** (20, all looked at): `artifacts/demo/frames/00-title` … `18-mcp-claim`,
  `99-closing`, plus extra frames of the open Export menu, the file dialog and the toast.

### Actual Test Results

- `cargo fmt --all --check` and `cargo clippy -p openui-gtk-demo --all-targets --all-features
  --locked -D warnings`: clean.
- `CARGO_BUILD_JOBS=2 ./scripts/package.sh`: exit 0, SHA256SUMS verified; target/release
  removed afterwards.
- `./scripts/capture-demo.sh`: exit 0, 87.1 s (one earlier run under load average ~15 came out
  at 95.7 s and was discarded).
- `CARGO_BUILD_JOBS=2 ./scripts/test-all.sh`: **not completed.** Run 1 passed 26 steps, then
  `gtk-walkthrough` failed 11/1 on "Unicode text typed through the input method" under load
  average ~15 (the known xdotool Unicode flake under load; no SDK code changed on this branch).
  Run 2 was stopped at `gtk-go-gate` when the session was asked to wrap up. Partial result
  files were reverted; `artifacts/evidence-manifest.json` was **not** regenerated here (to be
  refreshed on `main`; its media hashes still describe the old video).

### Open

- Evidence manifest refresh and a full test-all on `main` after the merge.
- The runner window has no title bar on the capture display (no window manager).

## Hero screens and chart polish (`feat/hero`, 2026-12-12, from `main` 92ec2bd)

- **Charts** (`widgets/data/chart.rs`, `chart_math.rs`; Cairo, spec props only): rounded-top
  gradient bars with value labels (outside, inside or hidden, never colliding; one unit per
  chart), monotone cubic line/area curves (Steffen; no overshoot) with gradient fills, donut
  with canvas gaps and a big center total ("14.5M", "2,797"), dashed grid, right-aligned ticks,
  x labels kept inside, hover guide and band highlight, legend chips with values, a shadowed
  hover card. Motion: grow-in on first data, eased update when the shape is unchanged, none
  when `gtk-enable-animations` is off; tests turn it off or fast-forward
  (`testing::chart_finish_motion`). Colors through `theme::palette_of`, read at draw time.
  The data-table alternative is unchanged.
- **Sales host** (`examples/sales`): SQLite store with 104 weeks of synthetic sales (5
  categories, 4 regions) and a service-health set (8 services, 24 h latency, 7 alerts, event
  log). Programs **Sales dashboard** (KPI row, weekly revenue vs last year, top products, region
  donut; 13/26/52-week SegmentedControl) and **Incident board** (status grid, p95 line chart,
  alert list; **Acknowledge** = Mutation that updates the alert and appends an event in one
  transaction, then re-runs the queries). `sales-mcp` serves the 7 tools over MCP stdio
  (`openui-gtk-run ops-board.oui --mcp "sales-mcp --db FILE"` checked: settled, 4 tools, no
  diagnostics).
- **Inventory hero dashboard**: KPI row (2,697 units, $135,997, 15 to restock, largest
  category), chart and table side by side; query id `summary` and statement `chart` kept for the
  tour and Workbench shots.
- **Workbench**: sales tools registered (store at `<db>-sales.sqlite`, reset with the others),
  two new authored recordings (11 total, regenerated byte for byte).
  `openui-gtk-demo --hero-screenshots DIR [--hero-width W]` (default 1014 px, the Workbench's
  center panel at 1920x1080).
- **Screenshots** (`artifacts/screenshots/hero/`, all looked at, light and dark): the three
  screens cropped to content, the Workbench replaying each at 1920x1080, and
  `contact-sheet.png` (`scripts/hero-contact-sheet.py`, Pillow). Iterations fixed: donut
  tooltip from the Xvfb pointer, "14M" center label, one legend chip per line, truncated table
  names, blank bands under short tables, unequal bottom-row card heights, clipped last x label.
  `artifacts/screenshots/workbench/` regenerated (animations off).

### Actual Test Results

- `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2 ./scripts/test-all.sh`:
  **exit 0** on the first run (47 steps; 19 GTK suites, 504 checks, 0 failed; gtk_walkthrough
  12/0, no flake).
- New: `sales_gtk` 16/0 (KPIs, table and donut leader equal the DB; range re-query; Acknowledge
  before/after + event row, conflict on repeat, reopened store keeps it; `sales-mcp`
  initialize, tools/list 7, read, acknowledge writes, clean exit), `sales-db` (lib 2 + 6),
  chart unit tests (monotone no-overshoot, label placement, motion settle, center totals).
- Updated: `gtk_data_widgets` 48/0 (motion checks), `inventory_db` 6/0, `export_unit` and
  `export_gtk` (11 recordings round-trip), `workbench_gtk` 20/0 (byte-exact regeneration
  includes the new recordings).

### Open

- `submission/VIDEO_SCRIPT.md` and the demo video still show the earlier closing card (18
  suites, 484 checks); the video was not re-recorded.
- `scripts/package.sh` was updated (sales, sales-mcp, three more `.oui` samples) but not run
  (no release builds on this branch).

## Design system and native motion (`feat/motion`, 2026-12-12, from `main` 92ec2bd, merged `main` f8906ed)

- **Identity** (`theme.rs`, `docs/DESIGN.md`): warm stone neutrals (canvas `#f6f5f2` / dark
  `#151412`, cards `#ffffff` / `#1f1d1a`, ink `#1b1a17` / `#f2f0ec`) with one **iris** accent
  (`#5b3fd6` light, `#8d78f7` ring + `#6d52e6` fill dark, `#3a1fa6` / `#cbbfff` high contrast).
  New tokens: accent fill/hover/text-on-fill/soft tint, raised surface, field and field border,
  success/danger fills, layered card and raised shadows; tinted badge fills with a hairline
  ring. Chart series harmonized (`#6e56e8 #0c8f7c #c06a12 #d9467a #2a7fcf #8a9a1e`, each ≥ 3:1
  on light and dark cards), exported through `theme::CHART` / `palette_of` for drawings.
- **Type and rhythm**: Title scale 12 → 36 pt with weights 700–800 and tight tracking; big
  titles directly in cards graduated (15.5–22 pt) and 3xl anywhere in a card 30 pt (KPI
  numbers fit a quarter-width card); tabular figures on titles, text, captions,
  badges, table cells and readouts; card radius 16 px with two-layer soft shadows; card padding
  24 px (18 nested; was 20 / 16); fields with a 2 px accent ring + halo; segmented control as a
  recessed track with a raised selected segment; accent-filled pills, tinted radio cards and
  pressables, accent checks and sliders, restyled tables, quotes, code and list markers.
- **Motion** (`motion.rs`): one tick callback per view while something moves. Enter (fade +
  10 px rise + 0.97 scale, damped spring, 320 ms; siblings of one render staggered 35 ms),
  count-up of numeric Title/Text/Badge text (650 ms, exact final text, never while streaming,
  not for ids/dates/times/versions), FLIP slide when a layout's child list changes (380 ms
  spring), press feedback (CSS scale 0.96–0.98 scoped to `.openui-motion`). No exit animation
  (disposed widgets are never kept). Off with `with_motion(false)`, `set_default_motion(false)`,
  `OPENUI_GTK_MOTION=0`, or `gtk-enable-animations=false` (followed live); hidden views render
  without motion. `finish_motion()` fast-forwards; counters `animations` / `animations_started`.
  The driver is a GTK tick callback rather than `Adw.*Animation` so GTK-only and libadwaita
  hosts behave the same and every animation is counted (DESIGN.md).
- **Workbench chrome**: libadwaita named colors mapped to the same tokens in light and dark;
  surface frame 20 px radius with a soft shadow. The Metrics tab icon is now
  `power-profile-performance-symbolic` (`speedometer-symbolic` is not in Adwaita).
- **Merge of `main` f8906ed** (chart upgrade + hero screens): the charts read the iris tokens
  through `theme::palette_of`/`theme::CHART` with no chart code changes; `sales_gtk` and
  `--hero-screenshots` run with motion off. Hero shots re-taken and looked at
  (`hero/`, 12 PNGs + `contact-sheet.png`): fixed "Fastene-rs" wrapping in the stock KPI card
  (3xl in a card 30 pt) and a selected segment that was nearly invisible in dark (raised
  `#4a463f`, was `#36332e`).
- **Screenshots** re-taken and looked at: `gallery/` (40), `workbench/` (14), `export/` (4),
  `hero/` (13), `forms/` (gallery light/dark), `data/`; `design/before-after.png` (10 screens, `main` f8906ed vs this
  branch) and `design/motion-filmstrip.png` (8 real frames from `gtk_motion`). Fixed while
  looking: a per-view glow that smudged galleries with many small views, the date picker and
  dropdown not sharing the field look, clipped forms gallery, big KPI titles capped at 16 pt
  inside cards, `none` inside composed HC shadows (a GTK parse error).
- **Tests**: new `gtk_motion` suite (22 checks); `theme.rs` contrast unit tests (text, fills,
  badge tints, rings, chart series per scheme; token parse; motion rules scoped); `motion.rs`
  unit tests (number tweening, formats, non-numbers, curves). Every other GTK suite calls
  `set_default_motion(false)` at start-up. `gtk_layout` now expects 24/18 px card padding (the
  only changed expectation); `gtk_a11y` unchanged and passing (AA everywhere, AAA for high
  contrast body text on rendered pixels).

### Actual Test Results

- `CARGO_BUILD_JOBS=2 nice -n 10 ./scripts/test-all.sh` after merging `main` f8906ed:
  **exit 0**, "all suites passed" (48 steps; gtk_walkthrough 12/0, no flake). The run before the
  merge was also exit 0 (46 steps).
- GTK suites from `artifacts/test-results/`: `gtk_motion` 22/0, `gtk_a11y` 29/0, `gtk_layout`
  47/0, `gtk_data_widgets` 48/0, `gtk_forms` 97/0, `gtk_forms_gallery` 3/0, `gtk_stream` 51/0,
  `gtk_security` 27/0, `gtk_go_gate` 22/0, `workbench_gtk` 20/0, `sales_gtk` 16/0,
  `triage_gtk` 31/0, `system_gtk` 19/0, `export_gtk` 23/0, `mcp_gtk` 18/0, `inventory_gtk`
  12/0, `runner_gtk` 9/0, custom component 6/0 (512 checks, 0 failed).
- `cargo test -p openui-gtk --lib` 135/0 (theme contrast and motion unit tests included);
  `cargo clippy --workspace --all-targets -D warnings` clean; `cargo fmt --check` clean.
- Flake seen once while iterating (not in the full runs): `gtk_data_widgets` SVG height check
  43/1 under load average ~12 from parallel renders; 44/0 on each rerun.

### Open

- Exit animations are not implemented (by design: a disposed widget is never kept or reused).
- Enter rise/scale and slides only apply inside the SDK's own layout (`OpenUiLayout`); widgets
  in host `GtkBox`es, table cells and the view root only fade.
- Count-up announces intermediate values to AT-SPI as label text changes (up to ~40 updates
  per count); not measured with Orca.
- `bench.sh` was not re-run with motion on; `gtk_motion` checks motion causes no render pass.
- Chart paint keeps its own gradient/area recipe; in light the area fill under the iris line
  fades to a cool grey-blue (reads fine, not tuned here: chart paint code is out of scope).

## KPI rows that fit (`fix/kpi-fit`, 2026-12-12, from `main` 862cfc8)

- **Symptom** (tester, Workbench maximized at 1920x1080, Recordings tab, "Sales: Sales
  dashboard"): delta badges cut to `+19.…`, `$14.48M` on two lines, "vs last year" under the
  badge in three of four cards. Reproduced in-process at the Workbench's 1920x1080 center width
  (952 px view with the inspector open) with fonts at x1.25 (`gtk-xft-dpi`, the desktop's
  large-text setting); at x1.0 the row only just fit (cards ~226 px for ~180 px of content).
- **Root cause** (SDK): `Grid` with `minChildWidth` chose its column count from
  `minChildWidth` alone, and the cells reported minimum widths far below their content: the
  `Badge` label always ellipsized (minimum = "…"), and `Title` wrapped with `WORD_CHAR`
  (minimum = one character). Squeezed cards therefore ellipsized badges and broke numbers
  instead of reflowing. At some widths four cards also went 3 + 1.
- **SDK fix**: `Badge` text up to 24 characters never ellipsizes (longer text ellipsizes at no
  fewer than 24 characters); `Title` wraps at word boundaries only (minimum = longest word);
  `Grid` keeps each column at least as wide as the widest cell's minimum width and balances
  wrapped rows (`count.div_ceil(rows)`: four cells go 4, 2 or 1 per row). Fixed-column grids
  are unchanged.
- **Programs and hosts**: `dollars_short` `$14.5M` (was `$14.48M`), inventory `value_short`
  `$136K` (was `$135,997`); the sales KPI comparison moved into the delta badge
  (`+19.5% vs last year`, one element, so every card behaves the same); sales products/region
  grid at `minChildWidth` 480 (the product table clipped names beside the inspector); ops
  uptime caption "Across all services". `sales-dashboard.json` and `ops-board.json` re-authored
  with `--author-recordings` (a second run is byte-identical).
- **Screenshots**: `--hero-screenshots` now also writes `workbench-inspector-*` (1920x1080,
  inspector shown, the tester's layout) and `workbench-1480-*` (1480x920), and takes
  `--hero-font-scale S`. Looked at all 24 PNGs at x1.0 and the Workbench sets at x1.25, light
  and dark, plus `contact-sheet.png`.

### Actual Test Results

- `CARGO_BUILD_JOBS=2 ./scripts/test-all.sh`: **exit 0**, "all suites passed" (48 steps).
- New checks: `gtk_layout` "KPI cards under a x1.25 font" (fails on `main`: `$14.48M` broken,
  four badges ellipsized at 960 px, 3 + 1 at 760 px; passes with the fix), `sales_gtk` sales
  and ops KPI sweeps and `inventory_gtk` dashboard sweep (every label under `kpis` neither
  ellipsized nor wrapped at 640-1280 px, font x1 and x1.25; the sales sweep failed with 59
  broken labels before the fix), `layout_widget` unit test for the column rule.
- GTK suites: `gtk_layout` 48/0, `sales_gtk` 18/0, `inventory_gtk` 13/0, `workbench_gtk`
  20/0, `export_gtk` 23/0, `gtk_data_widgets` 48/0, `gtk_a11y` 29/0, `gtk_motion` 22/0,
  `gtk_forms` 97/0, `gtk_stream` 51/0, `triage_gtk` 31/0, `mcp_gtk` 18/0 and the rest 0 failed;
  `cargo test -p openui-gtk --lib` 146/0; clippy `-D warnings` and `fmt --check` clean.

### Open

- The stock dashboard now stacks its chart and table cards at 1014 px and below: the table
  card's segmented filter needs ~500 px and the column is 499 px (before, it overflowed the
  card padding by a few px). Its KPI row goes 2 x 2 beside the inspector ("Fasteners" at 30 pt
  needs more than a quarter).
- At x1.25 the sales product table still clips product names beside the inspector (a
  `GtkColumnView` cell sizing limit, outside the KPI row).


## Story video (`feat/story-video`, 2026-12-12, from `main` 6eb97d7)

- **Output:** `artifacts/demo/openui-gtk-story.mp4` (14 MB, CRF 21; the CRF 16 upload master
  `openui-gtk-story-master.mp4`, 22 MB, is gitignored), 52.5 s, 1920x1080, 30 fps, H.264
  + AAC 192k, voice-over and music, -16.1 LUFS integrated, peak -1.2 dBFS. Review
  frames every 2 s in `artifacts/demo/story-frames/`. Shot list and what is sped up or cut:
  `submission/VIDEO_SCRIPT.md` ("Story video").
- **Capture** (`scripts/capture-story.sh`, `openui-gtk-demo --story EVENTS`, `story.rs`): the
  Workbench at 1900x1000 logical px with `GDK_SCALE=2` on a private 3800x2048 Xvfb, motion on,
  recorded with x11grab at 30 fps CRF 14 (60 fps at this size is not feasible inside the
  200% CPU quota: a 3200x1920 test encoded at 39 fps; the takes dropped 37 of about 2400 frames).
  Beats: the Sales dashboard replay at 1x with the inspector; the incident board at 4x, a real
  eased scroll, the pointer gliding on an eased path (one `xdotool mousemove` per frame) and a
  real press on Acknowledge (5 → 4 open alerts); light → dark; the window narrowed 1900 → 1400
  (grids 4 → 2 columns; the header rows set the minimum width, so 1 column is not reachable);
  then the real `openui-gtk-run sales-dashboard.oui --mcp "sales-mcp --db demo.db"` window.
  Each scene writes a JSON event with crop rectangles (`Studio::regions()`).
- **Composition** (`video/`, Remotion 4.0.549, Inter + JetBrains Mono): iris palette (canvas
  #f6f5f2, ink #1b1a17, accent #5b3fd6; dark #151412 / ring #8d78f7), cropped floating cards
  with layered shadows and a slow push-in over a drifting grid, words resolving from blur,
  cross-blurs, a command pill, a logo card. Corner label "Replay of an authored OpenUI Lang
  program". No captions, no mascot. `video/prep.py` cuts the per-beat clips, `video/mix.py` mixes.
- **Voice:** openai.fm refused with "Download limit reached" (10 downloads per week), so the
  lines are spoken by Kokoro-82M locally (voice af_heart, Apache-2.0), committed as
  `video/vo/*.flac`; checked by transcribing with faster-whisper small.en (all lines read back
  as written). Each line -22 LUFS; music bed -28 LUFS, ducked about 8-13 dB under the voice.
- **Music:** "Optomistic Day" by Pro Sensory, CC0 (OpenGameArt), `video/MUSIC.md`.
- **Live beat:** the browser clip of openui-gtk.yigitcankzl.dev recorded by another session
  (`artifacts/demo/live-clip.mp4`, 0.4 MB).
- **Checks:** `cargo fmt --check` and `cargo clippy -p openui-gtk-demo --all-targets -D warnings`
  clean; `workbench_gtk` 20/20 and `export_gtk` 23/23 pass (re-run on this branch). No SDK code changed. The full `test-all.sh` was not re-run.

## judge-fixes (branch `judge-fixes`, not merged, not pushed)

Decisions and the crates.io steps are in [`NOTES.md`](NOTES.md).

- **Default library:** OpenUI's default library (`@openuidev/react-ui` 0.20.3, vendored in
  `specs/openui-default/`) renders with native GTK4/libadwaita widgets.
  - All **82/82** components render: **68 full, 14 partial**. The table in
    [`docs/DEFAULT-LIBRARY.md`](docs/DEFAULT-LIBRARY.md) gives component → widget and the
    reason for each partial.
  - Use it with `Library::openui_default()`. A spec with exactly these 82 names is detected
    automatically.
- **Workbench:** the Live tab has a library picker, and the system prompt follows the picked
  library. Replay switches the studio to each recording's library. Export is disabled on the
  default library, because exports are Intelligent UI only.
- **Streaming placeholders:** with `ViewOptions::with_placeholders` (on in the Workbench), a
  list reference that is not resolved yet renders a sized shimmer (`OpenUiPending`).
  - Vendor patch 0004 handles the runtime part.
  - Keys come from the parent, so focus and input state survive re-parses. The test checks
    this.
- **Live model:** `scripts/record-live.sh` sources `application/.env` and maps the variable
  names. The key and endpoint are never printed or stored.
  - Four answers from `qwen3-next-80b-instruct` were recorded to `recordings/live/`, two per
    library. All four streamed to Done.
  - Diagnostics per answer:

    | Answer | Library | Diagnostics |
    | --- | --- | ---: |
    | Lisbon trip | Intelligent UI | 1 |
    | Cooking sign-up | Intelligent UI | 7 |
    | Laptops | default | 1 |
    | Coffee KPIs | default | 0 |

  - The answers are kept as the model wrote them. Details are in `docs/EVALS.md` §4.
- **Install route:** the README has a "Use it in your project" section with
  `cargo add --git …` and an embed example. The same example is a doctest.
  - It was also checked as a real git dependency: a throwaway crate built and ran it from
    `file://…?branch=judge-fixes`.
  - Not published to crates.io.
- **Other fixes:**
  - Line-chart x labels now sit under their points. This was a clamp bug, and it changes the
    chart screenshots.
  - Required `Chips` and `OptionCards` now take part in form validation.
- **Tests:**
  - New `gtk_default_library` suite under Xvfb: 59/59. It renders all 82 components, runs the
    6 upstream examples, checks placeholders and focus, and checks the full/partial counts
    against the table.
  - `workbench_gtk` has 23/23 (3 new checks).
  - Default-library prompt goldens are added.
  - Unit tests and clippy (`-D warnings`) are clean.
  - The full `scripts/test-all.sh` is green. The first run stopped at clean-host on a full
    disk; after freeing `target/`, the remaining steps passed: clean-host, rustdoc, secret
    scan, license audit and sanitize.
  - CI runs the new suite in the GTK matrix.
- **Screenshots:** `docs/shots/default/` holds `content.png`, `charts.png`,
  `form-validation.png`, `kpi-cards.png`, `tabs.png` and `editable-table.png`.
- **Release:** `dist/openui-gtk-0.1.0-linux-x86_64.tar.gz`, sha256 `86ff3a3e95535c7782861c0cab5e8d876da928afd2a95ff489812011c3d75c4c` (built from 31ebbcc; the old deployed one was `020648a5…a0e`). It includes
  `share/openui-gtk/recordings/live/`.
- **Left for the parent session:**
  1. Copy the tarball to `openui-gtk-demo/`.
  2. Set `ARG OPENUI_PKG=openui-gtk-0.1.0-linux-x86_64.tar.gz`. The name is the same, so this
     is likely unchanged.
  3. Run `sha256sum openui-gtk-0.1.0-linux-x86_64.tar.gz > openui-gtk.sha256`.
  4. Run `docker compose build && docker compose up -d` on the server.
  5. After approval, merge `judge-fixes` into `main` and push.

## renderer-v2 (0.2.0, branch `renderer-v2`, not merged, not pushed)

From `main` 906d278. Decisions in [`NOTES.md`](NOTES.md), release notes in
[`docs/RELEASE-0.2.0.md`](docs/RELEASE-0.2.0.md). Nothing was pushed, published or deployed.

| Item | State | Evidence |
| --- | --- | --- |
| Placeholders on by default (`ViewOptions::default()`, runtime adapter) | done | `gtk_default_library`, `gtk_proof`, `artifacts/screenshots/placeholders/` (restock board and 4 live recordings, mid-stream and end; the 2 Intelligent UI answers are inline and show none) |
| `openui-gtk-lang` 0.2.0 crate (wenod's MIT fork, attribution kept) + crates.io metadata | done; `cargo publish --workspace --dry-run --locked` passes for both, in order | see "Publish" below |
| README install line `cargo add openui-gtk` (git fallback kept) | done | README |
| AppImage of the Workbench (linuxdeploy + GTK plugin, user-local tools) | see "Package" below | `scripts/appimage.sh` |
| macOS CI job (Homebrew gtk4 + libadwaita; build, unit, goldens, conformance, differentials) | **written, untested until pushed** | `.github/workflows/ci.yml` job `macos` |
| Windows | not supported; MSYS2 never tried | `docs/LIMITATIONS.md` |
| Every-prefix differential | **112,256 states**, 112,184 equal, 72 known (2 entries), **0 new** (was 7,474) | `differential-prefixes.json` |
| Frame cost 200 / 900 / 2,000 statements | 900: p50 11-29 ms, p95 64-75 ms (charts p95 115 ms) | `artifacts/benchmarks/frame-cost.{json,md}`, docs/BENCH.md |
| AT-SPI names and roles | **59/59** focusable controls named, 18/18 images and charts; fixed 7 unnamed control kinds | `gtk-proof.json` |
| Typing survives a one-character stream (real X11 keys) | pass: same widget, text, caret 12, focus, 54 re-renders | `gtk-proof.json`, `artifacts/screenshots/proof/typing-mid-stream.png` |
| Live model on the hosted demo | files ready, **off by default**, server untouched | `packaging/demo-live/` (gate: 6 tests; Workbench: 4 checks) |
| README first screen | GIF, one-line install, 5 proof numbers; long version in docs/OVERVIEW.md | README |

**Tests (2026-12-14):** `./scripts/test-all.sh` exit 0 (each step through the shared job
slots): fmt, clippy `-D warnings`, builds, unit (153), doc tests, goldens, conformance,
differential, every-prefix differential, demo gate, **22 GTK suites with 606 checks, 0
failures**, clean-host, rustdoc, secret scan, license audit. The frame-cost bench ran
separately (`scripts/frame-cost.sh`).

**Package (local, `dist/`, not uploaded; built from 626a723):**

| File | Size | sha256 |
| --- | ---: | --- |
| `openui-gtk-0.2.0-x86_64.AppImage` | 43.1 MB | `14c3302bb1d627e702cde233b01952dd70a259792df665b9718b6b24f6b71409` |
| `openui-gtk-0.2.0-linux-x86_64.tar.gz` | 31.4 MB | `149d741c72b7d1b153d923d4ee8368649077dd783ccf5acc6985b9c6a3533167` |
| `openui-gtk-0.2.0-src.tar.gz` | 56.5 MB | `b8d178bbd349b393a812caa69db4bb6fcbf1d3493e8120b9ac30323df6885094` |

The AppImage started under Xvfb with only `HOME` and `PATH` set (`scripts/appimage-smoke.sh`):
the Workbench screenshot run exited 0 and a plain start stayed up. The model key is in none of
the three files (grep of the unpacked tarballs and the extracted AppImage).

**Publish dry run:** `cargo publish --workspace --dry-run --locked` packaged
`openui-gtk-lang` (34 files) and `openui-gtk` (94 files), verify-built both and stopped before
upload. Both names are free on crates.io (sparse index 404, 2026-12-14).
