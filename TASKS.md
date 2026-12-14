# Tasks

Every item of `OPENUI_GTK_OVERNIGHT_PLAN_TR.md` as a numbered task. Status: `pending`,
`in_progress`, `passed`, `partial`, `blocked`. A task is `passed` only with a test or artifact
named in the evidence column. Milestones follow plan section 10; details follow section 12.

## M0 — runtime spike, pinned spec, workspace (Phase 0)

| # | Task | Status | Evidence / note |
| --- | --- | --- | --- |
| T0.1 | Verify repo root, plan file in root, environment (git, toolchain, disk, RAM, CPU, GTK, Xvfb, D-Bus, ffmpeg) | passed | `scripts/check-env.sh --record` → `artifacts/environment.json` |
| T0.2 | Create STATUS.md, TASKS.md, docs/DECISIONS.md, artifacts/, scripts/ | passed | this file |
| T0.3 | Check competition rules, integrations list and existing GTK renderers; record date | passed | DECISIONS D-001 (research pass 2026-12-11) |
| T0.4 | Pin upstream spec, fixtures, Intelligent UI LibrarySpec and reference renderer version (hash, license, date) | passed | `UPSTREAM.md`, `specs/`, `tests/fixtures/upstream/` |
| T0.5 | Generate coverage.json from the pinned spec (real counts, not 50/59) | passed | `artifacts/coverage.json`: 52 components, 214 props, 59 library functions, 0 library actions, 14 built-in functions, 5 built-in actions, 3 reserved forms; all `missing` |
| T0.6 | Evaluate openui-lang 0.1.1 and alternatives (license, deps, Stream/Runtime/merge/deliver/Effect, builtins, state/effects, identity/provenance) | passed | DECISIONS D-003 |
| T0.7 | Run the pinned fixtures against the port with our own runner | passed | unpatched 57/59 L1, 12/12 L2; patched 59/59, 12/12 (`artifacts/evaluation/`, `artifacts/test-results/`) |
| T0.8 | Decide reuse vs vendor/fork; pin version and lockfile; keep attribution and patch notes | passed | `crates/openui-gtk-lang/PATCHES.md`, `Cargo.lock` |
| T0.9 | rust-toolchain.toml (stable) and MSRV in Cargo metadata | partial | MSRV 1.92 declared; not yet built with 1.92 itself (only 1.100.1) |
| T0.10 | Record `pkg-config --modversion gtk4 libadwaita-1`; build GTK-only and `adwaita` separately | passed | GTK 4.14.5 / libadwaita 1.5.0; `test-all.sh` steps build-gtk-only, build-adwaita |
| T0.11 | `scripts/check-env.sh`, install instructions (incl. no-sudo extraction), headless test wrapper | passed | `scripts/check-env.sh`, `scripts/env.sh`, `scripts/test-all.sh` |
| T0.12 | Record upstream fixture hashes; local regressions in a separate dir | passed | `tests/fixtures/upstream/SHA256SUMS`, `specs/SHA256SUMS`, test `fixture_hashes`; `tests/fixtures/local/` reserved |
| T0.13 | List LibrarySpec root, $defs, functions, actions, properties, required, default, binding, enum, slot programmatically | passed | `spec-inventory` bin; `--check` in test-all |
| T0.14 | Runtime adapter proofs: batch/streaming parse, incomplete node, patch merge, state defaults, Set, Reset, Run, tool delivery, unknown component, error diagnostic | passed | `runtime_adapter` unit tests (10), conformance, GO gate |
| T0.15 | Check port gaps in source; identity from statement/occurrence path, never text hash | passed | DECISIONS D-003/D-004; unit tests `statement_identity_*`, `shared_reference_*`, `same_text_*` |
| T0.16 | Deterministic prompt/signature generator from the pinned spec (or licensed upstream generator); CI diff on change | passed | `openui_gtk::prompt` (Rust port of lang-core 1.3.0 `generateSystemPrompt`); 30 byte-exact goldens in `tests/fixtures/local/prompts/`, test `prompt_golden` in test-all |
| T0.17 | OpenUiView lifecycle smoke: create, mount, stream, interact, finish, patch, reset, destroy; two views isolated | passed | GO gate checks 1-8 + destroy |
| T0.18 | Vertical slice: stream Card/Text/Input/Button; real input → state; host Query + Mutation; later sibling chunk keeps text, caret, focus | passed | GO gate (22/22 under Xvfb), `artifacts/screenshots/m0-go-gate.png` |
| T0.19 | Freeze public SDK API and registry contract | passed | `docs/API.md`, `crates/openui-gtk/src/{view,registry,effects,node}.rs` |
| T0.20 | Workspace per plan section 2 (crates, examples/hello, specs, tests/fixtures, docs) | partial | M0 crates, `examples/{hello,inventory,system,custom-component}` and `recordings/` in place; `benches/`, `.github/`, `packaging/` belong to later milestones |
| T0.21 | GO gate: build, native window, streaming, state, callback, identity smoke | passed | `scripts/test-all.sh` all steps ok |

## M1 — SDK, layout, registry, text, theme (Phase 1)

| # | Task | Status |
| --- | --- | --- |
| T1.1 | Normalized nodes: type, stable identity, typed props, slots, bindings, action plans; documented positional fallback | partial (M0 node model; typed props pending) |
| T1.2 | Registry: typed factories with create/update/mount_children/dispose, accessibility, optional measure; custom component example (`StatusPill`/`ResourceMeter`) with host callback test | done: host `StatusPill` factory in a library extended with its spec, click → host event, update keeps the instance (`gtk_layout` (47/47), registry group) |
| T1.3 | Key tests: sibling insertion, reorder, conditional rendering, shared reference, root replacement, type replacement; `@Each` item keys | done (`gtk_layout` (47/47), keys group; a ternary-chosen child and `@Each` items use positional keys per D-004) |
| T1.4 | Layout props: gap/padding, expand, min/max, alignment, justify, wrap, grid columns/breakpoints, empty children, long text, nested scrollers | done (custom `OpenUiLayout` container, height-for-width; `gtk_layout` (47/47), layout group). Min/max beyond the spec's width/height are not in the spec |
| T1.5 | `Col`, `Row`, `Box`, `Grid`, `Card`, `Spacer`, `Divider`, `List`, `ListItem`, `Carousel` (keyboard, snap), `Popover` with all declared props | done (`gtk_layout` (47/47); coverage.json `full`) |
| T1.6 | `Text`, `Title`, `Caption`, `Label`, `Badge`, `Quote`, `Code`, `Link`: wrap, ellipsis, max lines, sizes, colors, styles, selectable, escaping, link → host event | done (`gtk_layout` (47/47); `Icon` partial: lucide→Adwaita map with fallback glyph) |
| T1.7 | Semantic CSS tokens (light/dark/high contrast, accent, status colors, radius, spacing, type); theme switch keeps identity/state; system follow vs override | done: per-scheme token stylesheet (light, dark, hc-light, hc-dark) scoped under `.openui-view`, raw colors as validated generated classes, live system follow, explicit override, WCAG contrast unit test (`gtk_layout` (47/47), theme group) |
| T1.8 | Gallery generated from the spec, real renderer path, per-component fixtures and screenshots | done: `crates/openui-gtk-demo/gallery/*.oui` (20 components, 71 examples), headers from the spec, `openui-gtk-demo --screenshots DIR`; 40 PNGs in `artifacts/screenshots/gallery/` |
| T1.9 | Gate: nested layout + responsive resize fixtures; unknown/malformed never crash; text updates without full rebuild | done (`gtk_layout` (47/47), in `scripts/test-all.sh`) |

## M2 — forms, actions, queries, mutations (Phase 2)

| # | Task | Status |
| --- | --- | --- |
| T2.1 | Prop matrix: Input, TextArea, Select, Slider, Checkbox, RadioGroup, SegmentedControl, DatePicker, Timer, Form, Button, IconButton, Pressable | done (`gtk_forms`, `gtk_forms_gallery`): all 13 native; Button/IconButton `icon` (curated lucide map), Pressable `background`/`radius` (tokens only) and Checkbox required marker are `partial` in coverage.json |
| T2.2 | Entry/TextView IME, Unicode, caret, selection, validation; select identity; slider numeric; checkbox/radio required/disabled; date bounds/leap day; timer pause/resume/reset/teardown | done (`gtk_forms`, `gtk_walkthrough`); IME preedit not asserted directly (committed IM text via xdotool is) |
| T2.3 | Action plans `@Set`, `@Reset`, `@Run`, `@ToAssistant`, `@OpenUrl`, custom actions in order; host policy for clipboard/URL | done: all built-in actions in order incl. async continuation after a mutation and library actions (`gtk_forms` Actions, `gtk_l2_native`); host policy for clipboard/URL stays with the host (events only) |
| T2.4 | Form submit only with valid values; rules; no duplicate Enter/Space events; signal guards | done (`gtk_forms` Form, `gtk_walkthrough` Return/Space/mouse exactly one event each) |
| T2.5 | Query/Mutation lifecycle, refresh/polling, invalidation, cancellation, stale generation filtering | done (`gtk_forms` Query/Mutation: loading, error, refresh, dependency change, superseded cancel, polling, invalidation, result binding) |
| T2.6 | `register_tool`: typed input, timeout, async completion, cancellation, concurrency limit, allowlist, structured errors; no callbacks under GTK borrows; per-view isolation | done (`gtk_forms` Tools: timeout, late reply, concurrency limit, schema, allowlist per kind, structured errors, re-entrant handler, isolation, no duplicate mutation) |
| T2.7 | Native L2 fixture runner through real GTK signals; one real keyboard/mouse walkthrough reported separately | done: `gtk_l2_native` 12/12 + negative control; `gtk_walkthrough` 12/12 real X11 input, separate result files |
| T2.8 | Gate: all pinned L1 + applicable native L2 pass; no duplicate or unregistered mutation | done: L1 59/59, runtime-only L2 12/12, native L2 12/12; duplicate/unregistered/unauthorized mutation tests pass |

## M3 — full component and function coverage (Phase 3)

| # | Task | Status |
| --- | --- | --- |
| T3.1 | Table (GtkColumnView, sorting, interactive cells, stable row keys, recycling) | done (`feat/data`): typed sorting, numeric alignment, null as em dash, selectable rows, component cells via setup/bind/unbind/teardown with row keys, 10,000-row virtualization check; ledger `full` |
| T3.2 | Chart (Cairo: bar, line, area, pie/donut, scatter, stacked; legend, hover, empty, a11y table) | done (`feat/data`): all 6 types, scales with negatives/stacking, gaps for missing data, compact ticks, legend, hover + keyboard, empty state, data table, in-place updates; ledger `full` |
| T3.3 | SVG primitives (Svg, G, Rect, Circle, Ellipse, Line, Path, Polygon, Polyline, SvgText) natively, no external refs | done (`feat/data`): Cairo, viewBox, transforms, arcs, fill rule, budgets, malformed-path and bounds tests; ledger `full` |
| T3.4 | Image/Icon with resolver, limits, placeholder, alt text | done (`feat/data`): `ImagePolicy` (data: URIs, confined asset dir, host fetcher for http(s), byte/pixel/time limits), placeholder, alt; full Lucide 0.575 set; ledger Image `partial` (web needs host fetcher, no shimmer), Icon `full` |
| T3.5 | Markdown (pulldown-cmark + GTK text tags; no raw HTML) | done (`feat/data`): native blocks instead of text tags (D-012), GFM tables, task lists, escaped HTML, links via `open_url`, streaming partial fences; ledger `full` |
| T3.6 | Math (native typesetting; partial reported honestly) | done as `partial` (`feat/data`): native TeX subset with Pango/Cairo, parser and layout tests, unsupported commands shown as source |
| T3.7 | Flashcard, Celebration (keyboard, reduced motion, cleanup) | done (`feat/data`): toggle-button flashcard (keyboard native), confetti only after a user action, none with animations off, tick and controller cleanup; ledger `full` |
| T3.8 | All 59 library functions + 14 built-ins with input/output fixtures incl. dates, Unicode, nonfinite | partial | Library functions done on branch `feat/functions`: 59/59 implemented in pure Rust, 4903 generated goldens from the pinned upstream code (4896 pass, 4 known deviations, 3 skipped lone surrogates), 45 `full` / 14 `partial` in the ledger (`docs/COVERAGE.md`). The 14 language built-ins are not part of this task and still pending. |
| T3.9 | Coverage generator: full/partial/missing per component/prop/function/action with test references → `docs/COVERAGE.md` + `artifacts/coverage.json` | partial (inventory + skeleton) |
| T3.10 | `YouTube`, `HtmlView` (web-only): report as missing with reason, no WebView | done: `missing` with reason; YouTube card with 'Open video' via `open_url`, HtmlView on the SDK's visible fallback |
| T3.11 | Gate: priority components usable, every spec entry reported, no fake 100% | pending |

## M4 — streaming, identity, performance (Phase 4)

| # | Task | Status |
| --- | --- | --- |
| T4.1 | Chunk/UTF-8 decoder fixtures: multibyte split, CRLF, escaped quote, fences, duplicates, forward refs, multiline, truncated EOF | passed | `Utf8Decoder` + `push_bytes` (unit tests: every 1- and 2-cut split, invalid/truncated bytes = lossy decoding); `tests/fixtures/local/streaming/*.oui` (12 fixtures) with `stream_fixture_expectations`; `gtk_stream` byte-at-a-time check |
| T4.2 | Dirty-set updates, skip unchanged subtrees, minimal child moves, key collision diagnostics, cleanup tests | passed | change analysis against the last tree (D-016), LIS child moves, `renderer-key-collision`; `gtk_stream` reconcile group (skip counts, 1 move for a rotation, Timer→Text replacement stops the source and finalizes the widget) |
| T4.3 | Preservation regressions: focus/caret/selection, IME, scroll, popups, slider drag, row selection, timers across partial/finish/patch/theme | passed (IME partial) | `gtk_stream`: entry instance/text/selection/focus, radio + dropdown selection, scroll position across 4 stages; Table row selection (same row object while rows stream in, after finish, a patch to another row and a theme change); open popover (5 stages) and open dropdown popup; slider drag with xdotool mid-stream; Timer; unrelated patch vs explicit `@Set`. IME preedit not asserted directly |
| T4.4 | Frame scheduler: coalescing, ordered generations, bounded queue, cancellation, finish flush | passed | D-015; `gtk_stream` scheduler group (one scheduled apply for 50 chunks, ≤1 render per 16.7 ms, monotonic sequences, finish at next idle, backpressure without loss, cancel, no stale redraw after reset) |
| T4.5 | Profile finish vs apply; 2,000-statement stress; incremental finalize or documented baseline | passed | `RenderStats` parse/build/apply µs; finish skips the redundant final parse (incremental finalize, `8fac055`); stress in `gtk_stream` (finish == batch, tree and widget type per key) and `bench-gtk` (release numbers in `docs/BENCH.md`) |
| T4.6 | 10,000+ randomized stream splits with seeds; GTK subset separately | passed | `scripts/fuzz.sh`: 10,153 runs, 93,212 intermediate renders, 0 failures (headless SDK pipeline); one oracle error found and saved in `regressions.json`; GTK-integrated subset in `gtk_stream` (249 runs, real widgets) |
| T4.7 | Differential test vs pinned reference renderer (canonical tree, effects, state) | passed | `differential` test vs upstream lang-core 1.3.0 at the pin: 7,474 states (129 programs × batch + 5 split patterns), 7,445 exact, 19 normalization-only (key order), 10 known semantic (allowlisted, persistent store vs per-parse summary), 0 new |
| T4.8 | Benchmarks: rebuild-all vs keyed; 20/200/2000 flat/nested; p50/p95/p99/max; JSON/CSV | passed | `scripts/bench.sh` → `artifacts/benchmarks/{parser,gtk-replay}.{json,csv}`, `docs/BENCH.md` (Xvfb, labelled) |
| T4.9 | Memory lifecycle: 100+ view create/destroy cycles | passed | `gtk_stream` lifecycle: 120 view cycles + 120 stream/reset cycles; sessions, scheduled renders, wake timers, Timer sources back to 0; all 2,160 tracked widgets finalized (weak refs) |
| T4.10 | Gate: zero mismatches, preservation, zero duplicate mutations, measured report | passed | fuzz 0 failures, differential 0 new semantic mismatches, preservation checks pass, duplicate-mutation checks from M2 still pass, `docs/BENCH.md` |

## M5 — accessibility, security, CI (Phase 5, branch `feat/hardening`)

| # | Task | Status | Evidence |
| --- | --- | --- | --- |
| T5.1 | Security tests: allowlist, unknown tool, unauthorized mutation, destructive confirmation, duplicate click, timeout, stale callback, cancelled session, failed validation, malicious input, cross-view isolation | passed | `gtk_security` (confirmation 7 checks, sessions, isolation, seeded fuzz 240 cases); M2 suites keep allowlist/kind/schema/timeout checks |
| T5.1a | One destructive-tool confirmation API (fold M6 `with_confirmation` into M5 `ToolOptions::destructive` + `set_confirm_handler`) | passed | D-022; `with_confirmation`/`Confirmation` removed; call sites migrated (inventory, Workbench); `gtk_security`, `inventory_gtk`, `triage_gtk` (refused without handler, denied, approved) |
| T5.2 | Limits: source bytes, statements, nesting, nodes, depth, list size, evaluation steps, image bytes/pixels, fetch concurrency, tool calls in flight | passed | `Limits`, vendor patch 0002, `gtk_security` limits + images sections, `limits.rs` unit tests; PNG/GIF pixel bombs refused (OOM found and fixed) |
| T5.3 | URI/path policy, markup injection, secret redaction, no filesystem/network by default, CSS from tokens only | passed | `gtk_security` uri_markup_css + redaction + images (cache bypass found and fixed; `@OpenUrl` unsafe schemes now dropped); `scripts/secret-scan.sh` |
| T5.4 | Accessibility: names/roles/relations, form errors, tab order, activation, high contrast, text scaling, RTL; Orca manual test | passed (Orca **blocked**: headless, no sound; checklist in docs/ACCESSIBILITY.md) | `gtk_a11y` (AT-SPI via libatspi, keyboard, RTL); 9 widget fixes incl. a GTK 4.14 Tab trap |
| T5.5 | Visual capture matrix (light/dark × 800/1280/1920 × 100/150/200%, HC, empty/error/loading, RTL) | passed | 27 PNGs in `artifacts/screenshots/a11y/`, checked for clipping, overlap and AA contrast on pixels; reviewed by eye |
| T5.6 | CI workflow (fmt, clippy, tests, Xvfb GTK, fuzz, rustdoc, license audit, cargo-deny, release, MSRV) | partial: written, **not run remotely** (no remote); local equivalents pass except release build, MSRV 1.92 toolchain and cargo-deny (not run) | `.github/workflows/ci.yml`, `scripts/test-all.sh` |
| T5.7 | Package dry-run, clean host, notices, license audit, secret scan | passed; crates.io publish **blocked** (vendored patched `openui-lang`, spec outside the crate) | `cargo package --list` (64 files), verify fails as documented in docs/LIMITATIONS.md; `scripts/clean-host-smoke.sh`; `scripts/license-audit.py` (139 crates, 0 problems); `THIRD_PARTY_NOTICES` |

## M6 — demos (Phase 6)

| # | Task | Status |
| --- | --- | --- |
| T6.1 | Workbench (libadwaita): source/stream, generated surface, inspector, controls | passed: `crates/openui-gtk-demo` (Gallery/Live/Recordings), test `workbench_gtk`, `artifacts/screenshots/workbench/` |
| T6.2 | Inspector: widget type, key, statement, changed props, state, effects, metrics | passed: `openui_gtk::inspect` + Workbench pages; totals checked against `RenderStats` |
| T6.3 | Inventory example (SQLite, real read/write tools, reset) | passed: `examples/inventory`, tests `inventory_db`, `inventory_gtk` |
| T6.4 | System inspector example (read-only) | passed: `examples/system` (/proc only, no command lines, env or host name), tests `system` lib, `system_gtk` |
| T6.5 | Third host (notes/task board) | passed: `examples/triage` (issue triage on a seeded SQLite tracker; read/write tools, destructive `close_issue` behind the view confirm handler, dynamic form + Table + Chart, three authored programs also in `recordings/`), tests `triage_db` (7), `triage_gtk` (31, real widgets, light/dark/narrow screenshots in `artifacts/screenshots/triage/`), Workbench replay checks in `workbench_gtk`; D-023 |
| T6.6 | Minimum host 20-40 lines; two programs, same registry | passed (build only): `examples/hello` (34 lines, streamed + `set_program`, one `Library`); custom components in `examples/custom-component` (test `custom_gtk`) |
| T6.7 | Replay format with provenance labels | passed: `openui-gtk-recording/1`, `recordings/*.json` (authored fixtures, labelled), `ReplayPlayer` |
| T6.8 | Live SSE transport (mock server tests; real calls only if authorized) | passed against local mock servers (`transport_live`, Workbench live check); no real model call made |
| T6.9 | Multi-model evaluation (only with authorization) | pending |

## M7 — release candidate (Phase 7, branch `feat/release`)

| # | Task | Status | Evidence / note |
| --- | --- | --- | --- |
| T7.1 | README with real GIF, quickstart, example, versions, evidence, limitations | passed | `README.md` (GIF cut from the real capture, the three quickstart commands run on this machine, `examples/hello` verbatim, numbers from `artifacts/evidence-manifest.json`) |
| T7.2 | Docs set: ARCHITECTURE, API, QUICKSTART, COVERAGE, BENCH, SECURITY, ACCESSIBILITY, EVALS, LIMITATIONS, DECISIONS, UPSTREAM, THIRD_PARTY_NOTICES, CHANGELOG, CONTRIBUTING, RELEASING | passed | new: ARCHITECTURE, QUICKSTART, EVALS, CHANGELOG, CONTRIBUTING, RELEASING; refreshed: COVERAGE (summary + all 52 components), LIMITATIONS, API (additive 0.1.0 note), BENCH (RC re-run), THIRD_PARTY_NOTICES (demo media) |
| T7.3 | Linux release package / source archive / crate dry-run, checksums | passed (crates.io blocked) | `scripts/package.sh` → `dist/` (git-archive source tarball, stripped x86_64 binaries of the Workbench + 5 examples with launchers, INSTALL.md, BUILD-INFO.json, SHA256SUMS verified); packaged binaries smoke-run under Xvfb; Flatpak manifest written, **not built** (no flatpak-builder, needs network) |
| T7.4 | Demo video automation (60-90 s, captions, honest live/replay labels) | passed | `scripts/capture-demo.sh` + `openui-gtk-demo --tour`: `artifacts/demo/openui-gtk-demo.mp4` (87 s, 1920x1080, no audio; since feat/video2 it ends with the Export and use scene: Export menu → .oui → `openui-gtk-run --mcp` with `inventory-mcp`, one restock), GIF, 20 review frames looked at |
| T7.5 | `submission/` drafts | passed | TITLE, DESCRIPTION, TECHNICAL_HIGHLIGHTS, JUDGING_EVIDENCE, SOCIAL_POST, VIDEO_SCRIPT, SUBMISSION_CHECKLIST; public URLs are TODO |
| T7.6 | `artifacts/evidence-manifest.json` | passed | `scripts/evidence-manifest.py` (`--check`, `--card`) |
| T7.7 | Final release review (diff check, secret scan, license audit, clean build, full tests) | passed | merged tree (main 0df2feb in): `test-all.sh` exit 0 (39 steps, 15 GTK suites, 429 checks, 0 failed), `fuzz.sh` 10,153 runs 0 failures, `bench.sh` RC re-run, `package.sh` exit 0, `git diff --check` clean, secret scan + license audit ok; STATUS.md "0.1.0 release candidate" |

## M8 — advanced quality loop

| # | Task | Status |
| --- | --- | --- |
| T8.1 | Close highest-impact partial/missing coverage entries | done (`feat/m8`): 14 built-ins full (1,172 upstream goldens, vendor patch 0003); library functions 45 → 56 full (V8 date parser port, Infinity/NaN as in JS, 6,989 goldens, 0 differ); Checkbox and Pressable full; Image shimmer (stays partial: web URLs host-fetcher only); Math 254 → 754 of KaTeX's 925 commands (stays partial). Ledger 99/18/16 → 126/5/2 |
| T8.2 | Profile and optimize top three paths with before/after on the same corpus | pending |
| T8.3 | Soak, large trees, slow network, cancellation races | pending |
| T8.4 | Wayland/X11, other GTK versions, GTK-only host tests | pending |
| T8.5 | Flatpak, packaging, custom library example, upstream PR drafts (incl. openui-lang patch 0001) | pending |
| T8.6 | Interface from an independent prompt with a new data source | pending |
| T8.8 | Export and use: `.oui` program file + `openui-gtk-run` runner, "Export as Rust app" generator, Workbench Export menu + headless CLI | done (`feat/export`): `program_tools` SDK API (additive), crate `openui-gtk-run`, `export-unit` 11/0 (5 integration + 6 lib), `runner_gtk` 9/0, `export_gtk` 23/0 (9/9 recordings round-trip with equal render trees; inventory, triage and adversarial projects built offline and run); `test-all.sh` exit 0 (42 steps, 17 GTK suites, 466 checks) |
| T8.9 | MCP tool bridge: `openui-gtk-run --mcp` (stdio MCP client, SDK tool policy mapping, destructive confirmation dialog), `inventory-mcp` demo server, packaging | done (`feat/mcp`): `mcp-protocol` 28/0 (scripted fake server), `mcp_gtk` 18/0 (real server, real widgets, DB before/after, deny/approve, screenshots in `artifacts/screenshots/mcp/`); `test-all.sh` exit 0 (44 steps, 18 GTK suites, 484 checks); D-024 |
| T8.10 | Hero screens and chart polish: sales dashboard, incident board (Acknowledge writes), hero stock dashboard; Cairo chart upgrade with motion | done (`feat/hero`): `examples/sales` + `sales-mcp`, 11 authored recordings, `--hero-screenshots` (light/dark + Workbench, contact sheet in `artifacts/screenshots/hero/`); `sales_gtk` 16/0, `sales_db` 6/0, `gtk_data_widgets` 48/0, chart unit tests; `test-all.sh` exit 0 (47 steps, 19 GTK suites, 504 checks) |
| T8.7 | Full regression + evidence update after each improvement | done for the T8.1 loop: `test-all.sh` exit 0 (39 steps, 15 GTK suites, 434 checks, 0 failed), `fuzz.sh` 10,153 runs 0 failures, evidence manifest regenerated |
| T8.11 | Premium look and native motion: validated design tokens (light, dark, HC), type scale, soft cards; enter/count-up/slide/press motion respecting reduced motion; screenshots and before/after sheet | done (`feat/motion`): `docs/DESIGN.md`, `gtk_motion` 22/0, theme contrast unit tests, `gtk_a11y` 29/0, `gtk_layout` 47/0, `artifacts/screenshots/design/`; full run in STATUS.md |
| T8.12 | KPI rows fit at 1920x1080 (Workbench maximized, inspector open) and under large text: no ellipsized delta badges, no broken KPI values, no captions wrapping in some cards only | done (`fix/kpi-fit`): Badge/Title/Grid sizing in the SDK, compact money and badge captions in the hero programs, recordings re-authored; `gtk_layout` 48/0, `sales_gtk` 18/0, `inventory_gtk` 13/0; `test-all.sh` exit 0 (48 steps); hero shots incl. Workbench with inspector and 1480x920 |
| T8.13 | Story video for the submission: about 60 s, 1920x1080, voice-over and music, cropped floating cards of real captured GTK footage, honest replay label | done (`feat/story-video`): `artifacts/demo/openui-gtk-story.mp4` via `scripts/render-story.sh` (`--story` capture at 2x, `video/` Remotion + mix); review frames in `artifacts/demo/story-frames/`; voice is local Kokoro TTS (openai.fm hit its weekly limit), music CC0 (`video/MUSIC.md`) |
