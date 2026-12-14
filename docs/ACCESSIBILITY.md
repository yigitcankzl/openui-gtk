# Accessibility

What the renderer exposes to assistive technology and how it is checked. Everything below is
asserted automatically by `crates/openui-gtk-tests/tests/gtk_a11y.rs` (M5) under
`dbus-run-session -- xvfb-run`, except the screen reader session, which is **blocked** (see the
end).

## Method

- **AT-SPI tree, not widget properties.** The test starts the view in a window, then
  `scripts/atspi-dump.py` reads the application's tree from the private session's
  accessibility bus with libatspi (`gi.repository.Atspi`), the same interface Orca uses. Roles,
  names, descriptions, states, relations and values are asserted on that dump.
- **Keyboard.** Tab order is walked with the window's own `move-focus` keybinding signal (what
  the Tab key emits); activation uses the widgets' `activate` signal (Space/Enter).
- **Pixels.** Every visible label is checked on the rendered image: WCAG contrast between the
  label's background and its strongest text pixel (4.5:1, 3:1 for headings), natural size vs
  allocated size (clipping), and overlapping siblings.

## Results (M5 run)

| Area | Checked | Result |
| --- | --- | --- |
| Roles and names | headings (with levels), labels, form landmark, text inputs, multi-line text, combo box, check box, radio buttons, slider (value), date button, push buttons, links, table (row/column count, headers, cells), chart (image role, summary, "Show data" alternative), flashcard (named by its visible side, hint as description), images (alt text), status icon, math | pass |
| Every focusable control has a name | all families on the representative page | pass |
| Form errors | failed submit sets `invalid-entry`; the error text is linked with `described-by` | pass |
| Required fields | the control reports `required`; the visual `*` is hidden from AT | pass |
| Decorative parts | button icons, badge icons, list markers, link arrow hidden from AT | pass |
| Tab order | every form control reached once, in reading order | pass |
| Activation | Checkbox, Flashcard and IconButton work from the keyboard, IconButton runs once | pass |
| RTL / Unicode | rows mirror, Tab follows right-to-left order, Arabic/Hebrew/mixed text renders | pass |
| Contrast | light and dark at 800/1280/1920 px and 100/150/200% text: all text AA | pass |
| High contrast | light and dark: AA everywhere, body text AAA (7:1) | pass |
| Clipping/overlap | same matrix: no clipped labels, no overlapping siblings | pass |
| States | empty, error and loading pages in light and dark | pass |

Screenshots of the whole matrix are in `artifacts/screenshots/a11y/`
(`page-{light,dark}-{800,1280,1920}-{100,150,200}.png`, `state-*.png`).

## Fixed in M5 (found by the checks above)

- Selectable text that was "not focusable" still swallowed Tab in GTK 4.14 (its focus handler
  reports success without taking focus), so keyboard users could not Tab past the first
  paragraph. Selectable text now also clears `can-focus` unless it holds links.
- Markdown paragraphs, headings, code blocks and chart data cells were each a Tab stop; now only
  text with links is.
- RadioGroup options were exposed as check boxes; they are radio buttons now.
- Link had no accessible name (GTK ignores the label property on links); it is now labelled by
  its text label, and the arrow is hidden.
- Flashcard had no name; it is named by the visible side and described by its hint.
- Decorative images (button icons, date icon, badge icon) and the required `*` were read out as
  unnamed images/text. GTK 4.14 ignores the `hidden` state over AT-SPI, so they are built with
  the `none` accessible role.
- Rows did not mirror in right-to-left locales; the layout widget mirrors rows and grids now
  (the carousel track keeps its order).
- Low contrast: white on the 3.8:1 accent in solid buttons, segmented and pill choices
  (now #1c71d8, 4.8:1); flashcard hint, table empty text, Markdown list markers, placeholders
  and embed notes (raised to AA). High contrast gets full-strength placeholders and accent
  buttons.

## Default library over AT-SPI (0.2.0, `gtk_proof`)

`crates/openui-gtk-tests/tests/gtk_proof.rs` renders the five default-library pages
(content, charts, forms, layout, editable table) with `ViewOptions::default()` and reads the
accessibility bus with `scripts/atspi-dump.py`, as a screen reader would. Every focusable,
showing node with a control role (buttons, toggles, check boxes, radios, text fields,
sliders, tabs, links, table cells) must have a name or a labelled-by relation: **59/59**.
Images and charts must be named: **18/18**. Focusable containers GTK adds (scrolled windows,
row boxes) are counted in `gtk-proof.json` but not judged.

Found and fixed by this check: a single `Slider`, `Chips` and option cards, `Accordion`
items, and the inner toggle button that takes focus in a dropdown (`Select` inside a
`FormControl`), a `DatePicker` and a `Popover` had no name.

## Known limitations

- **Table headers.** GTK 4.14's `GtkColumnView` exposes header cells as `filler` children of a
  `table row`, not as `column header`. The table is named with its size and the headers are
  readable, but a screen reader will not announce "column header". Fixing it needs GTK 4.16+.
- **Text scaling.** Tested through `gtk-xft-dpi` (what the desktop text-scaling setting
  changes). Check boxes and radio indicators keep their pixel size at 200% text, as in every
  GTK 4 app. Whole-UI scaling (`GDK_SCALE`) was not tested.
- **Dark mode is two settings.** `OpenUiView::set_theme(Theme::Dark)` styles the SDK's own
  parts; stock GTK controls (entries, buttons, drop-downs) follow the GTK theme. A host that
  forces dark should also set `gtk-application-prefer-dark-theme` (or use libadwaita's style
  manager). `Theme::System` follows the desktop and has no mismatch.
- **Chart drawing.** Axis labels are drawn with Cairo and are not part of the accessible
  tree; the chart's summary (name/description) and the "Show data" table are the alternatives.
- **Images.** Upscaled tiny images are blurry (the upstream `Image` fills its slot); alt text
  is always exposed.

## Screen reader session: blocked

A real Orca session needs a desktop session and audio output; this machine runs headless test
sessions and must not produce sound, so Orca was **not run**. The AT-SPI checks above cover what
Orca reads, but not its speech, verbosity or navigation commands. Manual checklist for a
desktop run (GNOME, Orca on, the hello example or the Workbench):

1. Tab through the page: each stop is spoken with role and name; no silent stops.
2. Fill a required field wrong and submit: the error is spoken when focus returns to the field.
3. Radio group: arrow keys move between options; "radio button, n of m" is spoken.
4. Table: Orca table navigation (Ctrl+Alt+arrows) reads cells; note that headers are not
   announced as headers (GTK 4.14).
5. Chart: the summary is spoken; "Show data" opens the table and it is readable.
6. Flashcard: Space flips it and the new side is spoken.
7. Streaming: while a program streams in, focus stays put and Orca does not re-read the page.
8. Dark and high contrast: repeat 1 with the desktop in dark and in high contrast.
