//! Semantic styling. All CSS comes from this module (never from the model), is scoped to
//! `.openui-view`, and is installed once per display at application priority, so it cannot
//! restyle the host application's own widgets.
//!
//! # Tokens
//!
//! One [`Palette`] per color scheme (light, dark, high-contrast light, high-contrast dark)
//! holds the semantic tokens: canvas, card, ink, muted, faint, surface, surface-strong,
//! border, accent, the status colors (info, success, warning, danger, purple, pink) with soft
//! tints, and six chart colors. Radius, spacing and type scales are shared. GTK 4.14 CSS has
//! no custom properties, so the stylesheet is generated once per scheme under
//! `.openui-view.openui-scheme-<name>`; switching themes only swaps that class on the view's
//! root, which keeps every widget instance (and its focus, caret and bound state).
//!
//! Type sizes are in points so the desktop's text scaling (Xft DPI) scales them.
//!
//! Model-chosen raw colors and pixel radii become generated classes from parsed numbers
//! ([`raw_class`]); model text never reaches the stylesheet.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt::Write as _;

use gtk::glib;
use gtk::prelude::*;

/// The color scheme a view renders with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Theme {
    /// Follow the host / system preference (dark and high contrast), live.
    #[default]
    System,
    Light,
    Dark,
    /// High-contrast tokens; light or dark follows the system preference.
    HighContrast,
}

/// The concrete token set a view uses right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scheme {
    Light,
    Dark,
    HcLight,
    HcDark,
}

impl Scheme {
    const ALL: [Scheme; 4] = [Scheme::Light, Scheme::Dark, Scheme::HcLight, Scheme::HcDark];

    fn class(self) -> &'static str {
        match self {
            Scheme::Light => "openui-scheme-light",
            Scheme::Dark => "openui-scheme-dark",
            Scheme::HcLight => "openui-scheme-hc-light",
            Scheme::HcDark => "openui-scheme-hc-dark",
        }
    }

    fn palette(self) -> Palette {
        match self {
            Scheme::Light => LIGHT,
            Scheme::Dark => DARK,
            Scheme::HcLight => HC_LIGHT,
            Scheme::HcDark => HC_DARK,
        }
    }
}

/// Semantic color tokens of one scheme (CSS color values). Hosts' drawings read them through
/// `palette_of` (charts, SVG, math, icons); every value here is validated by the contrast tests
/// at the end of this file.
///
/// Identity (0.2 design system, `docs/DESIGN.md`): warm stone neutrals with one violet
/// ("iris") accent; soft layered card shadows in light and dark; no shadows and full-strength
/// borders in high contrast.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    pub canvas: &'static str,
    pub card: &'static str,
    pub ink: &'static str,
    pub muted: &'static str,
    pub faint: &'static str,
    pub surface: &'static str,
    pub surface_strong: &'static str,
    /// A surface above the card (the selected segment, slider knobs).
    pub raised: &'static str,
    pub border: &'static str,
    pub border_strong: &'static str,
    /// Input backgrounds and their borders.
    pub field: &'static str,
    pub field_border: &'static str,
    /// The accent for rings, outlines, selection and chart highlights (≥ 3:1 on card).
    pub accent: &'static str,
    /// Accent text and links (≥ 4.5:1 on card; 7:1 in high contrast).
    pub accent_text: &'static str,
    /// Filled controls: background, hover background and the text on them.
    pub accent_fill: &'static str,
    pub accent_fill_hover: &'static str,
    pub on_accent: &'static str,
    /// Accent tint (selected rows/cards, soft buttons, focus halo).
    pub accent_soft: &'static str,
    pub shadow: &'static str,
    /// Layered card elevation (`box-shadow` value) and the raised (hover) one.
    pub shadow_card: &'static str,
    pub shadow_raised: &'static str,
    pub info: &'static str,
    pub info_soft: &'static str,
    pub success: &'static str,
    pub success_soft: &'static str,
    /// Solid success / danger buttons (text: `on_accent`).
    pub success_fill: &'static str,
    pub warning: &'static str,
    pub warning_soft: &'static str,
    pub danger: &'static str,
    pub danger_soft: &'static str,
    pub danger_fill: &'static str,
    pub purple: &'static str,
    pub purple_soft: &'static str,
    pub pink: &'static str,
    pub pink_soft: &'static str,
}

const LIGHT: Palette = Palette {
    canvas: "#f6f5f2",
    card: "#ffffff",
    ink: "#1b1a17",
    muted: "rgba(27,26,23,0.66)",
    faint: "rgba(27,26,23,0.5)",
    surface: "rgba(27,26,23,0.04)",
    surface_strong: "rgba(27,26,23,0.075)",
    raised: "#ffffff",
    border: "rgba(27,26,23,0.09)",
    border_strong: "rgba(27,26,23,0.18)",
    field: "#f7f6f3",
    field_border: "rgba(27,26,23,0.14)",
    accent: "#5b3fd6",
    accent_text: "#5133c9",
    accent_fill: "#5b3fd6",
    accent_fill_hover: "#4c32c4",
    on_accent: "#ffffff",
    accent_soft: "rgba(91,63,214,0.11)",
    shadow: "rgba(28,24,18,0.08)",
    shadow_card: "0 1px 2px rgba(28,24,18,0.05), 0 8px 24px -6px rgba(28,24,18,0.09)",
    shadow_raised: "0 2px 4px rgba(28,24,18,0.06), 0 14px 32px -8px rgba(28,24,18,0.16)",
    info: "#1d5fae",
    info_soft: "rgba(47,111,208,0.12)",
    success: "#17703f",
    success_soft: "rgba(31,157,87,0.14)",
    success_fill: "#17703f",
    warning: "#8a5300",
    warning_soft: "rgba(224,154,18,0.2)",
    danger: "#b4232c",
    danger_soft: "rgba(217,58,67,0.12)",
    danger_fill: "#b4232c",
    purple: "#7a35a8",
    purple_soft: "rgba(138,74,192,0.12)",
    pink: "#a82467",
    pink_soft: "rgba(208,53,126,0.12)",
};

const DARK: Palette = Palette {
    canvas: "#151412",
    card: "#1f1d1a",
    ink: "#f2f0ec",
    muted: "rgba(242,240,236,0.68)",
    faint: "rgba(242,240,236,0.52)",
    surface: "rgba(255,250,240,0.05)",
    surface_strong: "rgba(255,250,240,0.09)",
    raised: "#4a463f",
    border: "rgba(255,250,240,0.09)",
    border_strong: "rgba(255,250,240,0.2)",
    field: "#191815",
    field_border: "rgba(255,250,240,0.14)",
    accent: "#8d78f7",
    accent_text: "#b4a5ff",
    accent_fill: "#6d52e6",
    accent_fill_hover: "#6247dc",
    on_accent: "#ffffff",
    accent_soft: "rgba(141,120,247,0.2)",
    shadow: "rgba(0,0,0,0.4)",
    shadow_card: "0 1px 2px rgba(0,0,0,0.4), 0 10px 28px -8px rgba(0,0,0,0.55)",
    shadow_raised: "0 2px 4px rgba(0,0,0,0.45), 0 16px 36px -8px rgba(0,0,0,0.65)",
    info: "#8cbcf5",
    info_soft: "rgba(74,140,232,0.22)",
    success: "#7fd9a2",
    success_soft: "rgba(47,174,106,0.22)",
    success_fill: "#1a7a46",
    warning: "#f2c55c",
    warning_soft: "rgba(224,160,32,0.22)",
    danger: "#ff9a90",
    danger_soft: "rgba(229,72,77,0.24)",
    danger_fill: "#c4262f",
    purple: "#d6a8f0",
    purple_soft: "rgba(160,102,214,0.26)",
    pink: "#f5a0c6",
    pink_soft: "rgba(224,85,143,0.24)",
};

const HC_LIGHT: Palette = Palette {
    canvas: "#ffffff",
    card: "#ffffff",
    ink: "#000000",
    muted: "rgba(0,0,0,0.86)",
    faint: "rgba(0,0,0,0.76)",
    surface: "rgba(0,0,0,0.06)",
    surface_strong: "rgba(0,0,0,0.12)",
    raised: "#ffffff",
    border: "rgba(0,0,0,0.7)",
    border_strong: "#000000",
    field: "#ffffff",
    field_border: "#000000",
    accent: "#3a1fa6",
    accent_text: "#3a1fa6",
    accent_fill: "#3a1fa6",
    accent_fill_hover: "#2c1585",
    on_accent: "#ffffff",
    accent_soft: "rgba(58,31,166,0.12)",
    shadow: "rgba(0,0,0,0)",
    shadow_card: "0 0 0 0 transparent",
    shadow_raised: "0 0 0 0 transparent",
    info: "#0a3f80",
    info_soft: "rgba(11,79,158,0.14)",
    success: "#094d2b",
    success_soft: "rgba(11,90,50,0.12)",
    success_fill: "#094d2b",
    warning: "#5c3d00",
    warning_soft: "rgba(140,95,0,0.18)",
    danger: "#930d18",
    danger_soft: "rgba(147,13,24,0.13)",
    danger_fill: "#930d18",
    purple: "#5a1e78",
    purple_soft: "rgba(90,30,120,0.13)",
    pink: "#85103f",
    pink_soft: "rgba(133,16,63,0.13)",
};

const HC_DARK: Palette = Palette {
    canvas: "#000000",
    card: "#000000",
    ink: "#ffffff",
    muted: "rgba(255,255,255,0.88)",
    faint: "rgba(255,255,255,0.78)",
    surface: "rgba(255,255,255,0.1)",
    surface_strong: "rgba(255,255,255,0.18)",
    raised: "#000000",
    border: "rgba(255,255,255,0.75)",
    border_strong: "#ffffff",
    field: "#000000",
    field_border: "#ffffff",
    accent: "#cbbfff",
    accent_text: "#cbbfff",
    accent_fill: "#cbbfff",
    accent_fill_hover: "#ddd4ff",
    on_accent: "#000000",
    accent_soft: "rgba(203,191,255,0.2)",
    shadow: "rgba(0,0,0,0)",
    shadow_card: "0 0 0 0 transparent",
    shadow_raised: "0 0 0 0 transparent",
    info: "#b5d3f7",
    info_soft: "rgba(153,193,241,0.22)",
    success: "#a3f0bd",
    success_soft: "rgba(143,240,164,0.2)",
    success_fill: "#a3f0bd",
    warning: "#ffe58a",
    warning_soft: "rgba(248,228,92,0.2)",
    danger: "#ffaaa0",
    danger_soft: "rgba(255,123,99,0.24)",
    danger_fill: "#ffaaa0",
    purple: "#e8c2f2",
    purple_soft: "rgba(220,138,221,0.24)",
    pink: "#ffc0da",
    pink_soft: "rgba(244,143,177,0.24)",
};

/// The token palette of the view `widget` is in (from the scheme class on the view's root),
/// `None` outside a view. Cairo drawings (charts, SVG, math, icons) read their colors here.
pub(crate) fn palette_of(widget: &gtk::Widget) -> Option<Palette> {
    let mut w = Some(widget.clone());
    while let Some(x) = w {
        if let Some(s) = Scheme::ALL.iter().find(|s| x.has_css_class(s.class())) {
            return Some(s.palette());
        }
        w = x.parent();
    }
    None
}

/// The light or dark token palette (for drawings outside a view).
pub(crate) fn default_palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}

/// Chart series colors, the same in every scheme: the accent first, then teal, amber, rose,
/// sky and olive. Each is at least 3:1 against the light card (#ffffff) and the dark card
/// (#1f1d1a), so marks stay distinguishable from the background in both (tested below).
pub(crate) const CHART: [&str; 6] = ["#6e56e8", "#0c8f7c", "#c06a12", "#d9467a", "#2a7fcf", "#8a9a1e"];

/// Stylesheet template for one scheme. `S` is the scope (`.openui-view.openui-scheme-x`),
/// the other `{name}` placeholders are palette tokens.
///
/// Rhythm: 4 px base; radii 10 (controls) / 12 (nested surfaces) / 16 (cards) / pill; type
/// scale in points (Title sm 12 → 3xl 36, heavy weights, tight tracking); numbers use tabular
/// figures wherever they line up or count (titles, badges, tables, readouts).
const COMPONENT_CSS: &str = r#"
S { background-color: {canvas}; color: {ink}; }
S label { color: inherit; }
S label link { color: {accent_text}; }
S label link:hover { text-decoration: underline; }
S .openui-title { font-weight: 750; letter-spacing: -0.2px; }
S .openui-title.openui-size-sm { font-size: 12pt; font-weight: 700; letter-spacing: -0.1px; }
S .openui-title.openui-size-md { font-size: 14pt; letter-spacing: -0.25px; }
S .openui-title.openui-size-lg { font-size: 17.5pt; font-weight: 780; letter-spacing: -0.45px; }
S .openui-title.openui-size-xl { font-size: 22pt; font-weight: 800; letter-spacing: -0.7px; }
S .openui-title.openui-size-2xl { font-size: 28pt; font-weight: 800; letter-spacing: -1px; }
S .openui-title.openui-size-3xl { font-size: 36pt; font-weight: 800; letter-spacing: -1.4px; }
S .openui-text { font-size: 11.5pt; font-feature-settings: "tnum"; }
S .openui-text.openui-size-xs { font-size: 9pt; }
S .openui-text.openui-size-sm { font-size: 10.5pt; }
S .openui-text.openui-size-md { font-size: 11.5pt; }
S .openui-text.openui-size-lg { font-size: 13.5pt; }
S .openui-weight-normal { font-weight: 400; }
S .openui-weight-medium { font-weight: 500; }
S .openui-weight-semibold { font-weight: 600; }
S .openui-italic { font-style: italic; }
S .openui-strike { text-decoration-line: line-through; }
S .openui-tnum { font-feature-settings: "tnum"; }
S .openui-caption { color: {muted}; font-size: 9.75pt; font-feature-settings: "tnum"; }
S .openui-label { font-weight: 650; font-size: 10.5pt; }
S .openui-card { background-color: {card}; border: 1px solid {border}; border-radius: 16px; box-shadow: {shadow_card}; font-size: 10.5pt; }
S .openui-card.openui-variant-soft { background-color: {surface}; border-color: transparent; box-shadow: none; }
S .openui-card .openui-card { border-radius: 12px; box-shadow: none; }
S .openui-card > .openui-title.openui-size-lg { font-size: 15.5pt; letter-spacing: -0.4px; }
S .openui-card > .openui-title.openui-size-xl { font-size: 18pt; letter-spacing: -0.55px; }
S .openui-card > .openui-title.openui-size-2xl { font-size: 22pt; letter-spacing: -0.8px; }
S .openui-card .openui-title.openui-size-3xl { font-size: 30pt; letter-spacing: -1px; }
S .openui-card > .openui-text.openui-size-md, S .openui-card > .openui-text.openui-size-default { font-size: 11pt; }
S .openui-card > .openui-title.openui-size-sm:first-child, S .openui-card > .openui-title.openui-size-md:first-child { font-size: 11.5pt; font-weight: 700; letter-spacing: -0.15px; }
S .openui-card > .openui-title.openui-size-sm:first-child + .openui-text, S .openui-card > .openui-title.openui-size-md:first-child + .openui-text, S .openui-card > .openui-title.openui-size-sm:first-child + .openui-caption, S .openui-card > .openui-title.openui-size-md:first-child + .openui-caption { color: {muted}; font-size: 9.75pt; }
S .openui-grid > .openui-col > .openui-text.openui-size-default, S .openui-carousel-item > .openui-col > .openui-text.openui-size-default { font-size: 11pt; }
S .openui-bordered { border: 1px solid {border}; }
S .openui-radius-sm { border-radius: 6px; }
S .openui-radius-md { border-radius: 10px; }
S .openui-radius-lg { border-radius: 12px; }
S .openui-radius-xl { border-radius: 16px; }
S .openui-radius-full { border-radius: 999px; }
S .openui-divider { background-color: {border}; min-height: 1px; min-width: 1px; }
S .openui-badge { background-color: {surface_strong}; color: {ink}; border-radius: 999px; padding: 3px 10px; font-size: 9.5pt; font-weight: 650; min-height: 18px; font-feature-settings: "tnum"; }
S .openui-badge.openui-tone-info { background-color: {info_soft}; color: {info}; box-shadow: inset 0 0 0 1px alpha({info}, 0.16); }
S .openui-badge.openui-tone-success { background-color: {success_soft}; color: {success}; box-shadow: inset 0 0 0 1px alpha({success}, 0.16); }
S .openui-badge.openui-tone-warning { background-color: {warning_soft}; color: {warning}; box-shadow: inset 0 0 0 1px alpha({warning}, 0.16); }
S .openui-badge.openui-tone-danger { background-color: {danger_soft}; color: {danger}; box-shadow: inset 0 0 0 1px alpha({danger}, 0.16); }
S .openui-badge.openui-tone-purple { background-color: {purple_soft}; color: {purple}; box-shadow: inset 0 0 0 1px alpha({purple}, 0.16); }
S .openui-badge.openui-tone-pink { background-color: {pink_soft}; color: {pink}; box-shadow: inset 0 0 0 1px alpha({pink}, 0.16); }
S .openui-badge image { color: inherit; margin-left: -2px; }
S .openui-link { color: {accent_text}; padding: 0; margin: 0; min-height: 0; min-width: 0; background: none; border: none; box-shadow: none; font-weight: 600; }
S .openui-link:hover label { text-decoration-line: underline; }
S .openui-link:focus-visible { outline: 2px solid {accent}; outline-offset: 2px; border-radius: 4px; }
S .openui-link image { color: inherit; }
S .openui-link-plain { color: {ink}; }
S .openui-quote { background-color: {accent_soft}; border-left: 3px solid {accent}; border-radius: 0 14px 14px 0; padding: 16px 18px; }
S .openui-quote-text { font-size: 12pt; }
S .openui-quote-cite { color: {muted}; font-size: 9.75pt; }
S .openui-code { background-color: {surface}; border: 1px solid {border}; border-radius: 12px; }
S .openui-code-head { padding: 2px 4px 2px 12px; border-bottom: 1px solid {border}; }
S .openui-code-lang { color: {muted}; font-size: 9pt; font-weight: 650; }
S .openui-code-copy { min-height: 24px; padding: 2px 8px; font-size: 9pt; color: {muted}; background: none; border: none; box-shadow: none; border-radius: 8px; }
S .openui-code-copy:hover { background-color: {surface_strong}; color: {ink}; }
S .openui-code-body { font-family: monospace; font-size: 10pt; padding: 12px 14px; }
S .openui-list-bullet { color: {accent}; font-weight: 800; }
S .openui-list-number { color: {muted}; font-feature-settings: "tnum"; font-weight: 650; }
S .openui-list-chip { background-color: {accent_soft}; color: {accent_text}; border-radius: 999px; min-width: 22px; min-height: 22px; font-size: 9pt; font-weight: 750; }
S .openui-list-marker-text { color: {muted}; font-weight: 650; font-feature-settings: "tnum"; }
S .openui-list-line { background-color: {border_strong}; min-width: 2px; margin-top: 4px; }
S .openui-list, S .openui-listitem { font-size: 11.5pt; }
S .openui-card .openui-list, S .openui-card .openui-listitem { font-size: 11pt; }
S .openui-listitem-title { font-weight: 650; }
S .openui-listitem-description { color: {muted}; font-size: 10pt; }
S .openui-carousel-nav { min-width: 34px; min-height: 34px; padding: 0; border-radius: 999px; background-color: {raised}; color: {ink}; border: 1px solid {border}; box-shadow: {shadow_card}; }
S .openui-carousel-item:focus-visible { outline: 2px solid {accent}; outline-offset: -2px; border-radius: 14px; }
S .openui-popover-trigger { font-weight: normal; padding: 0 2px; min-height: 0; min-width: 0; background: none; border: none; box-shadow: none; }
S .openui-popover-trigger:hover { background-color: {surface_strong}; border-radius: 6px; }
S .openui-popover-trigger-text { border-bottom: 1px dotted {muted}; }
S .openui-popover-content { padding: 6px; }
S .openui-icon { color: inherit; }
S .openui-unknown { color: {warning}; background-color: {warning_soft}; border: 1px dashed {warning}; border-radius: 10px; padding: 8px 10px; font-style: italic; }
S .openui-on-dark { color: #ffffff; }
S .openui-on-light { color: #0d0d0d; }
S .openui-on-dark .openui-caption, S .openui-on-dark .openui-fg-muted, S .openui-on-dark .openui-listitem-description, S .openui-on-dark .openui-quote-cite { color: rgba(255,255,255,0.72); }
S .openui-on-light .openui-caption, S .openui-on-light .openui-fg-muted, S .openui-on-light .openui-listitem-description, S .openui-on-light .openui-quote-cite { color: rgba(13,13,13,0.72); }
S .openui-table { background-color: {card}; border: 1px solid {border}; border-radius: 14px; }
S .openui-table columnview > header > button { color: {muted}; background-color: {surface}; border-bottom: 1px solid {border}; font-size: 9.25pt; font-weight: 700; letter-spacing: 0.2px; padding: 9px 14px; }
S .openui-table columnview > listview > row > cell { padding: 10px 14px; }
S .openui-table columnview > listview > row:hover { background-color: {surface}; }
S .openui-table-cell { font-feature-settings: "tnum"; }
"#;

/// A rule generated from validated numbers (never from model text).
#[derive(Clone, Copy, Debug)]
pub(crate) enum RawRule {
    Fg(gtk::gdk::RGBA),
    Bg(gtk::gdk::RGBA),
    Radius(u32),
}

/// Form controls (M2, restyled in 0.2): fields, button variants, choice groups, slider, timer.
/// Native GTK/libadwaita widgets underneath; only the openui-specific parts are styled here.
/// Text on filled controls uses `on_accent` on `accent_fill` / `success_fill` / `danger_fill`
/// (≥ 4.5:1, 7:1 in high contrast; tested below). No CSS comments in templates: `S ` prefixes
/// every line.
const FORMS_CSS: &str = r#"
S .openui-form { padding: 2px 0; }
S .openui-field-label { font-weight: 650; font-size: 0.92em; }
S .openui-required { color: {danger}; font-weight: 700; }
S .openui-field-error { color: {danger}; font-size: 0.86em; font-weight: 500; }
S .openui-field-description { font-size: 0.86em; color: {muted}; }
S .openui-placeholder { opacity: 0.7; }
S dropdown.openui-select-empty > button > box > stack { opacity: 0; }
S entry, S dropdown > button, S .openui-date-picker menubutton > button { min-height: 38px; border-radius: 10px; background-color: {field}; border: 1px solid {field_border}; box-shadow: none; outline: none; }
S entry { padding-left: 12px; padding-right: 12px; }
S dropdown > button, S .openui-date-picker menubutton > button { padding: 0 10px 0 12px; font-weight: normal; }
S dropdown > button:hover, S .openui-date-picker menubutton > button:hover { border-color: {border_strong}; }
S entry:focus-within, S dropdown > button:focus-visible, S .openui-date-picker menubutton > button:focus-visible { border-color: {accent}; box-shadow: 0 0 0 1px {accent}, 0 0 0 4px {accent_soft}; }
S entry.error { border-color: {danger}; background-color: {danger_soft}; color: {ink}; }
S entry.error:focus-within { box-shadow: 0 0 0 1px {danger}, 0 0 0 4px {danger_soft}; }
S .openui-textarea { border-radius: 10px; border: 1px solid {field_border}; background: {field}; }
S .openui-textarea:focus-within { border-color: {accent}; box-shadow: 0 0 0 1px {accent}, 0 0 0 4px {accent_soft}; }
S .openui-textarea textview, S .openui-textarea textview text { background: transparent; }
S .openui-textarea.error { border-color: {danger}; }
S button.openui-button { min-height: 36px; padding: 0 16px; border-radius: 10px; font-weight: 650; }
S button.openui-button:focus-visible, S button.openui-icon-button:focus-visible { outline: 2px solid {accent}; outline-offset: 2px; }
S button.suggested-action { background: {accent_fill}; color: {on_accent}; box-shadow: 0 1px 2px {shadow}, inset 0 1px rgba(255,255,255,0.14); }
S button.suggested-action:hover { background: {accent_fill_hover}; }
S button.destructive-action { background: {danger_fill}; color: {on_accent}; }
S button.openui-btn-solid.openui-color-success { background: {success_fill}; color: {on_accent}; }
S button.openui-btn-outline { background: transparent; box-shadow: inset 0 0 0 1px {border_strong}; }
S button.openui-btn-outline:hover { background: {surface}; }
S button.openui-btn-soft { background: {accent_soft}; color: {accent_text}; }
S button.openui-btn-soft:hover { background: alpha({accent}, 0.2); }
S button.openui-btn-soft.openui-color-danger { background: {danger_soft}; color: {danger}; }
S button.openui-btn-soft.openui-color-success { background: {success_soft}; color: {success}; }
S button.openui-btn-outline.openui-color-danger, S button.openui-btn-ghost.openui-color-danger { color: {danger}; }
S button.openui-btn-outline.openui-color-success, S button.openui-btn-ghost.openui-color-success { color: {success}; }
S button.openui-size-sm { min-height: 28px; padding: 2px 12px; font-size: 0.9em; border-radius: 8px; }
S button.openui-size-lg { min-height: 46px; padding: 8px 24px; font-size: 1.08em; border-radius: 12px; }
S button.openui-pressable { padding: 0; background: {card}; border-radius: 14px; box-shadow: inset 0 0 0 1px {border_strong}; font-weight: normal; }
S button.openui-pressable:hover { background: {surface}; }
S button.openui-pressable.openui-selected { background: {accent_soft}; box-shadow: inset 0 0 0 2px {accent}; }
S .openui-segmented { background-color: {surface_strong}; border-radius: 12px; padding: 3px; }
S .openui-segmented > button { background: transparent; border: none; box-shadow: none; border-radius: 9px; padding: 4px 14px; min-height: 30px; color: {muted}; font-weight: 650; outline-offset: -2px; }
S .openui-segmented > button:hover { color: {ink}; background: {surface}; }
S .openui-segmented > button:checked { background: {raised}; color: {ink}; box-shadow: 0 1px 2px {shadow}, 0 0 0 1px {border}; }
S .openui-radio-pills button { border-radius: 9999px; padding: 4px 16px; background: {surface_strong}; box-shadow: none; font-weight: 600; }
S .openui-radio-pills button:checked { background: {accent_fill}; color: {on_accent}; }
S .openui-radio-card { border-radius: 14px; padding: 12px 16px; background: {card}; box-shadow: inset 0 0 0 1px {border_strong}; }
S .openui-radio-card:hover { background: {surface}; }
S .openui-radio-card:checked { background: {accent_soft}; box-shadow: inset 0 0 0 2px {accent}; color: inherit; }
S .openui-radio-card label { font-weight: normal; }
S .openui-radio-card .openui-radio-title { font-weight: 650; }
S check:checked, S radio:checked { background-color: {accent_fill}; color: {on_accent}; }
S scale trough { background-color: {surface_strong}; border-radius: 999px; }
S scale highlight { background-color: {accent_fill}; border-radius: 999px; }
S scale slider { background-color: {raised}; box-shadow: 0 0 0 1px {border_strong}, 0 2px 6px {shadow}; }
S .openui-slider-readout { font-feature-settings: "tnum"; color: {muted}; font-weight: 600; }
S .openui-timer { padding: 14px 16px; border-radius: 14px; background: {surface}; }
S .openui-timer-clock { font-size: 2.2em; font-weight: 800; letter-spacing: -0.5px; font-feature-settings: "tnum"; }
S .openui-timer.openui-timer-running .openui-timer-clock { color: {accent_text}; }
S .openui-timer.openui-timer-done .openui-timer-clock { color: {success}; }
S checkbutton .openui-strike { opacity: 0.6; }
"#;

/// High contrast only (M5): placeholders and dimmed text at full strength and filled buttons on
/// the scheme's accent, so body text reaches WCAG AAA (7:1) on the rendered pixels.
const HC_CSS: &str = r#"
S .openui-placeholder, S .openui-field-description, S .openui-slider-readout { opacity: 1; }
S text > placeholder, S textview > text > placeholder { opacity: 1; color: {muted}; }
S button.openui-btn-solid.suggested-action, S .openui-segmented > button:checked, S .openui-radio-pills button:checked { background: {accent_fill}; color: {on_accent}; }
S .openui-segmented > button { color: {ink}; }
S .openui-card, S .openui-table, S button.openui-pressable { border-color: {border_strong}; }
"#;

/// Motion (0.2): press feedback and state transitions, only while the view's motion is on
/// (`motion.rs` sets `openui-motion` on the view root when `ViewOptions::motion` and the
/// desktop's `gtk-enable-animations` allow it). `M ` is the scope plus `.openui-motion`.
const MOTION_CSS: &str = r#"
M button.openui-button, M button.openui-icon-button, M button.openui-pressable, M .openui-radio-card, M .openui-segmented > button, M .openui-radio-pills button, M .openui-carousel-nav { transition: transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1), background-color 180ms ease-out, box-shadow 220ms ease-out, color 180ms ease-out; }
M button.openui-button:active, M button.openui-icon-button:active, M .openui-radio-pills button:active, M .openui-carousel-nav:active { transform: scale(0.96); }
M button.openui-pressable:active, M .openui-radio-card:active { transform: scale(0.98); }
M .openui-segmented > button:active { transform: scale(0.97); }
M button.openui-pressable:hover { box-shadow: inset 0 0 0 1px {border_strong}, {shadow_raised}; }
"#;

const MAX_RAW_RULES: usize = 256;

thread_local! {
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static RAW: RefCell<BTreeMap<String, String>> = const { RefCell::new(BTreeMap::new()) };
    static DIRTY: Cell<bool> = const { Cell::new(false) };
    static FOLLOWERS: RefCell<Vec<glib::WeakRef<gtk::Widget>>> = const { RefCell::new(Vec::new()) };
    static WATCHING: Cell<bool> = const { Cell::new(false) };
}

fn rgba_css(c: &gtk::gdk::RGBA) -> String {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("rgba({},{},{},{:.3})", ch(c.red()), ch(c.green()), ch(c.blue()), c.alpha().clamp(0.0, 1.0))
}

fn rgba_hex(c: &gtk::gdk::RGBA) -> String {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("{:02x}{:02x}{:02x}{:02x}", ch(c.red()), ch(c.green()), ch(c.blue()), ch(c.alpha()))
}

/// The class name for a validated raw value; adds its rule to the stylesheet on first use.
pub(crate) fn raw_class(rule: RawRule) -> String {
    let (class, decl) = match rule {
        RawRule::Fg(c) => (format!("openui-raw-fg-{}", rgba_hex(&c)), format!("color: {};", rgba_css(&c))),
        RawRule::Bg(c) => (format!("openui-raw-bg-{}", rgba_hex(&c)), format!("background-color: {};", rgba_css(&c))),
        RawRule::Radius(px) => {
            let px = px.min(999);
            (format!("openui-raw-radius-{px}"), format!("border-radius: {px}px;"))
        }
    };
    RAW.with(|raw| {
        let mut raw = raw.borrow_mut();
        if !raw.contains_key(&class) && raw.len() < MAX_RAW_RULES {
            raw.insert(class.clone(), decl);
            DIRTY.with(|d| d.set(true));
        }
    });
    if DIRTY.with(Cell::get) {
        reload();
    }
    class
}

fn fill(template: &str, scope: &str, p: &Palette) -> String {
    let motion = format!("{scope}.{} ", crate::motion::MOTION_CLASS);
    let mut out =
        template.replace("M ", &motion).replace("S ", &format!("{scope} ")).replace("S {", &format!("{scope} {{"));
    for (name, value) in tokens(p) {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// Every palette token by its template name.
fn tokens(p: &Palette) -> [(&'static str, &'static str); 35] {
    [
        ("canvas", p.canvas),
        ("card", p.card),
        ("ink", p.ink),
        ("muted", p.muted),
        ("faint", p.faint),
        ("surface_strong", p.surface_strong),
        ("surface", p.surface),
        ("raised", p.raised),
        ("border_strong", p.border_strong),
        ("border", p.border),
        ("field_border", p.field_border),
        ("field", p.field),
        ("accent_text", p.accent_text),
        ("accent_fill_hover", p.accent_fill_hover),
        ("accent_fill", p.accent_fill),
        ("accent_soft", p.accent_soft),
        ("accent", p.accent),
        ("on_accent", p.on_accent),
        ("shadow_card", p.shadow_card),
        ("shadow_raised", p.shadow_raised),
        ("shadow", p.shadow),
        ("info_soft", p.info_soft),
        ("info", p.info),
        ("success_soft", p.success_soft),
        ("success_fill", p.success_fill),
        ("success", p.success),
        ("warning_soft", p.warning_soft),
        ("warning", p.warning),
        ("danger_soft", p.danger_soft),
        ("danger_fill", p.danger_fill),
        ("danger", p.danger),
        ("purple_soft", p.purple_soft),
        ("purple", p.purple),
        ("pink_soft", p.pink_soft),
        ("pink", p.pink),
    ]
}

/// The whole stylesheet: every scheme, then the token color classes, then generated rules,
/// so explicit color props win over component defaults of the same specificity.
pub(crate) fn stylesheet() -> String {
    let mut css = String::new();
    for scheme in Scheme::ALL {
        let p = scheme.palette();
        let scope = format!(".openui-view.{}", scheme.class());
        css.push_str(&fill(COMPONENT_CSS, &scope, &p));
        css.push_str(&fill(FORMS_CSS, &scope, &p));
        css.push_str(&fill(crate::widgets::openui_default::CSS, &scope, &p));
        if matches!(scheme, Scheme::HcLight | Scheme::HcDark) {
            css.push_str(&fill(HC_CSS, &scope, &p));
        }
        css.push_str(&fill(MOTION_CSS, &scope, &p));
        let fg = [
            ("ink", p.ink),
            ("muted", p.muted),
            ("faint", p.faint),
            ("canvas", p.canvas),
            ("surface", p.surface),
            ("info", p.info),
            ("success", p.success),
            ("warning", p.warning),
            ("danger", p.danger),
            ("purple", p.purple),
            ("pink", p.pink),
        ];
        for (name, value) in fg {
            let _ = writeln!(css, "{scope} .openui-node.openui-fg-{name} {{ color: {value}; }}");
        }
        for (i, value) in CHART.iter().enumerate() {
            let _ = writeln!(css, "{scope} .openui-node.openui-fg-chart{} {{ color: {value}; }}", i + 1);
            let _ = writeln!(css, "{scope} .openui-node.openui-bg-chart{} {{ background-color: {value}; }}", i + 1);
        }
        let bg = [
            ("ink", p.ink),
            ("muted", p.muted),
            ("faint", p.faint),
            ("canvas", p.canvas),
            ("surface", p.surface),
            ("surface-strong", p.surface_strong),
            ("border", p.border),
            ("info", p.info_soft),
            ("success", p.success_soft),
            ("warning", p.warning_soft),
            ("danger", p.danger_soft),
            ("purple", p.purple_soft),
            ("pink", p.pink_soft),
        ];
        for (name, value) in bg {
            let _ = writeln!(css, "{scope} .openui-node.openui-bg-{name} {{ background-color: {value}; }}");
        }
        // Text on a solid ink background reads in the canvas color.
        let _ = writeln!(css, "{scope} .openui-node.openui-bg-ink {{ color: {}; }}", p.canvas);
        RAW.with(|raw| {
            for (class, decl) in raw.borrow().iter() {
                let _ = writeln!(css, "{scope} .openui-node.{class} {{ {decl} }}");
            }
        });
    }
    css
}

fn reload() {
    DIRTY.with(|d| d.set(false));
    PROVIDER.with(|p| {
        if let Some(provider) = p.borrow().as_ref() {
            provider.load_from_string(&stylesheet());
        }
    });
}

/// Installs the scoped stylesheet on the default display (idempotent).
pub(crate) fn ensure_css() {
    if PROVIDER.with(|p| p.borrow().is_some()) {
        return;
    }
    let Some(display) = gtk::gdk::Display::default() else { return };
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&stylesheet());
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    PROVIDER.with(|p| *p.borrow_mut() = Some(provider));
    DIRTY.with(|d| d.set(false));
}

/// Applies the theme's scheme class to a view's root container. `System` and
/// `HighContrast` keep following the system preference until another theme is set.
pub(crate) fn apply(container: &gtk::Widget, theme: Theme) {
    let (dark, hc) = system_preference();
    let scheme = match theme {
        Theme::Light => Scheme::Light,
        Theme::Dark => Scheme::Dark,
        Theme::HighContrast => {
            if dark {
                Scheme::HcDark
            } else {
                Scheme::HcLight
            }
        }
        Theme::System => match (dark, hc) {
            (false, false) => Scheme::Light,
            (true, false) => Scheme::Dark,
            (false, true) => Scheme::HcLight,
            (true, true) => Scheme::HcDark,
        },
    };
    for s in Scheme::ALL {
        if s != scheme {
            container.remove_css_class(s.class());
        }
    }
    container.add_css_class(scheme.class());
    // Kept for hosts that styled the M0 classes.
    crate::widgets::style::toggle_class(container, "openui-dark", matches!(scheme, Scheme::Dark | Scheme::HcDark));
    crate::widgets::style::toggle_class(container, "openui-light", matches!(scheme, Scheme::Light | Scheme::HcLight));
    let follows = matches!(theme, Theme::System | Theme::HighContrast);
    crate::widgets::style::toggle_class(container, "openui-follow-system", follows);
    crate::widgets::style::toggle_class(container, "openui-theme-hc", theme == Theme::HighContrast);
    if follows {
        FOLLOWERS.with(|f| {
            let mut f = f.borrow_mut();
            f.retain(|w| w.upgrade().is_some());
            if !f.iter().any(|w| w.upgrade().as_ref() == Some(container)) {
                f.push(container.downgrade());
            }
        });
        watch_system();
    }
}

/// Re-applies the scheme of every view that follows the system preference.
fn system_changed() {
    let live: Vec<gtk::Widget> = FOLLOWERS.with(|f| f.borrow().iter().filter_map(|w| w.upgrade()).collect());
    for w in live {
        if w.has_css_class("openui-follow-system") {
            let theme = if w.has_css_class("openui-theme-hc") { Theme::HighContrast } else { Theme::System };
            apply(&w, theme);
        }
    }
}

/// `(prefers dark, prefers high contrast)`.
#[cfg(feature = "adwaita")]
fn system_preference() -> (bool, bool) {
    if adw::is_initialized() {
        let sm = adw::StyleManager::default();
        return (sm.is_dark(), sm.is_high_contrast());
    }
    gtk_settings_preference()
}

#[cfg(not(feature = "adwaita"))]
fn system_preference() -> (bool, bool) {
    gtk_settings_preference()
}

fn gtk_settings_preference() -> (bool, bool) {
    let Some(settings) = gtk::Settings::default() else { return (false, false) };
    let name = settings.gtk_theme_name().map(|n| n.to_lowercase()).unwrap_or_default();
    let dark = settings.is_gtk_application_prefer_dark_theme() || name.ends_with("-dark") || name.ends_with(":dark");
    let hc = name.contains("highcontrast") || name.contains("high-contrast");
    (dark, hc)
}

/// Connects the system-preference signals once per thread.
fn watch_system() {
    if WATCHING.with(|w| w.replace(true)) {
        return;
    }
    if let Some(settings) = gtk::Settings::default() {
        settings.connect_gtk_application_prefer_dark_theme_notify(|_| system_changed());
        settings.connect_gtk_theme_name_notify(|_| system_changed());
    }
    #[cfg(feature = "adwaita")]
    if adw::is_initialized() {
        let sm = adw::StyleManager::default();
        sm.connect_dark_notify(|_| system_changed());
        sm.connect_high_contrast_notify(|_| system_changed());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stylesheet_is_scoped_and_complete() {
        let css = stylesheet();
        for line in css.lines().filter(|l| !l.trim().is_empty()) {
            assert!(line.starts_with(".openui-view.openui-scheme-"), "unscoped rule: {line}");
            assert!(!line.contains('{') || !line.contains("{canvas}"), "unfilled token: {line}");
        }
        assert!(!css.contains("{ink}") && !css.contains("{muted}") && !css.contains("{accent}"));
        // Shadow tokens are composed into lists: `none` there is a parse error in GTK.
        assert!(!css.contains(", none") && !css.contains("none,"), "`none` inside a value list");
        for s in Scheme::ALL {
            assert!(css.contains(s.class()));
        }
    }

    /// A CSS color over an opaque background (alpha blended), as rendered.
    fn over(fg: &str, bg: &str) -> [f64; 3] {
        let f = gtk::gdk::RGBA::parse(fg).unwrap();
        let b = gtk::gdk::RGBA::parse(bg).unwrap();
        let a = f.alpha() as f64;
        let mix = |x: f32, y: f32| x as f64 * a + y as f64 * (1.0 - a);
        [mix(f.red(), b.red()), mix(f.green(), b.green()), mix(f.blue(), b.blue())]
    }

    fn lum(c: [f64; 3]) -> f64 {
        let lin = |v: f64| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    }

    fn ratio(a: [f64; 3], b: [f64; 3]) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    fn hex(c: [f64; 3]) -> String {
        let ch = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", ch(c[0]), ch(c[1]), ch(c[2]))
    }

    fn is_hc(s: Scheme) -> bool {
        matches!(s, Scheme::HcLight | Scheme::HcDark)
    }

    #[test]
    fn palettes_keep_text_contrast() {
        // Text tokens on canvas and on card: WCAG AA 4.5:1, AAA 7:1 in high contrast.
        for s in Scheme::ALL {
            let p = s.palette();
            let min = if is_hc(s) { 7.0 } else { 4.5 };
            for fg in [p.ink, p.muted, p.info, p.success, p.warning, p.danger, p.purple, p.pink, p.accent_text] {
                for bg in [p.canvas, p.card, p.field] {
                    let bg = over(bg, p.canvas);
                    let r = ratio(over(fg, &hex(bg)), bg);
                    assert!(r >= min, "{s:?}: {fg} on {} is {r:.2}:1", hex(bg));
                }
            }
        }
    }

    #[test]
    fn filled_controls_and_badges_keep_text_contrast() {
        for s in Scheme::ALL {
            let p = s.palette();
            let min = if is_hc(s) { 7.0 } else { 4.5 };
            // Text on solid fills (primary, hover, success, danger, radio pills).
            for fill in [p.accent_fill, p.accent_fill_hover, p.success_fill, p.danger_fill] {
                let r = ratio(over(p.on_accent, fill), over(fill, p.card));
                assert!(r >= min, "{s:?}: {} on {fill} is {r:.2}:1", p.on_accent);
            }
            // Badge and soft-button text on its tint, over the card and the canvas.
            for (fg, tint) in [
                (p.info, p.info_soft),
                (p.success, p.success_soft),
                (p.warning, p.warning_soft),
                (p.danger, p.danger_soft),
                (p.purple, p.purple_soft),
                (p.pink, p.pink_soft),
                (p.accent_text, p.accent_soft),
                (p.ink, p.surface_strong),
            ] {
                for base in [p.card, p.canvas] {
                    let bg = over(tint, base);
                    let r = ratio(over(fg, &hex(bg)), bg);
                    assert!(r >= min, "{s:?}: {fg} on {tint} over {base} is {r:.2}:1");
                }
            }
            // Selected segment and unselected segment labels.
            let track = over(p.surface_strong, p.card);
            let r = ratio(over(p.muted, &hex(track)), track);
            let seg_min = if is_hc(s) { 7.0 } else { 4.5 };
            assert!(r >= seg_min || is_hc(s), "{s:?}: segment label {r:.2}:1");
        }
    }

    #[test]
    fn rings_and_chart_series_are_visible() {
        // Non-text contrast (WCAG 1.4.11): focus rings / selection outlines 3:1 on card,
        // canvas and fields; chart series 3:1 on the light and the dark card.
        for s in Scheme::ALL {
            let p = s.palette();
            for bg in [p.card, p.canvas, p.field] {
                let r = ratio(over(p.accent, bg), over(bg, p.canvas));
                assert!(r >= 3.0, "{s:?}: accent {} on {bg} is {r:.2}:1", p.accent);
            }
        }
        for c in CHART {
            for card in [LIGHT.card, DARK.card] {
                let r = ratio(over(c, card), over(card, card));
                assert!(r >= 3.0, "chart {c} on {card} is {r:.2}:1");
            }
        }
    }

    #[test]
    fn every_token_is_a_parsable_color() {
        for s in Scheme::ALL {
            for (name, value) in tokens(&s.palette()) {
                if name.starts_with("shadow_") {
                    continue;
                }
                assert!(gtk::gdk::RGBA::parse(value).is_ok(), "{s:?}: {name} = {value}");
            }
        }
    }

    #[test]
    fn motion_rules_are_scoped_to_the_motion_class() {
        let css = stylesheet();
        for line in css.lines().filter(|l| l.contains("transition") || l.contains("transform")) {
            assert!(line.contains(".openui-motion "), "motion rule outside the motion scope: {line}");
        }
    }
}
