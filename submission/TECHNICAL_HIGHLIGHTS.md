# Technical highlights

## 1. A real GTK citizen, not a canvas

Each OpenUI component maps to a GTK widget or a small custom widget on GTK primitives
(`docs/ARCHITECTURE.md`): `Input` → `GtkEntry`, `Select` → `GtkDropDown`, `Table` →
`GtkColumnView` with virtualized rows and component cells, `Slider` → `GtkScale`,
`DatePicker` → `GtkCalendar` in a popover, layout → `OpenUiLayout`, a custom container with
height-for-width `measure`/`size_allocate` (flex, wrap, responsive grid). Charts, SVG shapes,
math and images are drawn with Cairo and Pango. The result inherits GTK's keyboard handling,
input methods, AT-SPI accessibility, theming and RTL. The SDK is a library: any existing GTK4
app embeds one `OpenUiView` widget (`examples/hello` is 34 lines); three example hosts
(inventory, issue triage, `/proc`) use the same public API with their own tools.

## 2. Identity-preserving streaming

- Keys come from statement identity and occurrence path (`@root/children/@searchBox`), never
  from text hashes (D-004). A widget keeps its key as long as its statement does.
- The reconciler compares each render with the last one: identical subtrees are skipped,
  props update in place, children move by longest increasing subsequence, a widget is
  replaced only when its type changes (D-016).
- Tested: entry text, caret, selection and focus across chunks, finish, patches and theme
  changes; scroll positions; open popovers and drop-downs; a slider dragged with xdotool while
  the program streams; Table row selection; Timers (`gtk_stream`, 51 checks).
- Fuzzed: 141 programs × 72 seeds × 8 split strategies (byte cuts inside UTF-8 characters
  included): every intermediate render must equal a one-shot parse of the same prefix
  (10,153 runs, 0 failures, `scripts/fuzz.sh`).

## 3. Measured performance

`scripts/bench.sh` replays generated programs at burst speed and at 60 tokens/s through a
real GTK window and compares the keyed SDK with a rebuild-everything baseline. At 200
statements: p95 apply 1.47 ms vs 8.21 ms (flat), 0 vs 1,207 missed frames at 60 tokens/s.
The parser cost at 2,000 statements is reported, not hidden (`docs/BENCH.md`).

## 4. Correctness against upstream, not just fixtures

- 59/59 L1 fixtures and 12/12 L2 interactions on the runtime API **and** through real GTK
  signals (with a negative control proving the runner can fail).
- Differential test against the pinned upstream `@openuidev/lang-core` 1.3.0: 7,474 states,
  0 new semantic mismatches, 10 known ones allowlisted with their reason.
- All 59 Intelligent UI library functions ported to pure Rust and checked against 6,989
  goldens generated from the upstream TypeScript (0 differ; 3 lone-surrogate cases skipped),
  with ports of V8's date parser and of V8's TimSort where JavaScript's exact behaviour shows.
  The 14 language built-ins match 1,172 more.
- The system prompt generator is byte-identical to upstream `generateSystemPrompt` on 30
  goldens.

## 5. Host-controlled effects

`Query` and `Mutation` reach only registered tools. Options per tool: timeout, concurrency
limit, JSON Schema subset for arguments, query-only or mutation-only, destructive (needs the
host's confirmation, denied by default). Replies after reset or cancel are dropped. Limits on
source size, statements, nesting, evaluation steps, nodes, depth, list items, image bytes and
pixels keep the last good UI and report a diagnostic. Model colors become CSS classes from
parsed numbers only; markup is escaped; secrets are redacted from diagnostics.

- **Export and use.** A generated screen leaves the Workbench as a `.oui` file that
  `openui-gtk-run` opens in its own window (missing tools reported, never a crash), or as a
  ready Cargo project: template-generated, the program only ever a string literal (escaping
  checked by compiling a `rustc` probe), one typed stub per tool, destructive mutations behind
  a confirmation. Tested: 9/9 recordings round-trip with equal render trees; generated projects
  build offline and open a window.
- **MCP tool bridge.** `openui-gtk-run screen.oui --mcp "COMMAND"` connects the exported screen
  to any stdio MCP server: a hand-written JSON-RPC client (no async runtime; bounded queues,
  8 MiB message cap, cancellation, crash and timeout handling) maps MCP `inputSchema`,
  annotations and `structuredContent` onto the SDK tool policy. The server is chosen by the
  person running the command, never by the model; only referenced tools are reachable.

## 6. Tooling a judge can run

`./scripts/test-all.sh` (one command, all suites, GTK under Xvfb), `./scripts/fuzz.sh`,
`./scripts/bench.sh`, `./scripts/package.sh`, `./scripts/capture-demo.sh` (the demo video is
recorded from the real Workbench on a private Xvfb with real X11 input) and
`scripts/evidence-manifest.py` (every published number with the file it came from).

## How it compares (checked 2026-12-11, other projects' claims are self-reported)

| Project | Stack | Approach | Notes |
| --- | --- | --- | --- |
| **openui-gtk** (this) | Rust, GTK4 + libadwaita | platform toolkit widgets, embeddable SDK | Intelligent UI library (52 components): 48 full; 59/59 L1, 12/12 L2 native; parser is the vendored `openui-lang` port |
| openui-qt | Python, PySide6 | Qt widgets | claims 59/59 L1 and 12/12 L2 |
| openui-weaver | Rust | draws its own pixels on Wayland/X11, no toolkit | claims 71/71 fixtures and 62 of the default library's 82 components; more commits and a wider component target than this project |
| openui-gpui (two repos) | Rust, GPUI | Zed's GPU UI framework | published crates |

Where openui-gtk is different: it is the GTK/GNOME renderer (no other found on GitHub or
crates.io), it uses the toolkit's own widgets, so accessibility, input methods and theming come
from GTK and are tested through AT-SPI and real X11 input, and it ships as an SDK for existing
GTK4 applications rather than a standalone viewer. Where others are ahead: openui-weaver
targets the larger default library; this project targets the Intelligent UI library only.
