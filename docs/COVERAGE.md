# Coverage

Source of truth: `artifacts/coverage.json` (regenerate the inventory with
`cargo run -p openui-gtk-tests --bin spec-inventory`; it keeps statuses, tests and notes of
entries that still exist). A status is `full` only with the tests named in the ledger, `partial`
with the exact limitation, `missing` with nothing implemented. This file holds the sections
written so far; the component and prop sections belong to the widget tasks.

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
