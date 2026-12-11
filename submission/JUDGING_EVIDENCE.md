# Judging evidence

Renderer track criteria (each 1-5): **spec coverage**, **streaming quality**, **code (native to
the platform, easy to pick up)**. Every number below is in `artifacts/evidence-manifest.json`
(`headline` block, with the source file of each value). Commands run from the repository root.

## Spec coverage

| Claim | Evidence | Reproduce |
| --- | --- | --- |
| 59/59 L1 conformance fixtures (pinned upstream `spec/fixtures/1.0`) | `artifacts/test-results/conformance-l1.json` | `cargo test -p openui-gtk-tests --test conformance --locked` |
| 12/12 L2 interaction cases on the runtime API | `conformance-l2-runtime-only.json` | same |
| 12/12 L2 cases through real GTK widgets (+ negative control) | `conformance-l2-native.json` | `dbus-run-session -- xvfb-run -a cargo test -p openui-gtk-tests --test gtk_l2_native --locked` |
| 48 full / 2 partial / 2 missing of 52 components; 206/3/5 of 214 props | `artifacts/coverage.json`, `docs/COVERAGE.md` | `cargo run -p openui-gtk-tests --bin spec-inventory --locked -- --check` |
| 59/59 library functions (56 full, 3 partial), 6,986 of 6,989 upstream goldens equal (3 lone-surrogate cases skipped, 0 differ); 14/14 language built-ins, 1,172 of 1,172 upstream goldens | `functions-goldens.json`, `builtin-goldens.json` | `cargo test -p openui-gtk --test functions_golden --locked` |
| 0 new mismatches over 7,474 states vs upstream lang-core 1.3.0 | `differential-upstream.json` | `cargo test -p openui-gtk-tests --test differential --locked` |
| Every component renders in light and dark | `artifacts/screenshots/gallery/`, `data/`, `forms/` | `xvfb-run -a cargo run -p openui-gtk-demo -- --screenshots /tmp/gallery` |

Not covered, stated in the ledger: `YouTube`, `HtmlView` (need a web view), `Math` is a native
TeX layout (754 of KaTeX's 925 commands), `Image` loads web URLs only through a host fetcher,
`@Slice`/`@Pad`/`@Split` cannot return a lone UTF-16 surrogate.

## Streaming quality

| Claim | Evidence | Reproduce |
| --- | --- | --- |
| Widget identity, focus, caret, selection, scroll, popups, slider drag, row selection survive streaming, finish, patches and theme switches | `gtk-stream.json` (51 checks), `gtk-go-gate.json` (22) | `dbus-run-session -- xvfb-run -a cargo test -p openui-gtk-tests --test gtk_stream --locked` |
| 10,153 seeded chunkings, 0 failures, 93,212 intermediate renders checked | `stream-fuzz.json` | `./scripts/fuzz.sh` |
| p95 apply 1.47 ms keyed vs 8.21 ms rebuild-all (200 statements); 0 vs 1,207 missed frames at 60 tokens/s | `artifacts/benchmarks/gtk-replay.json`, `docs/BENCH.md` | `./scripts/bench.sh` |
| Typing continues while controls stream in (real X11 keys) | demo video 0:12-0:27, `gtk-walkthrough-xdotool.json` | `./scripts/capture-demo.sh` |

## Code: native to the platform, easy to pick up

| Claim | Evidence |
| --- | --- |
| Only GTK widgets, Cairo and Pango; no web view, no HTML | `docs/ARCHITECTURE.md` (widget mapping), `Cargo.lock` (no webkit) |
| AT-SPI roles, names, states, relations, Tab order, RTL, contrast | `gtk-a11y.json` (29 checks), `docs/ACCESSIBILITY.md` |
| 34-line host | `examples/hello/src/main.rs` |
| Custom components and host callbacks | `examples/custom-component`, `custom-component-gtk.json` |
| Three data hosts on the same API: inventory, issue triage, `/proc` | `examples/inventory`, `examples/triage`, `examples/system`; `inventory-gtk.json`, `triage-gtk.json`, `system-gtk.json` |
| Tool policies and destructive confirmation (`ToolOptions::destructive()` + `set_confirm_handler`) | `gtk-security.json`, `triage-gtk.json` (close refused without a handler, denied, approved) |
| A throwaway crate outside the workspace builds and runs against the SDK | `scripts/clean-host-smoke.sh` (in test-all) |
| fmt, clippy `-D warnings`, rustdoc, license audit (0 problems), secret scan | `./scripts/test-all.sh` |
| Installable | `packaging/INSTALL.md`, `./scripts/package.sh` (source + Linux x86_64 binaries + SHA256SUMS) |

## What is not claimed

No live model output appears anywhere: all demos are replays of authored fixtures, labelled
on screen. No Windows, macOS or Wayland testing. No crates.io release (vendored patched
runtime). CI is written but has not run remotely.
