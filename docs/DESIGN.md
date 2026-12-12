# Design system and motion

openui-gtk draws model output with native GTK widgets, so the look comes from one generated,
scoped stylesheet (`crates/openui-gtk/src/theme.rs`) and the feel from one motion driver per
view (`crates/openui-gtk/src/motion.rs`). Nothing here reads model text: tokens are constants,
model colors become classes from parsed numbers only, and motion only changes opacity, label
text and allocation transforms.

## Identity

Warm stone neutrals, white cards with soft layered shadows, generous padding, heavy titles and
one accent: **iris**, a violet. Deliberately not stock Adwaita blue and not dark navy with
bright blue.

| Token | Light | Dark | HC light | HC dark |
| --- | --- | --- | --- | --- |
| canvas | `#f6f5f2` | `#151412` | `#ffffff` | `#000000` |
| card | `#ffffff` | `#1f1d1a` | `#ffffff` | `#000000` |
| ink | `#1b1a17` | `#f2f0ec` | `#000000` | `#ffffff` |
| muted (on any surface) | ink at 66% | ink at 68% | ink at 86% | ink at 88% |
| accent (rings, outlines, selection) | `#5b3fd6` | `#8d78f7` | `#3a1fa6` | `#cbbfff` |
| accent text / links | `#5133c9` | `#b4a5ff` | `#3a1fa6` | `#cbbfff` |
| accent fill / hover / text on it | `#5b3fd6` / `#4c32c4` / white | `#6d52e6` / `#6247dc` / white | `#3a1fa6` / `#2c1585` / white | `#cbbfff` / `#ddd4ff` / black |
| accent soft (tint) | `rgba(91,63,214,.11)` | `rgba(141,120,247,.20)` | `rgba(58,31,166,.12)` | `rgba(203,191,255,.20)` |
| info | `#1d5fae` | `#8cbcf5` | `#0a3f80` | `#b5d3f7` |
| success / fill | `#17703f` / `#17703f` | `#7fd9a2` / `#1a7a46` | `#094d2b` | `#a3f0bd` |
| warning | `#8a5300` | `#f2c55c` | `#5c3d00` | `#ffe58a` |
| danger / fill | `#b4232c` / `#b4232c` | `#ff9a90` / `#c4262f` | `#930d18` | `#ffaaa0` |
| purple, pink | `#7a35a8`, `#a82467` | `#d6a8f0`, `#f5a0c6` | `#5a1e78`, `#85103f` | `#e8c2f2`, `#ffc0da` |

Every status color has a `*_soft` tint used for badge and soft-button fills. Chart series are
shared by all schemes: `#6e56e8` (iris), `#0c8f7c` (teal), `#c06a12` (amber), `#d9467a` (rose),
`#2a7fcf` (sky), `#8a9a1e` (olive).

Drawings read the same tokens: `theme::palette_of(widget)` returns the view's `Palette`
(`canvas`, `card`, `ink`, `muted`, `surface`, `border`, `accent`, `accent_fill`, `accent_soft`,
the status colors and tints, ...) and `theme::CHART` the series; `widgets/data/paint.rs` wraps
both for Cairo code.

### Contrast, tested

`theme.rs` unit tests check every scheme, alpha-blended the way it renders:

- text tokens (ink, muted, accent text, status colors) on canvas, card and field: 4.5:1,
  **7:1 in high contrast**;
- text on solid fills (accent, hover, success, danger): 4.5:1, 7:1 in high contrast;
- badge / soft-button text on its tint over card and canvas: 4.5:1, 7:1 in high contrast;
- accent rings and outlines on card, canvas and field: 3:1 (WCAG 1.4.11);
- each chart series on the light and the dark card: 3:1;
- every token parses as a GDK color; no `none` inside a composed value list.

`gtk_a11y` still measures the rendered pixels (AA everywhere, AAA for high-contrast body
text) at 800/1280/1920 px and 100/150/200% text.

## Type and rhythm

| Role | Size | Weight | Tracking |
| --- | --- | --- | --- |
| Title 3xl / 2xl / xl | 36 / 28 / 22 pt | 800 | −1.4 / −1 / −0.7 px |
| Title lg / md / sm | 17.5 / 14 / 12 pt | 780 / 750 / 700 | −0.45 / −0.25 / −0.1 px |
| Card section title (first sm/md title in a card) | 11.5 pt | 700 | −0.15 px |
| Big titles directly in a card (lg / xl / 2xl) | 15.5 / 18 / 22 pt | as above | |
| 3xl anywhere inside a card (KPI numbers; fits a quarter-width card) | 30 pt | 800 | −1 px |
| Text default / lg / sm / xs | 11.5 / 13.5 / 10.5 / 9 pt | 400 | |
| Caption, card subtitle | 9.75 pt, muted | | |
| Badge | 9.5 pt | 650 | |

Sizes are points, so desktop text scaling applies. Titles, Text, captions, badges, table
cells, list numbers, slider readouts and the timer use **tabular figures** (`tnum`), so
numbers line up and a count-up does not jitter.

Spacing is on a 4 px grid: card padding 24 px (18 px nested), card content gap 12 px, article
flow 24 px between top-level blocks. Radii: 8 px small controls, 10 px fields and buttons,
12 px nested cards and code, 14 px tables, radio cards and pressables, 16 px cards, pills for
badges and choice pills.

Elevation: cards carry two shadows (a 1 px contact shadow and a wide, soft, negatively spread
ambient one); hovering a pressable raises it. High contrast drops shadows and draws borders at
full strength.

Controls: fields are tinted, 38 px tall, with a 2 px accent ring plus a soft accent halo on
focus; buttons are 36 px, weight 650; the segmented control is a recessed track with a raised
selected segment; choice pills fill with the accent; radio cards and pressables tint with the
accent and get a 2 px accent outline when selected. Focus-visible rings are 2 px accent.

## Motion

One `Animator` per view, driven by a single GTK tick callback on the view's root that exists
only while something moves. Durations and curves:

| Motion | When | What | Duration / curve |
| --- | --- | --- | --- |
| Enter | a render creates a widget under a parent that already existed | opacity 0 → 1; inside the SDK layout also rises 10 px and scales 0.97 → 1 | 320 ms; opacity ease-out cubic, transform damped spring (ζ 0.78) |
| Stagger | several such widgets under one parent in one render | each next sibling starts 35 ms later (at most 8 steps) | |
| Count-up | a mounted Title, Text or Badge goes from one numeric text to another with the same words | every number tweens, keeping its decimals and thousands separators; the last frame sets the exact new text | 650 ms, ease-out expo |
| Slide (FLIP) | a layout's child list changes (reorder, insert, remove) | staying children are drawn at their old place, then spring to the new one | 380 ms, damped spring |
| Press | button, icon button, pressable, radio card, segment, pill pressed | scale 0.96 – 0.98, plus color/shadow transitions | CSS transitions 180–220 ms |

Principles:

- **Motion never re-renders.** It sets opacity, a label's text and the transform the SDK's
  `OpenUiLayout` applies at allocation; it never parses, evaluates or reconciles. The
  frame-scheduler budget is unchanged (`gtk_motion` checks no render pass happens while
  things move).
- **Identity first.** Transforms and opacity never move focus, the caret, the selection or a
  scroll position, and never change a size. Removed widgets disappear at once: no exit
  animation, because a disposed widget is never kept or reused.
- **Numbers only when it means something.** No count-up while the program streams (a literal
  arrives digit by digit); nothing tweens when the surrounding words change or when a number
  is part of an identifier, date, time or version (`A5-15`, `2026-12-11`, `12:30`, `1.2.3`).
- **Off means off.** Motion plays only when `ViewOptions::motion` is true, the desktop's
  `gtk-enable-animations` is on (followed live: turning it off ends running motion at once and
  removes press feedback) and the view is mapped (a hidden view renders without motion).
- **Nothing left behind.** A dropped view ends its animations at once;
  `instrumentation::counters().animations` counts live ones and returns to 0.

Switches: `ViewOptions::with_motion(bool)`; `openui_gtk::set_default_motion(bool)` for the
process (test suites and screenshot modes turn it off); the environment variable
`OPENUI_GTK_MOTION=0` for child processes; `OpenUiView::finish_motion()` to fast-forward and
`OpenUiView::running_animations()` to wait. The motion driver is a GTK tick callback rather
than `Adw.TimedAnimation`/`Adw.SpringAnimation` because the `adwaita` feature is optional: one
code path behaves the same in GTK-only and libadwaita hosts, and every animation is visible to
the counters and the fast-forward hook. The spring curve matches the shape of a softly damped
`Adw.SpringAnimation`.
