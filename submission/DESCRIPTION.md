# Description

## Short (about 50 words)

openui-gtk is a Rust SDK that renders OpenUI Lang inside any GTK4 app as real native widgets.
It streams model output into GtkEntry, GtkDropDown, GtkColumnView and Cairo charts, keeps
every widget alive while new statements arrive, and calls only the tools the host allows.
59/59 conformance, 12/12 interactions through real GTK widgets.

## Long

**What it is.** A renderer for a stack that had none: GTK4 and libadwaita, the toolkit of the
GNOME desktop. A GTK application embeds one `OpenUiView`, gives it a component library (the
pinned OpenUI Intelligent UI LibrarySpec or its own), registers the tools a program may call,
and pushes model text as it streams. openui-gtk turns it into native widgets: entries, drop-downs,
toggle groups, scales, a `GtkColumnView` table, Cairo-drawn charts and SVG shapes, Markdown as
native labels, Lucide icons. No web view, no HTML, nothing from the model is executed as code.

**Why native matters.** Because the widgets are GTK's own, the generated UI gets what every
GTK app gets: keyboard navigation, input methods, the AT-SPI accessibility tree, system dark
mode and high contrast, right-to-left layout. These are tested, not assumed: an AT-SPI suite
reads roles, names and relations; a walkthrough drives forms with real X11 keyboard and mouse
events.

**Streaming quality.** Every render is reconciled by key (statement identity, never text
hashes) against the last one. Unchanged subtrees are skipped, props update in place, children
move minimally. A `GtkEntry` the user is typing in stays the same object while siblings stream
in, so text, caret, selection and focus survive; so do scroll positions, open popovers, slider
drags and table row selection. A frame-paced scheduler parses at most once per frame and
applies backpressure. A 10,153-run seeded fuzz checks every intermediate render against a
one-shot parse of the same prefix: 0 failures.

**Spec coverage.** Pinned to thesysdev/openui `1d57534`: 59/59 L1 conformance fixtures, the 12
L2 interaction cases both on the runtime API and through real GTK widgets, 48 of 52 components
full (2 partial, 2 web-only components deliberately not rendered), 206 of 214 props full, all 59
library functions in pure Rust and the 14 language built-ins checked against 8,161 goldens
generated from the upstream TypeScript (0 differ), and a differential test against upstream lang-core over 7,474 states with 0 new
mismatches. The coverage ledger lists every entry with the tests behind it, including what is
partial or missing and why.

**The Workbench.** A libadwaita showcase: replays of authored fixtures (clearly labelled as
not model output) through the same push path as live mode, the source as it streams, the
generated surface, and an inspector with each node's GType, key, source statement, state,
tool calls with timings and render metrics. A local SQLite inventory shows Query and Mutation
doing real work: restock an item and the list, the summary, the dashboard table and the chart
all read the new stock. A second host, a SQLite issue tracker, uses the same SDK API with its
own tools, and closing an issue asks the person first.

**Export and use.** A screen generated in the Workbench can leave it: Save program (.oui)
writes the program with its provenance, and `openui-gtk-run screen.oui` opens it as its own
native window; Export as Rust app writes a Cargo project with the program embedded and a typed
stub per tool to connect to real data. Every recording round-trips with an identical render
tree, and the generated projects build and run in the test suite.

- **Real data with zero code:** `openui-gtk-run screen.oui --mcp "inventory-mcp --db stock.sqlite"`
  serves the screen's tools from any stdio MCP server the user picks. Only the tools the
  program references are exposed, under the same schema, kind, timeout and confirmation policy
  (destructive tools ask first, deny by default); tested against a real SQLite-backed server
  through real widgets, with the database checked before and after.

**Honest status.** No live model was called for this entry (no budget for API calls); the
OpenAI-compatible SSE transport is tested against local mock servers, and every demo is an
offline replay. The parser/runtime is the MIT `openui-lang` Rust port, vendored with two small
additive patches; the renderer, reconciler, widgets, functions, tooling and tests are this
project. Tested on Ubuntu 24.04 with GTK 4.14.5 and libadwaita 1.5.0.
