# Status

- **Phase:** M0 complete (runtime spike, pinned spec, workspace, native input/state/tool
  roundtrip). GO gate passed. Next: M1 (layout, registry examples, text, theme, gallery).
- **Date:** 2026-12-11
- **Branch:** `main` (local only, no remote). M0 commits: `64d44a1` (upstream pin),
  `c8b2874` (vendored runtime), `0814899` (workspace, SDK, runners, GO gate), `2d3e45f`
  (decisions, evidence, ledger), plus this status update. Tests above were run on the tree of
  `2d3e45f`.
- **Machine:** Ubuntu 24.04.4, 16 CPUs, 14.8 GiB RAM, rustc 1.100.1, GTK 4.14.5,
  libadwaita 1.5.0 (user-level -dev extraction in `~/.local/gtkdev`), Xvfb, xdotool, ffmpeg
  (`artifacts/environment.json`).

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
  `vendor/openui-lang`. gtk4 0.11.5 (`v4_14`), libadwaita 0.9.2 (`v1_5`, optional `adwaita`
  feature). MSRV 1.92 declared.
- Public API and registry contract frozen: `docs/API.md`.
- Vertical slice: streamed Card/Title/Input/Button/Text, real GtkEntry typing → bound state,
  Query and async Mutation through registered tools, sibling chunk keeps entry instance, text,
  caret and focus; two views isolated; patch/cancel/reset/destroy lifecycle.

## Actual test results (2026-12-11, all run by `./scripts/test-all.sh`, exit 0)

| Step | Command | Result |
| --- | --- | --- |
| fmt | `cargo fmt --all --check` | ok |
| clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | ok, 0 warnings |
| builds | `cargo build -p openui-gtk --locked`, `... --features adwaita`, `cargo build --workspace --all-targets --locked` | ok |
| unit | `cargo test -p openui-gtk --lib --locked` | 10 passed |
| doctest | `cargo test -p openui-gtk --doc --locked` | 2 passed (compile-only `no_run`) |
| conformance | `cargo test -p openui-gtk-tests --test conformance --locked` | L1 59/59, L2 runtime-only 12/12, runner negative controls pass |
| fixture hashes | `cargo test -p openui-gtk-tests --test fixture_hashes --locked` | 2 passed |
| coverage ledger | `cargo run -p openui-gtk-tests --bin spec-inventory --locked -- --check` | up to date |
| GTK GO gate | `dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" cargo test -p openui-gtk-tests --test gtk_go_gate --locked` | **22 passed, 0 failed, 0 skipped** (Xvfb, `GSK_RENDERER=cairo`) |
| rustdoc | `cargo doc -p openui-gtk --no-deps --locked` | ok |

Result files: `artifacts/test-results/conformance-l1.json`,
`conformance-l2-runtime-only.json`, `gtk-go-gate.json`; screenshot
`artifacts/screenshots/m0-go-gate.png` (captured by the gate). Logs (`*.log`) are local only.

Negative control done once by hand: forcing `Input` updates to `Replace` makes 6 GO gate checks
fail (identity, focus, patch, xdotool), so the identity checks are not vacuous.

L2 note: the 12/12 interaction result is **runtime-only** (runtime API replay). Native L2
through GTK signals is M2. The GO gate already drives real widgets (GtkText `insert-at-cursor`,
`GtkButton::clicked`, and real X11 key events via xdotool).

## M3 data, media and drawing widgets (branch `feat/data`, 2026-12-11)

Components: `Table`, `Chart`, `Svg` + 9 shapes, `Markdown`, `Icon`, `Flashcard`,
`Celebration` **full**; `Math` and `Image` **partial**; `YouTube`, `HtmlView` **missing**
(native placeholder cards, no web view). Details and limitations: `docs/COVERAGE.md`,
decisions D-011, API additions in `docs/API.md` (`NodeHandle::open_url`, `is_streaming`,
`ImageFactory`/`ImagePolicy`). New deps: `pulldown-cmark` 0.13, `pangocairo` 0.22; Lucide 0.575
path data vendored (ISC).

Results (`./scripts/test-all.sh`, exit 0, `CARGO_BUILD_JOBS=3`): fmt, clippy `-D warnings`,
all builds, unit **73 passed** (44 in `widgets::data`), doctests 3, function goldens,
conformance, fixture hashes, ledger check, GO gate 22/0, new step **gtk-data-widgets 41 passed,
0 failed**, 17 screenshots (light and dark per component, plus chart hover/table and a
mid-burst celebration) in `artifacts/screenshots/data/`, results in
`artifacts/test-results/gtk-data-widgets.json`.

## Measured performance

None yet (M4). Known: `Stream::push` re-prepares the whole buffer each chunk (O(n) per push).

## Specification coverage

`artifacts/coverage.json`: 133 entries, all `missing` (honest skeleton). M0 has prototype
factories for `Col`, `Row`, `Stack`, `Card`, `Form`, `Text`, `Title`, `Input`, `Button`; they
get `partial`/`full` only when M1/M2 attach prop tests.

## Known limitations

- MSRV 1.92 declared but only built with rustc 1.100.1.
- `Text` with inline node lists renders only scalar parts; most props (sizes, colors, rules,
  variants) are ignored by the prototype factories.
- Parsing runs on the main thread; no frame scheduler beyond idle coalescing.
- No prompt generator yet (T0.16).
- `Theme::HighContrast` returns `NotImplemented`; `System` only reads Adwaita's dark preference
  once (with the `adwaita` feature).

## Blocked external tasks

None in M0. (Orca/desktop accessibility checks and any live model calls will need the user.)

## How to run

```bash
source scripts/env.sh
./scripts/check-env.sh
./scripts/test-all.sh
xvfb-run -a cargo run -p hello          # or on a desktop: cargo run -p hello
cargo run -p openui-gtk-demo            # placeholder libadwaita window
cargo run -p openui-gtk-tests --bin spec-inventory   # regenerate artifacts/coverage.json
```

## Artifact locations

`artifacts/coverage.json`, `artifacts/environment.json`, `artifacts/test-results/`,
`artifacts/evaluation/` (unpatched runtime evidence), `artifacts/screenshots/`.

## Next actions

1. M1: layout props and the remaining layout/text components with prop tests; `StatusPill`
   custom-component example; key tests (reorder, conditional, root/type replacement, `@Each`).
2. Coverage generator: attach test references and set `full`/`partial`.
3. T0.16 prompt generator from the pinned spec.
4. M2 native L2 runner through GTK signals.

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
