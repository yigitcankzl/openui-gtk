# Decisions

Each decision records the date, the evidence and what would change it. Newest last.

## D-001 Competition rules and existing work (checked 2026-12-11)

Source: a separate research pass on 2026-12-11 (notes kept outside this repository, in the
workspace file `research/gtk-field-2026-12-11.md`); not re-researched here.

- Burn The Chat, Renderer track. Submissions close **2026-12-20 11:59 PM PT** per the rules
  panel (https://www.burnthechat.com/#panel-rules; `/rules/` redirects there). The date is
  recorded for submission preparation only; all local deliverables are produced now.
- Renderer requirements: install steps and a working example; scored on spec coverage,
  streaming and code quality (1-5 each). "OpenUI has to do real work in your build. AI coding
  tools and open-source code are fine, used per its license." Using an existing parser crate is
  allowed; the renderer must be native and easy to pick up.
- No GTK renderer for OpenUI exists (GitHub, crates.io and thesysdev/openui issues/PRs searched).
  Closest native work: openui-qt (PySide6), openui-weaver (own-pixel Rust renderer),
  openui-gpui (GPUI). Rust runtime crates: `openui-lang` (wenod), its fork `openui-gpui-lang`,
  `openui` (voxell-tech), `genui-lang`, `everruns-openui`.

Re-check the rules page before submitting (M7); voting closes 2026-12-21, winners 2026-12-22.

## D-002 GTK / libadwaita versions and toolchain

- Minimum system versions: **GTK 4.14, libadwaita 1.5** (Ubuntu 24.04: GTK 4.14.5,
  libadwaita 1.5.0, verified with `pkg-config --modversion gtk4 libadwaita-1`). Feature flags
  are capped at `gtk4/v4_14` and `libadwaita/v1_5`.
- Bindings: `gtk4` **0.11.5**, `libadwaita` **0.9.2** (the matching pair; 0.10/0.8 and 0.9/0.7
  also have `v4_14`/`v1_5`). Chosen because the toolchain is a current stable (rustc 1.100.1)
  and 0.11 is the maintained line.
- **MSRV 1.92**, declared in `Cargo.toml` (`rust-version`), set by `gtk4` 0.11's own
  `rust-version`. The vendored runtime needs edition 2024 with let-chains (>= 1.88). Only
  rustc 1.100.1 was actually used so far; building with 1.92 itself is a pending CI task (M5).
- `rust-toolchain.toml` pins the `stable` channel (with rustfmt and clippy).
- No root access on the build machine: GTK/libadwaita `-dev` packages are extracted at user
  level into `~/.local/gtkdev` and `scripts/env.sh` points `PKG_CONFIG_PATH` there only when
  the system has no `gtk4.pc`. Runtime libraries are the system ones. `scripts/check-env.sh`
  documents the steps.
- `adwaita` is an optional SDK feature (GTK-only hosts do not need libadwaita); the demo crate
  enables it. Both builds are part of `scripts/test-all.sh`.

## D-003 Runtime: vendor `openui-lang` 0.1.1 with one minimal patch (no parser rewrite)

Candidates examined from source (crates.io sources, 2026-12-11):

| Crate | License | Scope | Verdict |
| --- | --- | --- | --- |
| `openui-lang` 0.1.1 (wenod) | MIT (+ Thesys MIT for ported code) | Port of lang-core 1.2.0: parser, streaming `Stream`, `Eval`, `Runtime` (state, forms, queries, mutations, actions as `Effect`s), `merge`, `check`, rules, serializer. ~5.6k lines, 6 direct deps (`icu_collator`, `indexmap`, `regex`, `serde`, `serde_json`, `url`), 74 crates in the tree, no unsafe-heavy or C deps | **chosen** |
| `openui-gpui-lang` 0.2.0 | MIT | Fork of the above for GPUI (faster streaming, pending slots); younger, renderer-specific changes | not chosen; its streaming changes are worth studying in M4 |
| `openui` 0.1.0 (voxell-tech) | MIT/Apache-2.0 | "Milestone 1": 53/59 fixtures by its own report; no editing, validation, forms, action execution, query scheduling | rejected: missing runtime |
| `genui-lang` 0.2.0 | MIT | Parser/validator/evaluator + prompt generator; "nothing runs": no query/mutation/action runtime | rejected as runtime; its prompt generator is a candidate for the prompt task |

What `openui-lang` 0.1.1 provides, checked in the source (`crates/openui-gtk-lang/src`):
- `Stream::push(chunk, complete, lib) -> Parsed`: completed statements are parsed once and
  kept; the pending tail is auto-closed and re-parsed. Note for M4: every push re-runs
  `prepare()` over the whole buffer and `build()` over all statements (O(n) per chunk); to be
  measured before optimizing.
- `Runtime`: `set_program(parsed, streaming)`, `stream_ended()`, `deliver(id, result, now)`,
  `tick`, `write`, `set_field`, `act`, `tree()`, `problems()`, `store().snapshot()`. Effects:
  `Fetch {id, statement, tool, args, mutation}`, `Wake {at_ms}`, `Event`, `Redraw`.
  Stale query replies (args changed) are dropped by id; a failed or not-found mutation stops
  the rest of the plan; `@Set` after `@Run(mutation)` waits for the reply.
- Built-ins: the 14 functions of spec section 3.4 and the 5 actions of section 6.3 (with
  `Action`), ICU root collation for `@Sort`.
- State: a flat store; declared defaults fill unset or still-pristine values; values the user
  changed are never overwritten by a later parse (exactly what streaming needs).
- **Identity/provenance:** evaluated `Element`s carry `statement: Option<String>` (the
  statement they were written as). No per-occurrence ids, no `dataSources`/provenance (lang-core
  1.2's `componentId` is not ported). Decision: the SDK builds keys from statement identity plus
  occurrence path (D-004); no text hashing.
- Not included: prompt generation, `dataSources`/provenance.

Conformance evidence with **this project's own runner** (`crates/openui-gtk-tests`, written
from the fixture README; the crate's own tests were not used or cited):

| Runtime | L1 program cases | L2 interactions (runtime-only) |
| --- | --- | --- |
| crates.io `openui-lang` 0.1.1, unpatched | **57/59** | 12/12 |
| vendored `openui-lang` 0.1.1 + patch 0001 | **59/59** | 12/12 |

The two unpatched failures (`evaluation/010-function-registered`,
`errors/014-function-literal-args`) are one blocker: `Runtime` evaluates through a private host
whose `function()` always fails, so a running page cannot call library functions at all. That
would make all 59 Intelligent UI functions unusable in a rendered view. Result files:
`artifacts/evaluation/openui-lang-0.1.1-unpatched-*.json`, `artifacts/test-results/conformance-*.json`.

Decision: **vendor** `openui-lang` 0.1.1 at `crates/openui-gtk-lang` with the single additive patch
`Runtime::set_functions` (`crates/openui-gtk-lang/PATCHES.md`; about 25 added lines, nothing removed). Reuse everything else
unchanged. The SDK only touches it through `runtime_adapter.rs`, so swapping to a future
upstream release that has the hook (or to the fork) is a one-file change. Pinned via the path
dependency and the committed `Cargo.lock`.

Would change it: an upstream `openui-lang` release with function support (then depend on
crates.io), or M4 measurements showing the streaming cost needs the fork's incremental parser.

## D-004 Widget keys come from statement identity and occurrence path

- Root: `@<statement>`. A child written as a statement: `<parent>/<prop>/@<statement>`; the
  n-th repeat of the same statement in the same prop gets `#n` (a shared reference never
  collapses into one widget). Inserting/removing siblings does not change these keys.
- Anonymous inline children: positional path `<parent>/<prop>.<index>...` (documented
  fallback; inserting before them shifts the key). Repeated-item keys for `@Each` lists are M1.
- Reuse rule: same key + same component type + same factory → reuse; own-prop change →
  `update`; `UpdateOutcome::Replace` only when a factory cannot update in place.
- Tested: `runtime_adapter` unit tests (identity, sibling insert, shared reference, equal text)
  and the GTK GO gate (same `GtkEntry` instance, text, caret and focus across a sibling chunk,
  stream end and a patch).

## D-005 Library spec: generate from the pinned Intelligent UI package

The default component library is the Intelligent UI library at the pinned commit, written with
`library.toSpec()` (`scripts/gen-intelligent-ui-spec.cjs`). It has 52 components including the
web-view `YouTube` and `HtmlView`. Both stay in the ledger. `HtmlView` renders HTML, which this
project must not do (no WebKit/HTML); it will be reported as `missing` with that reason rather
than faked. The conformance suite uses its own 12-component `library.json`.

## D-006 Rendering and threading model (M0)

- All GTK work on the GLib main context. User input writes the runtime state synchronously;
  effects and re-rendering are queued and flushed once per main-loop idle (coalesced). No
  `RefCell` borrow is held while host code (tools, listeners) runs. A signal guard (`applying`)
  makes widget handlers ignore programmatic changes made during a render.
- Tools: only registered tools run; unknown tools get the upstream `tool-not-found` error plus
  a `tool-not-registered` diagnostic. Replies carry the view generation; `reset`/`cancel` make
  older replies stale.
- Parsing currently runs on the main thread inside `push`; moving it off-thread is an M4
  decision to be taken from measurements.

## D-007 Forms: validation, field values and keyboard submit (M2)

- Validation follows the pinned upstream Intelligent UI code, not a stricter reading of the
  spec: rules only inside a `Form`, checked on blur, cleared on edit, all checked before a send;
  `@Set`-only plans skip validation. The runtime does not validate, so the SDK does; errors are
  view UI state (not program state) and are rendered through the reserved `__openui_error` prop.
- Unbound field values are injected into the render tree before factories run, so a widget and
  the rules always see the stored value. A field write marks the tree dirty even when no
  statement reads it, and validation and actions flush queued edits first (a fast Tab or Enter
  never checks a stale value).
- Enter submits through the form's first sending `Button` (the HTML default-button rule), once.
  Space and Enter on a focused button are GTK's own activation (one `clicked`).
- A number `Input` keeps a draft that is not a number yet (`-`, `1.`) while typing; blur shows
  the stored number again.

## D-008 Tool policy and query coalescing (M2)

- Typed input is a JSON Schema subset checked in the SDK (no new dependency); timeouts,
  concurrency limits and per-kind allowlists are per tool (`ToolOptions`).
- Native typing that replaces text writes twice (empty, then the text). Fetches of one query
  queued in the same flush are coalesced to the last, and an in-flight fetch made stale by a
  newer one is cancelled, so a dependency change never renders an old reply.
- While the program streams nothing runs (no speculative mutations); action controls are
  insensitive and a programmatic activation is refused with a diagnostic.

## D-009 GTK 4.14 dropdown focus workaround (M2)

GTK 4.14 can leave the window's focus on a row of a closed `GtkDropDown` popup. The window then
keeps that row alive after the dropdown is freed and disposing it later crashes (seen as a
~30% SIGSEGV in the forms suite). The `Select` factory returns focus to the dropdown when the
popup closes and drops the focus if it is still inside when the dropdown is unrealized; the
suite checks the focus and ran 4/4 full and 15/15 targeted runs without a crash after the fix.

## D-010 Library functions: pure-Rust port checked against generated goldens

- The 59 functions are a Rust port of the pinned upstream TypeScript (`UPSTREAM.md`), in
  `crates/openui-gtk/src/functions/`, installed through `Runtime::set_functions` (D-003) by
  `Library::intelligent_ui()`. They take and return `serde_json::Value` (the existing
  `FunctionImpl` boundary), so JS `undefined` and Infinity have no representation; the
  consequences are listed in `docs/COVERAGE.md` and pinned as known deviations in the golden test.
  Negative zero is kept through `functions::value_to_json`.
- Reference behaviour is generated, not hand-written: `scripts/gen-function-goldens.cjs` runs the
  upstream code through the upstream evaluator (so argument validation and null handling are the
  real ones) and the Rust test replays the same programs. The test fails on any new difference
  and on a known deviation that starts to pass.
- No new heavy dependency: calendar maths, JS number formatting, ICU-style number rounding
  (shortest decimal, half away from zero) and the en-US currency prefix table (generated from
  Node's ICU) are in-crate; `regex` (already in the tree) does `@Capitalize`; GLib (already a
  dependency) gives the system time zone. Time, zone and randomness are injectable.

## D-011 Test reporting: runtime-only vs native vs real input (M2)

Three separate result files: `conformance-l2-runtime-only.json` (runtime replay, no GTK),
`conformance-l2-native.json` (the same 12 L2 cases through real GTK widgets: typing into
`GtkEntry` with GtkText's key-binding signals, `clicked` on `GtkButton`) and
`gtk-walkthrough-xdotool.json` (X11 key and pointer events from xdotool under Xvfb). Signal-level
form checks are in `gtk-forms.json`. A pass in one is never reported as a pass in another.

## D-012 Data, media and drawing widgets (M3)

- Drawing is Cairo in `gtk::DrawingArea` subclasses that carry their state (`DataArea`), so
  `update` changes the data and queues a draw instead of replacing the widget. The pure parts
  (path syntax, chart scales and stacking, TeX parsing and layout, markdown blocks, table
  sorting) have no GTK types and are unit-tested without a display.
- Table: `GtkColumnView` over a `gio::ListStore` behind a `SortListModel` with one
  `CustomSorter` per column, so only visible rows build cells. Row identity is the statement
  key of the first component cell, else the row index (duplicates get `~n`). `null` shows an
  em dash; empty-like cells (`null`, "", "n/a", "-", ...) sort last in both directions.
- Chart: missing values are gaps, not zeros; the scatter y axis uses the data extent, the
  other types include zero. Ticks above 10,000 use compact units on every tick of the axis.
  There is no entry animation, so reduced motion needs nothing extra.
- SVG shapes are widgets the reconciler keeps (so state can move them), but they stay
  unparented: their `Svg` draws them. Round caps and joins and the nonzero fill rule follow
  upstream; the spec has no cap/join/fill-rule props.
- Markdown is a `gtk::Box` of native blocks (labels with Pango markup, grids for tables)
  rather than one `GtkTextView`: blocks wrap and select like the rest of the view, links go
  through `open_url`, and streaming only touches the last block.
- Math is a native TeX subset typeset with Pango metrics and drawn with Cairo (no KaTeX, no
  WebView); unsupported commands are drawn as source and listed, so the status stays partial.
- Image decodes with gdk-pixbuf (pixel limit checked in `size-prepared`, before allocation) and
  draws with Cairo (cover/contain, rounded clip). The SDK has no HTTP client: web images need
  a host fetcher (`ImagePolicy`).
- Icons: the Lucide 0.575.0 set (same major line as upstream's `lucide-react` ^0.575) is
  vendored as path data (`widgets/data/lucide.txt`, ISC) and drawn with the SVG path code.
- YouTube and HtmlView are web content and stay `missing`. YouTube shows a native card whose
  button sends the watch URL to the host; HtmlView has no factory (the visible fallback and a
  `renderer-unknown-component` diagnostic, D-005).

## D-013 Recordings, live transport and the Workbench (M6)

- **Recording format.** `openui-gtk-recording/1` JSON: raw chunks with millisecond offsets, the
  prompt, the tool names, an optional model id, the stream end and a SHA-256 of the joined text.
  Loading verifies the hash and that offsets never go backwards. `provenance` is `live` (captured
  from a real stream by `Recorder`) or `authored-fixture` (a hand-written program split into
  deterministic chunks). The Workbench shows the label on every recording; authored fixtures are
  never presented as model output. The committed `recordings/` are all authored fixtures,
  regenerated byte for byte by `openui-gtk-demo --author-recordings recordings` (checked by
  `workbench_gtk`).
- **Replay uses the live path.** `ReplayPlayer` emits the same `StreamEvent`s as `LiveStream`; the
  Workbench feeds both into one function that calls `OpenUiView::push`.
- **Hand-rolled HTTP/1.1 client.** The `live` feature needs one POST with a streamed response.
  A small client over `TcpStream` (+ `native-tls` for https) with chunked decoding keeps the
  dependency tree small and makes cancellation simple (shut the socket down). No proxies, no
  HTTP/2, no redirects. Configuration is env only (`OPENUI_MODEL`, `OPENAI_BASE_URL`,
  `OPENAI_API_KEY`, `OPENUI_TIMEOUT_SECS`); the key is a `Secret` and is stripped from errors.
- **Inspector is SDK API, not demo code.** `openui_gtk::inspect` derives per-node outcomes from
  render events and widget identity so any host can show them; the Workbench is one consumer.
## D-014 Streaming cost: coalesce parses in the SDK; no vendor parser patch (M4)

Measured (release, `bench-parser`, headless, `artifacts/benchmarks/parser.json`): the
vendored `Stream::push` keeps completed statements, but every call still re-prepares the
whole buffer and, above all, re-`build`s the whole program (entry resolution and
materialization of the full element tree). For one full-buffer parse of the 200-statement
workloads the breakdown is: `prepare` 0.04-0.13 ms, tokenize/parse of statements 0.13-0.55 ms,
clone of the completed set 0.03-0.12 ms, `build` 0.46-8.6 ms (chart-like: every bar inlines
the shared data list). Per streamed token the cost therefore grows with the program, and a
token-per-push stream is quadratic (table-like 200 statements: 7.0 s of parsing in total vs
2.5 ms for one batch parse; chart-like 200: 32 s).

Incremental parsing of completed statements (what D-003 anticipated) would remove only the
`prepare` + statement re-scan share, under 20% of a push, because `build` needs the whole
program. So no vendor patch; `PATCHES.md` is unchanged. Instead the SDK:
- parses lazily: `push` appends; one `Stream::push` per render covers everything received
  since the last one (and anything that reads the program parses first);
- renders at most once per frame interval while streaming, stretched to the last flush's cost
  when that is longer (main thread at most about half busy with streaming);
- skips the final parse on `finish` when it would equal the last one (no new text, no
  trailing `$name`).

Would change it: a vendored or upstream runtime with incremental `build` (per-statement
materialization cache), or measurements of real model streams showing the per-frame parse
over budget at typical sizes.

## D-015 Frame scheduler (M4)

One scheduled flush per view. Streamed text is paced (due one frame interval after the last
render; the first chunk after a quiet period renders at once); everything else (input, tool
replies, finish, set_program, patch) flushes at the next idle and replaces a later paced
flush. When mapped, a paced flush runs on the widget's frame clock (tick callback) with a
250 ms backstop timeout (a hidden window's clock stops); otherwise on a GLib timeout. Text is
never dropped: above `max_unparsed_bytes` (64 KiB) `push` parses before returning
(backpressure on the producer). `reset` and drop cancel the scheduled flush and query
wake-ups; `cancel` renders what was accepted. GTK test pumps wait for
`instrumentation::counters().scheduled_renders == 0`.

## D-016 Reconciler change analysis (M4)

The reconciler keeps no per-node copy of the tree any more; it indexes the tree it rendered
last by key and compares. An identical subtree with attached children is skipped as a whole
(stats `skipped`); otherwise own props decide `update`, and the child widget list (by
identity) decides `mount_children`. Containers move the fewest children (longest increasing
subsequence of current positions stays). Duplicate keys (only possible through map keys
written by the model) are renamed `~n` with a `renderer-key-collision` warning before
rendering. A `rebuild_all` option exists only as the benchmark baseline.

## D-017 Fuzz and differential oracles (M4)

- Stream fuzz (headless, SDK adapter + render tree): intermediate renders must equal the
  one-chunk parse of the same prefix; final tree and diagnostics must equal batch; final
  state equals batch after one normalization: a `$name` absent from the batch state with a
  null value is dropped (the store never deletes keys, like upstream `store.ts`; a prefix
  such as `$items = Query` is a state declaration for one chunk). Edit merges compare with
  the same edit on the batch path, not with a fresh batch of the merged text (the store
  keeps state the old program declared).
- Differential test against the pinned upstream `lang-core`: normalization rules are listed
  in `crates/openui-gtk-tests/tests/differential.rs`; only `key-order` (JS puts integer-like
  object keys first) was needed. One known semantic mismatch is allowlisted with its reason
  (per-parse reference summary vs a persistent runtime store, same cause as above).

## D-018 Limits: scan the text, prune the tree (M5)

- Statement count and bracket nesting are checked by a small incremental scanner over the
  incoming text (strings and escapes skipped) before the parser sees it, so a hostile stream is
  refused in O(chunk) and streaming one byte at a time costs the same as one push. A refused
  chunk cancels the stream; a refused `set_program`/`apply_patch` keeps the previous program.
- Render depth, node count and list size are enforced by pruning the render tree before any
  widget is built (`limits::prune`, one hook in `Session::render`), not inside widgets. Pruned
  parts become `null`, so factories see an ordinary, smaller tree.
- Evaluation work needed the runtime: patch 0002 makes `eval::MAX_STEPS` a per-runtime budget
  (`Runtime::set_max_steps`). Nested `@Each` over large ranges is otherwise quadratic.
- Hooks in `session.rs`/`view.rs` are a few marked lines (`M5 hook`) so the M4 rework could
  merge; the logic lives in `limits.rs` and `session/policy.rs`.

## D-019 Destructive tools: policy flag, deny by default (M5)

- `ToolOptions::destructive()` + `OpenUiView::set_confirm_handler`. Chosen over per-handler
  wrapping because a policy flag cannot be bypassed by registering a handler without the
  wrapper, and the default without a host UI is to refuse. The question is asked before the
  call takes a concurrency slot or starts its timeout.
- M6 added `with_confirmation` (handler wrapper) in parallel. Both stayed at first; D-022
  folds them into this one.

## D-020 Image cache and decoder safety (M5)

- The decode cache is keyed by the resolved source and consulted after the asking view's own
  policy, and rechecked against its byte/pixel limits; caches must never widen a policy.
- Pixel limits are checked from the header (`size-prepared`, `set_size(0, 0)` to stop the
  loader allocating) and bytes are written in 16 KiB pieces. Found by the pixel-bomb test, which
  was OOM-killed before the fix.

## D-021 Accessibility checks read AT-SPI, not GTK (M5)

- The a11y suite asserts on the tree libatspi reads over the session bus (what Orca reads), not
  on GTK accessible properties, because several GTK 4.14 properties are not exported as set
  (`hidden` state, label on links, column header roles). Decorative widgets therefore use the
  `none` role (construct-only) instead of `hidden`.
- Contrast is measured on rendered pixels, not computed from CSS, so theme and opacity layers
  are included.
- Dark-mode screenshots set the GTK dark preference as well as `Theme::Dark` (what a dark
  desktop does); `set_theme(Dark)` alone leaves stock controls on the GTK theme (documented in
  ACCESSIBILITY.md/LIMITATIONS.md).

## D-022 One confirmation API: the destructive policy flag (T6.5 follow-up)

- Two APIs confirmed destructive tools: M6's handler wrapper (`with_confirmation(handler,
  confirm)` with `Confirmation::approve/deny(reason)`, code `tool-denied`) and M5's policy flag
  (`ToolOptions::destructive()` + `OpenUiView::set_confirm_handler`, codes
  `tool-confirmation-required` / `tool-confirmation-denied`). They overlapped completely and
  differed in failure semantics, so hosts had to pick and tests had to know which.
- **Kept: the policy flag.** It denies by default (no handler set means no run), it is part of
  the tool's registration so a handler registered without the wrapper cannot skip it, the
  timeout and concurrency slot start only after approval, and one view-level handler serves
  every destructive tool (`ConfirmRequest.tool`/`args` tell them apart). Hosts write less code:
  one `.destructive()` per tool and one dialog per view.
- **Removed: `with_confirmation` and `Confirmation`** (no alias). The churn was three call sites
  (inventory, its GTK test, the Workbench dialog); an alias would have kept a second code path
  with a different error code. The `reason` string of `deny(reason)` is gone; the denial
  diagnostic names the tool. Hosts that need custom text keep it in their dialog
  (`inventory::confirmation_text`, `triage::confirmation_text`).
- The SDK frozen-API rule (API.md header) is met by this entry; the removal is listed under
  "M6 additions" in API.md with the migration.

## D-023 Third host: issue triage on its own SQLite tracker (T6.5)

- `examples/triage` is a separate crate with its own data (a seeded synthetic tracker of 30
  issues, comments and a change history), its own tools (`list_issues`, `get_issue`,
  `triage_summary`, `update_issue`, `add_comment`, `close_issue`) and its own authored programs;
  it shares nothing with `examples/inventory` but the public SDK API. SQLite (rusqlite, already
  in the tree for inventory) over a JSON file: transactions and CHECK constraints give the same
  before/after and failure guarantees as inventory with no new dependency.
- `get_issue` with an empty id answers `{found: false}` instead of an error, so a program can show
  a "pick an issue" placeholder before anything is chosen without a tool diagnostic.
- Closing is only possible through the destructive `close_issue` (`update_issue` refuses
  `closed`), so the confirmation cannot be bypassed through another tool.
- The Workbench registers the triage tools next to the inventory and system tools; the triage
  tracker lives next to the inventory database (`workbench::triage_path`) and "Reset demo
  database" restores both.

## D-024 MCP tool bridge for the runner: a hand-written stdio client

- `openui-gtk-run --mcp "COMMAND ARGS"` serves a `.oui` screen's tools from Model Context
  Protocol servers, so an exported screen gets real data with no code. The client lives in the
  runner crate (`mcp.rs`, no GTK; `mcp_bridge.rs`, the GTK side), not in the SDK: the SDK stays
  transport-free and any host can do the same with `register_tool_with`.
- **Hand-written, not `rmcp`.** The official Rust SDK (`rmcp` 3.13.0, checked with `cargo info`
  on 2026-12-12) needs a tokio runtime for its child-process client (`transport-child-process` =
  `client` + `tokio/process` + `tokio-util` codecs) and pulls in, depending on features,
  `futures`, `process-wrap`, `thiserror`, `tracing`, `schemars`, `chrono`, `uuid` and more. The
  runner is a GTK main-loop program with no async runtime; the subset it needs (stdio framing,
  `initialize`, `notifications/initialized`, paginated `tools/list`, `tools/call`, `ping`,
  `notifications/cancelled`) is about 600 lines over `serde_json` and std threads, with the one
  new direct dependency `futures-channel` (already in the tree through glib) for one-shot
  answers into `glib::MainContext::spawn_local`. Smaller and easier to audit; the cost is that
  newer protocol features (resources, prompts, sampling, elicitation, Streamable HTTP, OAuth) are
  not available, and server-to-client requests other than `ping` get "method not found".
- **Protocol version** `2025-06-18` is requested (structured tool output, tool annotations);
  `2025-11-25`, `2025-03-26` and `2024-11-05` answers are accepted, anything else is an error.
- **Threads.** One writer thread owns stdin and drains a bounded queue (64; a full queue fails
  the call with `mcp-busy` rather than blocking the main loop), one reader thread parses
  newline-delimited messages with an 8 MiB limit (a longer message is discarded; its `id`,
  read from the first bytes, fails that call with `mcp-payload-too-large`), one stderr thread
  keeps redacted lines. EOF fails every pending call (`mcp-server-exited`).
- **Mapping.** Only tools the program references are registered (`program_tools`), narrowed by
  `--mcp-allow`; `inputSchema` becomes `with_input_schema` (the SDK checks its subset and
  ignores other keywords); the call sites decide `queries_only` / `mutations_only` (both when
  both are used); results prefer `structuredContent`, else a single JSON text content, else
  the text; `isError` becomes `ToolError` `mcp-tool-error`. Calls the view abandons
  (`ToolResponder::is_cancelled`, polled every 50 ms while a call is in flight) are cancelled on
  the server.
- **Destructive.** `destructiveHint: true`, or the exporter's destructive-name heuristic, on a
  tool not marked `readOnlyHint: true`. The MCP default for an unannotated tool would be
  "destructive" (`destructiveHint` defaults to true when `readOnlyHint` is false); following
  that would put a dialog in front of every unannotated mutation such as `restock_item`, so the
  runner uses the explicit hint plus the name list instead. This is a judgment call documented
  in SECURITY.md.
- **Collisions** between servers on a referenced tool are an error at start (exit 1), never a
  silent pick; overlaps on tools the program does not use are ignored.
- **Connecting before GTK starts.** Servers are started and listed before the window opens
  (blocking, 10 s handshake timeout each), so a broken server is a clear command-line error
  rather than an empty window.
- **Generated Rust apps** only get a README paragraph pointing at `openui-gtk-run --mcp`: an
  MCP client inside every exported project would add a dependency on the unpublished runner
  crate.

## D-025 The patched parser becomes our own crate, `openui-gtk-lang` (0.2.0)

Context: `openui-gtk` could not go to crates.io. Its parser/runtime is wenod's `openui-lang`
0.1.1 with four additive patches (`crates/openui-gtk-lang/PATCHES.md`); a published crate
cannot depend on a path, and crates.io's `openui-lang` 0.1.1 lacks the patches. The embedded
library specs also lived outside the crate directory.

Decision:
- The fork moves from `vendor/openui-lang` to `crates/openui-gtk-lang` and is renamed
  `openui-gtk-lang` 0.2.0. wenod's MIT `LICENSE`, Thesys' `LICENSE-openui`, the original README
  (`README-upstream.md`), the patch files and `PATCHES.md` ship inside the crate; its README and
  `Cargo.toml` name the original author and repository first.
- The workspace depends on it as `openui-lang = { package = "openui-gtk-lang", ... }`, so no
  source line changes (`openui_lang::` everywhere) and a later switch back to upstream (if the
  patches are merged there) is a one-line change.
- The four spec files `openui-gtk` embeds move into `crates/openui-gtk/specs/`; `specs/intelligent-ui`
  and `specs/openui-default` stay as symlinks, so scripts, hashes and docs keep their paths.
- Both crates are versioned 0.2.0 with the workspace. Publish order: `openui-gtk-lang`, then
  `openui-gtk` (`cargo publish --workspace --dry-run` checks both together; RELEASING.md).
- Not published from here: publishing needs the owner's crates.io account (NOTES.md).

Rejected: upstreaming the patches first (not in our control before the deadline); publishing
the fork under the original name (not ours to take); `[lib] name = "openui_lang"` on the fork
(two crates.io crates would then share one library name, which confuses readers of docs.rs).
