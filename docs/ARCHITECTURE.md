# Architecture

openui-gtk is a Rust library (`crates/openui-gtk`) that a GTK4 application embeds. The host
gives it a component library (an OpenUI `LibrarySpec`), OpenUI Lang text (whole or in
streamed chunks) and the tools the program may call; the library turns them into native GTK
widgets inside one stable root widget. Everything runs on the GLib main thread. There is no
web view, no HTML and no code execution of model output: the model's text is parsed and
evaluated as OpenUI Lang, never as Rust, CSS or shell.

## Data flow

```text
 host app                         openui-gtk (crates/openui-gtk/src)                         GTK
 ────────                         ──────────────────────────────────                         ───
 push(chunk) / push_bytes ─▶ view.rs ─▶ decoder.rs (UTF-8 across chunk cuts)
 set_program / apply_patch      │      limits.rs (bytes, statements, nesting, steps, nodes)
 finish / cancel / reset        ▼
                           session.rs ── frame scheduler: one flush per view, paced to the
                                │        frame clock while streaming, backpressure at 64 KiB
                                ▼
                     runtime_adapter.rs ─▶ crates/openui-gtk-lang (pinned OpenUI Lang 1.1 parser,
                                │          evaluator, state store, Query/Mutation runtime;
                                │          + functions/ : the 59 Intelligent UI functions)
                                ▼
                            node.rs  keyed RenderNode tree (key = statement identity +
                                │    occurrence path, never a text hash; D-004)
                                ▼
                          reconcile.rs  compare with the last rendered tree: skip identical
                                │       subtrees, update props in place, move the fewest
                                │       children (LIS), replace only on type change
                                ▼
                          registry.rs ─▶ ComponentFactory per component ─────────────────▶ widgets/
                                         create / update / mount_children / dispose         layout, text,
                                                                                            forms, data
 user types / clicks ◀──────────────────────────────────────────────────────────── GtkEntry, GtkButton...
        │
        ▼
   bindings.rs  NodeHandle::user_input / activate → state store ($name, form fields),
                action plans (@Set, @Reset, @Run, @ToAssistant, @OpenUrl, library actions)
        │
        ▼
   effects.rs   Query / Mutation → only tools the host registered (allowlist, kinds,
                JSON-schema subset, timeout, concurrency, destructive confirmation),
                replies tagged with the view generation (stale replies dropped)
        │
        ▼
   host tool handler (sync_tool or async ToolResponder) ──▶ result back into the runtime ──▶ re-render
```

Host-facing side channels: `on_event` (host events such as `continue_conversation` and
`open_url`, plus `RenderStats` per render), `diagnostics()` (language and renderer problems,
secrets redacted by `redact.rs`), `theme.rs` (scoped CSS from tokens for System / Light /
Dark / HighContrast, switched without recreating widgets; tokens and type scale in
`docs/DESIGN.md`), `motion.rs` (one frame-clock driver per view: enter transitions, count-up
numbers, sliding reorders; it only sets opacity, label text and layout transforms, never
re-renders), `inspect.rs` (the inspector model
the Workbench shows), `instrumentation.rs` (live counters used by tests and benchmarks),
`prompt.rs` (system prompt generated from the pinned spec, byte-identical to upstream
lang-core 1.3.0 for 30 goldens) and, behind the `live` feature, `transport/` (replay player,
recording format, OpenAI-compatible SSE client on a worker thread).

## Crates and directories

| Path | Role |
| --- | --- |
| `crates/openui-gtk` | the SDK (library crate; features `adwaita`, `live`) |
| `crates/openui-gtk-lang` | vendored openui-lang 0.1.1 (MIT, unofficial Rust port of `@openuidev/lang-core`) with two additive patches (`PATCHES.md`): pluggable library functions and an evaluation step budget |
| `crates/openui-gtk-demo` | the Workbench (libadwaita app): Gallery, Live, Recordings, inspector, Export menu; `--tour` drives it for the demo video, `--replay ID --export-oui/--export-app` exports headless |
| `crates/openui-gtk-run` | Export and use: the `.oui` program file, the `openui-gtk-run` runner (public SDK only) and the template-based "Export as Rust app" generator; used by the Workbench's Export menu |
| `crates/openui-gtk-tests` | conformance, differential and GTK test suites, `spec-inventory` (coverage ledger) |
| `examples/hello` | 34-line minimum host |
| `examples/inventory` | SQLite host: read tools (queries) and write tools (mutations) |
| `examples/system` | read-only `/proc` host |
| `examples/triage` | SQLite issue tracker host: queries-only reads, mutations-only writes, a destructive `close_issue` behind `set_confirm_handler` |
| `examples/custom-component` | host-defined components and a host callback |
| `benches` | parser and GTK replay benchmarks (`scripts/bench.sh`) |
| `specs/`, `tests/fixtures/upstream/` | pinned upstream spec, LibrarySpec and conformance fixtures (hashes in `UPSTREAM.md`) |
| `recordings/` | authored replay fixtures (`openui-gtk-recording/1`), labelled "not model output" |

## Widget mapping

Every component of the pinned Intelligent UI library maps to a GTK widget or a small custom
widget built on GTK primitives. Highlights (full list with status per prop:
`artifacts/coverage.json`, `docs/COVERAGE.md`):

| OpenUI | GTK |
| --- | --- |
| `Col`, `Row`, `Box`, `Card`, `Grid` | `OpenUiLayout`, a custom container with height-for-width `measure`/`size_allocate` (flex, wrap, grid columns) |
| `Input`, `TextArea` | `GtkEntry`, `GtkTextView` |
| `Select`, `SegmentedControl`, `RadioGroup`, `Checkbox`, `Slider`, `DatePicker` | `GtkDropDown`, linked `GtkToggleButton`s, `GtkCheckButton`s, `GtkScale`, `GtkCalendar` in a popover |
| `Table` | `GtkColumnView` (sorting, virtualized rows, component cells) |
| `Chart`, `Svg` and shapes, `Math`, `Image` | `GtkDrawingArea` drawn with Cairo / Pango (no HTML, no SVG files loaded) |
| `Markdown` | pulldown-cmark → native labels, grids and lists (raw HTML escaped) |
| `Icon` | Lucide 0.575 path data as a symbolic `GdkPaintable` |
| `YouTube`, `HtmlView` | not rendered (they need a web view): a card with an "Open video" host event, and the SDK's visible fallback |

## Identity and streaming

A program streams statement by statement. Each render produces a complete keyed tree; the
reconciler compares it with the last tree it rendered and touches only what changed, so a
`GtkEntry` the user is typing in stays the same object (text, caret, selection, focus and
IME state included) while siblings stream in, the stream finishes, a patch arrives or the
theme changes. This is tested at signal level (`gtk_stream`, `gtk_go_gate`) and with real
X11 input (`gtk_walkthrough`), and fuzzed over 10,153 seeded chunkings (`scripts/fuzz.sh`).

## What the SDK does not do

- It does not talk to a model. The Workbench's Live tab (feature `live`) does, through an
  OpenAI-compatible SSE client; hosts can use any transport and call `push`.
- It does not run tools itself: Query and Mutation only call handlers the host registered.
- It does not open URLs or touch the clipboard: those arrive as host events.
- Parsing runs on the main thread (coalesced to at most one parse per frame; see
  `docs/BENCH.md` for the cost at 2,000 statements).

Design decisions with their reasons are in `docs/DECISIONS.md` (D-001 to D-021).
