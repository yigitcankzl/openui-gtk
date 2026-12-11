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
| Components | 52 | 46 | 4 | 2 |
| Component props | 214 | 199 | 10 | 5 |
| Library functions | 59 | 45 | 14 | 0 |
| Library actions | 0 | - | - | - |
| Built-in actions | 5 | 5 | 0 | 0 |
| Reserved forms (`Query`, `Mutation`, `Action`) | 3 | 3 | 0 | 0 |
| Language built-in functions | 14 | 0 | 0 | 14 |

The 14 language built-in functions (`@Count`, `@First`, `@Last`, `@Sum`, `@Avg`, `@Min`, `@Max`,
`@Filter`, `@Sort`, `@Round`, `@Abs`, `@Floor`, `@Ceil`, `@Each`) are implemented by the vendored
runtime (`vendor/openui-lang/src/builtins.rs`); `@Each` and `@Count` drive the demo programs, and `@Count`,
`@Filter` and `@Sort` appear in the pinned conformance fixtures. No per-function tests are
attached to them yet, so the ledger keeps them `missing` rather than claim coverage.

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
| `Math` | Text | partial | GtkDrawingArea (Pango + Cairo TeX layout) | 0/2 | Native TeX subset, not KaTeX: fractions (frac/dfrac/tfrac/binom), radicals with index, sub/superscripts, Greek, ~150 symbols, big operators with display limits, \left/\right stretchy delimiters drawn with Cairo, matrix/pmatrix/bmatrix/vmatrix/cases/aligned/array, \text/\mathrm/\mathbf/\mathbb/\mathcal/\operatorname, accents, spacing, \color. Unsupported commands draw as red TeX source and are named in the tooltip; input over 4,000 characters or nesting 48 deep shows as source. Glyphs come from the system serif font, so spacing and sizes are close to but not identical to KaTeX. |
| `Button` | Inputs | full | GtkButton (suggested/destructive/flat + scoped CSS), Box[Image, Label] | 8/8 |  |
| `IconButton` | Inputs | full | circular GtkButton with a Lucide symbolic paintable, tooltip and accessible label | 4/4 |  |
| `Pressable` | Inputs | partial | GtkButton with a vertical Box of the child nodes | 4/6 | background accepts the library color tokens only (free CSS colors are ignored by design); a numeric radius maps to the nearest radius token. |
| `Input` | Inputs | full | GtkEntry in a labelled field frame (label, required mark, error line) | 5/5 |  |
| `TextArea` | Inputs | full | GtkTextView in a GtkScrolledWindow with a placeholder overlay | 5/5 |  |
| `Select` | Inputs | full | GtkDropDown over a GtkStringList with a placeholder overlay | 5/5 |  |
| `SegmentedControl` | Inputs | full | linked, grouped GtkToggleButtons (radio-group role) | 3/3 |  |
| `Slider` | Inputs | full | GtkScale with a header readout and marks | 7/7 |  |
| `Checkbox` | Inputs | partial | GtkCheckButton with a Label child | 3/4 | A required checkbox has no visible "*" (it is exposed as the accessible Required state); validation and the error line work. |
| `RadioGroup` | Inputs | full | grouped GtkCheckButtons (list) or GtkToggleButtons (pills, cards) in a field frame | 5/5 |  |
| `DatePicker` | Inputs | full | GtkMenuButton + GtkPopover[GtkCalendar] in a field frame | 5/5 |  |
| `Timer` | Inputs | full | clock label + Start/Pause/Resume and Reset buttons, 1 s glib timeout | 2/2 |  |
| `Form` | Inputs | full | vertical GtkBox with the form accessible role | 1/1 |  |
| `Image` | Media and data | partial | GtkDrawingArea (Cairo, gdk-pixbuf) | 0/5 | data: URIs load by default; local files only under a host asset directory; http(s) only through a host fetcher (ImagePolicy), otherwise the empty photo placeholder shows (upstream loads web URLs directly). Byte, pixel (checked before decoding) and time limits. cover/contain, radius tokens, aspectRatio 0.2-5 (default 1.5), alt as the accessible label. No loading shimmer. |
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

**45 full, 14 partial, 0 missing.** All 59 are implemented in pure Rust (`crates/openui-gtk/src/functions/`, no GTK types) and wired through `Runtime::set_functions`, so they work in every rendered view: `Library::intelligent_ui()` includes them.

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
- Cases: hand-written edge cases for every function (collections, dot paths, numeric ops,
  aggregates, dates with a fixed clock and America/New_York incl. DST edges, text and Unicode,
  null/missing/wrong-type arguments for all 59, composed calls) plus seeded fuzz (mulberry32,
  seed 20261211: Format, Pow, Payment, Convert, Allocate, dates, data functions).
- Non-determinism: `@Now`, `@Today` and timestamps read a clock and time zone from `FunctionEnv`;
  `@Random`, `@Pick`, `@Shuffle` read its random source. Goldens fix the clock (2026-12-11T21:30:45.123Z
  unless a case sets one) and replay a cycling list for `Math.random` on the TypeScript side and
  through `FunctionEnv::with_random` on the Rust side. The system random source is tested by
  invariants (range, integers, permutation, coverage). No equality is faked.
- Runtime tests without GTK (`crates/openui-gtk/src/functions/tests.rs`): one rendered program per
  family through the runtime adapter, the spec is covered exactly, injected clock/zone/random,
  error and limit messages of the function layer, Unicode.

### Known limitations (exact)

- **JSON boundary**: function results cross the SDK as JSON. Infinity cannot be carried, so a sum
  or mean that overflows to Infinity (needs values near 1.8e308) is null with a validation
  diagnostic, where JS keeps Infinity in the row and prints null. Affects `GroupBy`, `Pivot`,
  `Bucket`, `Stats`. (`Cumulative` and `MovingAvg` overflow the same way but their rows read the same
  either way: null.) (`1/0` in a program is 0 by the language rules, so non-finite arguments
  cannot occur; non-finite results of `Pow`, `Payment`, `Lerp` and others throw like the source.)
  Negative zero is preserved on the way in.
- **Date text**: ISO 8601 and a legacy subset (month names, M/D/YYYY, YYYY/M/D, optional time and
  GMT/UTC) are read like V8; other legacy formats are an invalid date. Lists/objects as dates are
  not coerced like JS (`@FormatDate([1])` is year 2001 in JS). Affects `FormatDate`, `AddDays`,
  `AddMonths`, `DaysBetween`, `MonthsBetween`, `StartOf`, `Between`, `Bucket`.
- **UTF-16**: cutting a surrogate pair gives a lone surrogate in JS; Rust text reads U+FFFD.
  Affects `Slice`, `Pad` (multi-unit fill), `Split` with an empty separator (3 goldens skipped,
  listed in the result file).
- **Locale**: `Format` and `Plural` are en-US only, as upstream (`LOCALE = "en-US"`), with ICU 78
  rules and data taken from Node 24.
- **Math**: `Pow` and `Payment` use the platform `powf`; no difference found on 450 cases.
- **Time zone**: the system zone comes from GLib (`TZ` or the system setting); hosts can inject
  another through `FunctionEnv::with_utc_offset`.

### Per function

| Family | Function | Status | Golden cases | Limitation (see above) |
| --- | --- | --- | --- | --- |
| Lists | `@Append` | full | 18 | - |
| Lists | `@Prepend` | full | 12 | - |
| Lists | `@Concat` | full | 13 | - |
| Lists | `@Remove` | full | 22 | - |
| Lists | `@RemoveAt` | full | 18 | - |
| Lists | `@Update` | full | 17 | - |
| Lists | `@Toggle` | full | 18 | - |
| Lists | `@Includes` | full | 23 | - |
| Lists | `@Find` | full | 19 | - |
| Lists | `@IndexOf` | full | 16 | - |
| Lists | `@Take` | full | 18 | - |
| Lists | `@Slice` | partial | 24 | UTF-16 |
| Lists | `@Unique` | full | 19 | - |
| Lists | `@Reverse` | full | 12 | - |
| Lists | `@Range` | full | 107 | - |
| Lists | `@Pick` | full | 12 | injected random source |
| Lists | `@Shuffle` | full | 13 | injected random source |
| Lists | `@Flatten` | full | 14 | - |
| Lists | `@Chunk` | full | 16 | - |
| Numbers | `@Pow` | full | 226 | platform powf |
| Numbers | `@Sqrt` | full | 18 | - |
| Numbers | `@Random` | full | 20 | injected random source |
| Numbers | `@Clamp` | full | 16 | - |
| Numbers | `@Percent` | full | 97 | - |
| Numbers | `@Lerp` | full | 96 | - |
| Numbers | `@Allocate` | full | 179 | - |
| Numbers | `@Payment` | full | 219 | platform powf |
| Numbers | `@Convert` | full | 344 | - |
| Text | `@Format` | full | 587 | en-US, ICU 78 |
| Text | `@Join` | full | 24 | - |
| Text | `@Plural` | full | 84 | en-US, ICU 78 |
| Text | `@Pad` | partial | 24 | UTF-16 |
| Text | `@Upper` | full | 21 | Unicode version |
| Text | `@Lower` | full | 18 | Unicode version |
| Text | `@Trim` | full | 19 | - |
| Text | `@Capitalize` | full | 32 | - |
| Text | `@Split` | partial | 20 | UTF-16 |
| Text | `@Replace` | full | 17 | - |
| Text | `@Duration` | full | 137 | - |
| Text | `@Default` | full | 22 | - |
| Color | `@MixColor` | full | 125 | - |
| Dates | `@Now` | full | 15 | injected clock |
| Dates | `@Today` | full | 20 | injected clock and zone |
| Dates | `@FormatDate` | partial | 505 | date text; list as date |
| Dates | `@AddDays` | partial | 182 | date text |
| Dates | `@AddMonths` | partial | 152 | date text |
| Dates | `@DaysBetween` | partial | 144 | date text |
| Dates | `@MonthsBetween` | partial | 148 | date text |
| Dates | `@StartOf` | partial | 174 | date text |
| Data | `@GroupBy` | partial | 74 | Infinity overflow |
| Data | `@Pivot` | partial | 60 | Infinity overflow |
| Data | `@Top` | full | 65 | - |
| Data | `@Between` | partial | 71 | date text |
| Data | `@Bucket` | partial | 82 | date text; Infinity overflow |
| Data | `@Cumulative` | full | 97 | - |
| Data | `@MovingAvg` | full | 100 | - |
| Data | `@Change` | full | 22 | - |
| Data | `@Histogram` | full | 116 | - |
| Data | `@Stats` | partial | 99 | Infinity overflow |

Full notes per function are in `artifacts/coverage.json`.

## Forms, actions, queries and mutations (M2)

| Entry | Status | Limitation |
| --- | --- | --- |
| `Input`, `TextArea`, `Select`, `SegmentedControl`, `Slider`, `RadioGroup`, `DatePicker`, `Timer`, `Form` | full | IME preedit is not asserted directly (committed input-method text is, via xdotool) |
| `Button`, `IconButton` | full | `icon`: any Lucide 0.575 name (the shared set in `widgets/data/icon.rs`) |
| `Pressable` | partial | `background` takes library color tokens only; a numeric `radius` snaps to the nearest token |
| `Checkbox` | partial | a required checkbox shows no `*` (exposed as the accessible Required state) |
| `@Set`, `@Reset`, `@Run`, `@ToAssistant`, `@OpenUrl` | full | - |
| `Query`, `Mutation`, `Action` | full | - |

Tests: `gtk_forms` (signal level, 94 checks), `gtk_l2_native` (the 12 pinned L2 cases through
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
| `Math` | partial (`tex` partial) | DrawingArea (Pango + Cairo) | native TeX subset, not KaTeX; unsupported commands drawn as red source |
| `Image` | partial (`src` partial) | DrawingArea (Cairo, gdk-pixbuf) | web URLs need a host fetcher (`ImagePolicy`); no loading shimmer |
| `Icon` | full | GtkImage with a Lucide symbolic paintable | - |
| `Flashcard` | full | ToggleButton + Stack | 2D rotate transition instead of a 3D flip |
| `Celebration` | full | zero-size widget drawing over the window | - |
| `YouTube` | missing | placeholder card | needs a web view (forbidden); "Open video" sends `open_url` |
| `HtmlView` | missing | SDK fallback placeholder | needs a web view (forbidden); no factory, HTML never shown or run |
