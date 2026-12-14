# Coverage

Source of truth: `artifacts/coverage.json` (regenerate the inventory with
`cargo run -p openui-gtk-tests --bin spec-inventory`; it keeps statuses, tests and notes of
entries that still exist). A status is `full` only with the tests named in the ledger, `partial`
with the exact limitation, `missing` with nothing implemented.

## Summary (0.1.0)

Counts from `artifacts/coverage.json` (pinned upstream `1d57534`, OpenUI Lang 1.1, Intelligent UI
LibrarySpec). A status is `full` only when the tests named in the ledger cover it.

| Kind | Total | Full | Partial | Missing |
| --- | ---: | ---: | ---: | ---: |
| Components | 52 | 48 | 2 | 2 |
| Component props | 214 | 206 | 3 | 5 |
| Library functions | 59 | 56 | 3 | 0 |
| Library actions | 0 | - | - | - |
| Built-in actions | 5 | 5 | 0 | 0 |
| Reserved forms (`Query`, `Mutation`, `Action`) | 3 | 3 | 0 | 0 |
| Language built-in functions | 14 | 14 | 0 | 0 |

The 14 language built-in functions (`@Count`, `@First`, `@Last`, `@Sum`, `@Avg`, `@Min`, `@Max`,
`@Filter`, `@Sort`, `@Round`, `@Abs`, `@Floor`, `@Ceil`, `@Each`) are implemented by the vendored
runtime (`crates/openui-gtk-lang/src/builtins.rs`) and checked against 1,172 goldens generated from the
pinned upstream evaluator (`scripts/gen-builtin-goldens.cjs`, `tests/fixtures/local/builtins/`,
run by `crates/openui-gtk/tests/functions_golden.rs::builtin_goldens_match_the_upstream_evaluator`):
empty, null and mixed-type lists, NaN and negative zero, every `@Filter` operator, `@Sort` on mixed
keys and stability (V8's TimSort, ported), nested `@Each`, plus seeded random lists up to 1,567
items. All 1,172 match; the 58 that differed before M8 were fixed by vendor patch 0003.

### All components

Generated from the ledger (`props` = full props / declared props).

| Component | Group | Status | Native widget | Props | Limitation |
| --- | --- | --- | --- | --- | --- |
| `Col` | Layout | full | OpenUiLayout (flex column) | 3/3 |  |
| `Row` | Layout | full | OpenUiLayout (flex row) | 5/5 |  |
| `Box` | Layout | full | OpenUiLayout (flex, row or col) | 13/13 |  |
| `Grid` | Layout | full | OpenUiLayout (grid mode) | 4/4 |  |
| `Card` | Layout | full | OpenUiLayout + .openui-card | 4/4 |  |
| `Carousel` | Layout | full | GtkOverlay + GtkScrolledWindow + focusable item frames | 3/3 |  |
| `Popover` | Layout | full | GtkMenuButton + GtkPopover | 2/2 |  |
| `Divider` | Layout | full | GtkSeparator | 0/0 |  |
| `Spacer` | Layout | full | GtkBox (.openui-spacer, grows) | 0/0 |  |
| `Title` | Text | full | GtkLabel (heading role, level by size) | 3/3 |  |
| `Text` | Text | full | GtkLabel (Pango markup from escaped inline Markdown) or wrap row for node lists | 8/8 |  |
| `Caption` | Text | full | GtkLabel | 2/2 |  |
| `Label` | Text | full | GtkLabel | 1/1 |  |
| `Badge` | Text | full | GtkBox [GtkImage, GtkLabel] | 3/3 |  |
| `Link` | Text | full | GtkLinkButton (http/https only) | 2/2 |  |
| `List` | Text | full | GtkBox rows with a size-grouped marker column | 3/3 |  |
| `ListItem` | Text | full | GtkBox (title, description, children) | 4/4 |  |
| `Markdown` | Text | full | GtkBox of GtkLabel/GtkGrid blocks (pulldown-cmark) | 1/1 |  |
| `Quote` | Text | full | GtkBox (side rule, inline md text, cite) | 2/2 |  |
| `Code` | Text | full | GtkBox [header, GtkScrolledWindow > selectable monospace GtkLabel] | 2/2 |  |
| `Math` | Text | partial | GtkDrawingArea (Pango + Cairo TeX layout) | 0/2 | Native TeX subset, not KaTeX (so partial): KaTeX 0.16.44 (the version upstream renders with) knows 925 commands that render on their own; 754 of them are typeset here, the other 171 draw as red TeX source and are named in the tooltip (size switches \tiny..\Huge, \colorbox/\fcolorbox, \llap/\rlap/\clap, harpoon and hook extensible arrows, \overgroup/\underbracket-style wide accents, the mathtools colon family, the Khan Academy color names, macro definitions such as \newcommand). The 444-entry symbol table is generated from KaTeX (scripts/gen-katex-symbols.cjs); on top: fractions and binomials, radicals with index, scripts, big operators with display limits, \left/\middle/\right stretchy delimiters, matrix/pmatrix/bmatrix/vmatrix/cases/aligned/array, \substack, \overset/\underset/\stackrel, \overbrace/\underbrace with labels, \xrightarrow-style arrows as wide as their labels, \not, \cancel/\bcancel/\xcancel/\sout, \phantom/\hphantom/\vphantom/\smash, \mathrel-style class commands, \text/\mathrm/\mathbf/\mathbb/\mathcal/\mathfrak/\operatorname(*) and the old \rm/\bf/\it/\cal switches, 16 accents, spacing, \color/\textcolor and KaTeX's \red-style color macros, bra-ket. \href, \url, \includegraphics and \htmlClass/Id/Style/Data show only their red name, as KaTeX does with upstream's trust: false. Input over 4,000 characters or nesting 48 deep shows as source. Glyphs come from the system serif font, so spacing and sizes are close to but not identical to KaTeX. |
| `Button` | Inputs | full | GtkButton (suggested/destructive/flat + scoped CSS), Box[Image, Label] | 8/8 |  |
| `IconButton` | Inputs | full | circular GtkButton with a Lucide symbolic paintable, tooltip and accessible label | 4/4 |  |
| `Pressable` | Inputs | full | GtkButton with a vertical Box of the child nodes | 6/6 |  |
| `Input` | Inputs | full | GtkEntry in a labelled field frame (label, required mark, error line) | 5/5 |  |
| `TextArea` | Inputs | full | GtkTextView in a GtkScrolledWindow with a placeholder overlay | 5/5 |  |
| `Select` | Inputs | full | GtkDropDown over a GtkStringList with a placeholder overlay | 5/5 |  |
| `SegmentedControl` | Inputs | full | linked, grouped GtkToggleButtons (radio-group role) | 3/3 |  |
| `Slider` | Inputs | full | GtkScale with a header readout and marks | 7/7 |  |
| `Checkbox` | Inputs | full | GtkCheckButton with a Label and a required star | 4/4 |  |
| `RadioGroup` | Inputs | full | grouped GtkCheckButtons (list) or GtkToggleButtons (pills, cards) in a field frame | 5/5 |  |
| `DatePicker` | Inputs | full | GtkMenuButton + GtkPopover[GtkCalendar] in a field frame | 5/5 |  |
| `Timer` | Inputs | full | clock label + Start/Pause/Resume and Reset buttons, 1 s glib timeout | 2/2 |  |
| `Form` | Inputs | full | vertical GtkBox with the form accessible role | 1/1 |  |
| `Image` | Media and data | partial | GtkDrawingArea (Cairo, gdk-pixbuf) | 4/5 | Partial by design: http(s) images load only through a host fetcher (ImagePolicy::with_http_fetcher), never from the SDK itself; without one a web URL shows the empty photo placeholder, while upstream loads web URLs directly. data: URIs load by default; local files only under a host asset directory. Byte, pixel (checked before decoding) and time limits. A shimmer band sweeps while a fetch is pending (still with GTK animations off, as upstream under reduced motion). cover/contain, radius tokens or pixels, aspectRatio 0.2-5 (default 1.5), alt as the accessible label. |
| `Icon` | Media and data | full | GtkImage showing a Lucide symbolic paintable (Cairo, Lucide 0.575 path data) | 3/3 |  |
| `Table` | Media and data | full | GtkColumnView | 2/2 |  |
| `Chart` | Media and data | full | GtkDrawingArea (Cairo) + legend FlowBox + Revealer data table | 7/7 |  |
| `YouTube` | Media and data | missing | placeholder card | 0/2 | Not embedded: playback needs a web view, which this renderer does not use. A native card shows the title and, for a valid video id or URL, an 'Open video' button that sends the watch URL to the host as open_url. |
| `Flashcard` | Play | full | GtkToggleButton + GtkStack | 3/3 |  |
| `Celebration` | Play | full | zero-size widget drawing over its window | 1/1 |  |
| `Svg` | Drawing | full | GtkDrawingArea (Cairo) | 5/5 |  |
| `Circle` | Drawing | full | drawn by its Svg (Cairo); standalone 160x160 drawing outside one | 7/7 |  |
| `Ellipse` | Drawing | full | drawn by its Svg (Cairo); standalone 160x160 drawing outside one | 8/8 |  |
| `Rect` | Drawing | full | drawn by its Svg (Cairo); standalone 160x160 drawing outside one | 9/9 |  |
| `Line` | Drawing | full | drawn by its Svg (Cairo); standalone 160x160 drawing outside one | 7/7 |  |
| `Path` | Drawing | full | drawn by its Svg (Cairo); standalone 160x160 drawing outside one | 5/5 |  |
| `Polyline` | Drawing | full | drawn by its Svg (Cairo); standalone 160x160 drawing outside one | 5/5 |  |
| `Polygon` | Drawing | full | drawn by its Svg (Cairo); standalone 160x160 drawing outside one | 5/5 |  |
| `SvgText` | Drawing | full | drawn by its Svg (Cairo); standalone 160x160 drawing outside one | 7/7 |  |
| `G` | Drawing | full | drawn by its Svg (Cairo); standalone 160x160 drawing outside one | 3/3 |  |
| `HtmlView` | Drawing | missing | none (SDK fallback placeholder) | 0/3 | Not rendered: HTML and JavaScript need a web view, which this renderer forbids. No factory is registered, so the SDK shows its visible "Unsupported component" placeholder and reports renderer-unknown-component; the HTML is never displayed or executed. |


## Library functions (59 declared by the pinned Intelligent UI LibrarySpec)

**56 full, 3 partial, 0 missing.** All 59 are implemented in pure Rust (`crates/openui-gtk/src/functions/`, no GTK types) and wired through `Runtime::set_functions`, so they work in every rendered view: `Library::intelligent_ui()` includes them.

### How they are checked

- Reference: the pinned upstream TypeScript implementation (`thesysdev/openui` at the commit in
  `UPSTREAM.md`, `packages/libraries/intelligent-ui/src/lib/functions`), run through the real
  OpenUI Lang parser and evaluator with node. `scripts/gen-function-goldens.cjs` writes
  `tests/fixtures/local/functions/goldens.json` (one program per case with its value, runtime
  errors and parse error codes), plus the probe `library.json` and the currency table. Re-running
  it gives a byte-identical file.
- `crates/openui-gtk/tests/functions_golden.rs` runs every case through the pinned Rust runtime
  with our functions and compares value (including object key order), runtime error messages and
  parse error codes. Result file: `artifacts/test-results/functions-goldens.json`.
- Cases (6,989): hand-written edge cases for every function (collections, dot paths, numeric ops,
  aggregates, dates with a fixed clock and America/New_York incl. DST edges, text and Unicode,
  null/missing/wrong-type arguments for all 59, composed calls) plus seeded fuzz (mulberry32,
  seed 20261211: Format, Pow, Payment, Convert, Allocate, dates, data functions); since M8 also
  Infinity, -Infinity and NaN in every argument position of all 59 (made in a program by
  overflowing `@Stats`), sums that overflow, and 1,199 date strings (about 130 hand-written legacy
  forms plus seed 20261213 random token strings and plausible shapes).
- Non-determinism: `@Now`, `@Today` and timestamps read a clock and time zone from `FunctionEnv`;
  `@Random`, `@Pick`, `@Shuffle` read its random source. Goldens fix the clock (2026-12-11T21:30:45.123Z
  unless a case sets one) and replay a cycling list for `Math.random` on the TypeScript side and
  through `FunctionEnv::with_random` on the Rust side. The system random source is tested by
  invariants (range, integers, permutation, coverage). No equality is faked.
- Runtime tests without GTK (`crates/openui-gtk/src/functions/tests.rs`): one rendered program per
  family through the runtime adapter, the spec is covered exactly, injected clock/zone/random,
  error and limit messages of the function layer, Unicode.

### Known limitations (exact)

- **Non-finite numbers**: results cross the function layer as JSON, which has no Infinity or NaN;
  they travel as marker strings that carry a per-process random token (model text cannot forge
  one) and become numbers again in the runtime, so an overflowing `@Stats` mean is Infinity and
  reads as `Infinity`, `∞` or `null` exactly where JavaScript does. The plain JSON API
  (`functions::call`) still writes null, as `JSON.stringify`.
- **Date text**: read by a port of V8's date parser (ES5 ISO forms, then the legacy fallback:
  month and weekday names, M/D/Y, time zone names and offsets, parentheses, AM/PM, two-digit
  years, a lone number as January 2001). Lists and objects as dates are coerced like JS.
- **UTF-16**: cutting a surrogate pair gives a lone surrogate in JS; Rust text reads U+FFFD.
  Affects `Slice`, `Pad` (multi-unit fill), `Split` with an empty separator (3 goldens skipped,
  listed in the result file). The only remaining partial functions.
- **Locale**: `Format` and `Plural` are en-US only, as upstream (`LOCALE = "en-US"`), with ICU 78
  rules and data taken from Node 24.
- **Math**: `Pow` and `Payment` use the platform `powf`; no difference found on 450 cases.
- **Time zone**: the system zone comes from GLib (`TZ` or the system setting); hosts can inject
  another through `FunctionEnv::with_utc_offset`. The goldens run in America/New_York from GLib's
  IANA data up to 2100 and the current US rule after it: GLib stops applying DST around year
  3000, while ICU (and so JS) applies the rule forever, so dates that far out may differ by an
  hour with the system zone.

### Per function

| Family | Function | Status | Golden cases | Limitation (see above) |
| --- | --- | --- | --- | --- |
| Lists | `@Append` | full | 34 | - |
| Lists | `@Prepend` | full | 24 | - |
| Lists | `@Concat` | full | 26 | - |
| Lists | `@Remove` | full | 45 | - |
| Lists | `@RemoveAt` | full | 30 | - |
| Lists | `@Update` | full | 52 | - |
| Lists | `@Toggle` | full | 34 | - |
| Lists | `@Includes` | full | 40 | - |
| Lists | `@Find` | full | 42 | - |
| Lists | `@IndexOf` | full | 33 | - |
| Lists | `@Take` | full | 30 | - |
| Lists | `@Slice` | partial | 43 | UTF-16 |
| Lists | `@Unique` | full | 27 | - |
| Lists | `@Reverse` | full | 20 | - |
| Lists | `@Range` | full | 126 | - |
| Lists | `@Pick` | full | 19 | injected random source |
| Lists | `@Shuffle` | full | 19 | injected random source |
| Lists | `@Flatten` | full | 22 | - |
| Lists | `@Chunk` | full | 30 | - |
| Numbers | `@Pow` | full | 239 | platform powf |
| Numbers | `@Sqrt` | full | 25 | - |
| Numbers | `@Random` | full | 39 | injected random source |
| Numbers | `@Clamp` | full | 34 | - |
| Numbers | `@Percent` | full | 110 | - |
| Numbers | `@Lerp` | full | 114 | - |
| Numbers | `@Allocate` | full | 198 | - |
| Numbers | `@Payment` | full | 238 | platform powf |
| Numbers | `@Convert` | full | 362 | - |
| Text | `@Format` | full | 624 | en-US, ICU 78 |
| Text | `@Join` | full | 38 | - |
| Text | `@Plural` | full | 98 | en-US, ICU 78 |
| Text | `@Pad` | partial | 43 | UTF-16 |
| Text | `@Upper` | full | 28 | Unicode version |
| Text | `@Lower` | full | 25 | Unicode version |
| Text | `@Trim` | full | 26 | - |
| Text | `@Capitalize` | full | 39 | - |
| Text | `@Split` | partial | 33 | UTF-16 |
| Text | `@Replace` | full | 36 | - |
| Text | `@Duration` | full | 143 | - |
| Text | `@Default` | full | 38 | - |
| Color | `@MixColor` | full | 143 | - |
| Dates | `@Now` | full | 15 | injected clock |
| Dates | `@Today` | full | 20 | injected clock and zone |
| Dates | `@FormatDate` | full | 1717 | - |
| Dates | `@AddDays` | full | 195 | - |
| Dates | `@AddMonths` | full | 165 | - |
| Dates | `@DaysBetween` | full | 157 | - |
| Dates | `@MonthsBetween` | full | 161 | - |
| Dates | `@StartOf` | full | 187 | - |
| Data | `@GroupBy` | full | 96 | - |
| Data | `@Pivot` | full | 87 | - |
| Data | `@Top` | full | 86 | - |
| Data | `@Between` | full | 98 | - |
| Data | `@Bucket` | full | 109 | - |
| Data | `@Cumulative` | full | 112 | - |
| Data | `@MovingAvg` | full | 121 | - |
| Data | `@Change` | full | 34 | - |
| Data | `@Histogram` | full | 130 | - |
| Data | `@Stats` | full | 109 | - |

Full notes per function are in `artifacts/coverage.json`.

## Forms, actions, queries and mutations (M2)

| Entry | Status | Limitation |
| --- | --- | --- |
| `Input`, `TextArea`, `Select`, `SegmentedControl`, `Slider`, `RadioGroup`, `DatePicker`, `Timer`, `Form` | full | IME preedit is not asserted directly (committed input-method text is, via xdotool) |
| `Button`, `IconButton` | full | `icon`: any Lucide 0.575 name (the shared set in `widgets/data/icon.rs`) |
| `Pressable` | full | `background`: tokens or a CSS color validated into a generated rule (never raw model CSS); `radius`: tokens, pixels or a CSS length |
| `Checkbox` | full | inside a `Form` with `required`, a decorative `*` follows the label and the check reports the accessible Required state |
| `@Set`, `@Reset`, `@Run`, `@ToAssistant`, `@OpenUrl` | full | - |
| `Query`, `Mutation`, `Action` | full | - |

Tests: `gtk_forms` (signal level, 97 checks), `gtk_l2_native` (the 12 pinned L2 cases through
real widgets), `gtk_walkthrough` (real X11 keyboard and mouse via xdotool), `gtk_forms_gallery`
(screenshots), `bindings.rs` unit tests. Results in `artifacts/test-results/`.

## Data, media and drawing components (M3)

Checked by unit tests in `crates/openui-gtk/src/widgets/data/` (pure logic, no display) and by
`crates/openui-gtk-tests/tests/gtk_data_widgets.rs` (real widgets under `xvfb-run`, results in
`artifacts/test-results/gtk-data-widgets.json`, screenshots in light and dark in
`artifacts/screenshots/data/`). Exact notes and test references per entry are in
`artifacts/coverage.json`.

| Component | Status | Native widget | Limitation |
| --- | --- | --- | --- |
| `Table` | full | GtkColumnView | number-column header alignment is best-effort |
| `Chart` | full | DrawingArea (Cairo) + legend + data table | - |
| `Svg` | full | DrawingArea (Cairo) | - |
| `Circle`, `Ellipse`, `Rect`, `Line`, `Path`, `Polyline`, `Polygon`, `SvgText`, `G` | full | drawn by `Svg` (standalone 160×160 outside one) | - |
| `Markdown` | full | Box of labels/grids (pulldown-cmark) | images show alt text |
| `Math` | partial (`tex`, `inline` partial) | DrawingArea (Pango + Cairo) | native TeX layout, not KaTeX: 754 of KaTeX's 925 commands typeset, the rest drawn as red source and named |
| `Image` | partial (`src` partial) | DrawingArea (Cairo, gdk-pixbuf) | web URLs load only through a host fetcher (`ImagePolicy`), by design; loading shimmer while a fetch is pending |
| `Icon` | full | GtkImage with a Lucide symbolic paintable | - |
| `Flashcard` | full | ToggleButton + Stack | 2D rotate transition instead of a 3D flip |
| `Celebration` | full | zero-size widget drawing over the window | - |
| `YouTube` | missing | placeholder card | needs a web view (forbidden); "Open video" sends `open_url` |
| `HtmlView` | missing | SDK fallback placeholder | needs a web view (forbidden); no factory, HTML never shown or run |
