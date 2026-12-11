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

/// Semantic color tokens of one scheme (CSS color values).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    pub canvas: &'static str,
    pub card: &'static str,
    pub ink: &'static str,
    pub muted: &'static str,
    pub faint: &'static str,
    pub surface: &'static str,
    pub surface_strong: &'static str,
    pub border: &'static str,
    pub border_strong: &'static str,
    pub accent: &'static str,
    pub accent_text: &'static str,
    pub shadow: &'static str,
    pub info: &'static str,
    pub info_soft: &'static str,
    pub success: &'static str,
    pub success_soft: &'static str,
    pub warning: &'static str,
    pub warning_soft: &'static str,
    pub danger: &'static str,
    pub danger_soft: &'static str,
    pub purple: &'static str,
    pub purple_soft: &'static str,
    pub pink: &'static str,
    pub pink_soft: &'static str,
}

const LIGHT: Palette = Palette {
    canvas: "#fafafa",
    card: "#ffffff",
    ink: "#1f1f24",
    muted: "rgba(31,31,36,0.66)",
    faint: "rgba(31,31,36,0.48)",
    surface: "rgba(31,31,36,0.045)",
    surface_strong: "rgba(31,31,36,0.08)",
    border: "rgba(31,31,36,0.11)",
    border_strong: "rgba(31,31,36,0.2)",
    accent: "#3584e4",
    accent_text: "#1c63c7",
    shadow: "rgba(0,0,6,0.07)",
    info: "#1c63c7",
    info_soft: "rgba(53,132,228,0.13)",
    success: "#1b7a4b",
    success_soft: "rgba(46,194,126,0.16)",
    warning: "#8a5d00",
    warning_soft: "rgba(229,165,10,0.2)",
    danger: "#c01c28",
    danger_soft: "rgba(224,27,36,0.12)",
    purple: "#7a3a98",
    purple_soft: "rgba(145,65,172,0.13)",
    pink: "#b3245e",
    pink_soft: "rgba(224,27,120,0.12)",
};

const DARK: Palette = Palette {
    canvas: "#242424",
    card: "#303030",
    ink: "#f3f3f5",
    muted: "rgba(243,243,245,0.68)",
    faint: "rgba(243,243,245,0.5)",
    surface: "rgba(255,255,255,0.06)",
    surface_strong: "rgba(255,255,255,0.1)",
    border: "rgba(255,255,255,0.12)",
    border_strong: "rgba(255,255,255,0.22)",
    accent: "#3584e4",
    accent_text: "#82b4f0",
    shadow: "rgba(0,0,0,0.25)",
    info: "#82b4f0",
    info_soft: "rgba(53,132,228,0.24)",
    success: "#7ee2a0",
    success_soft: "rgba(46,194,126,0.2)",
    warning: "#f5d45e",
    warning_soft: "rgba(229,165,10,0.2)",
    danger: "#ff8a7a",
    danger_soft: "rgba(224,27,36,0.24)",
    purple: "#d9a2e8",
    purple_soft: "rgba(145,65,172,0.3)",
    pink: "#f59ac0",
    pink_soft: "rgba(224,27,120,0.24)",
};

const HC_LIGHT: Palette = Palette {
    canvas: "#ffffff",
    card: "#ffffff",
    ink: "#000000",
    muted: "rgba(0,0,0,0.86)",
    faint: "rgba(0,0,0,0.76)",
    surface: "rgba(0,0,0,0.06)",
    surface_strong: "rgba(0,0,0,0.12)",
    border: "rgba(0,0,0,0.7)",
    border_strong: "#000000",
    accent: "#0b4f9e",
    accent_text: "#0a3f80",
    shadow: "rgba(0,0,0,0)",
    info: "#0a3f80",
    info_soft: "rgba(11,79,158,0.14)",
    success: "#0b5a32",
    success_soft: "rgba(11,90,50,0.14)",
    warning: "#5c3d00",
    warning_soft: "rgba(140,95,0,0.18)",
    danger: "#930d18",
    danger_soft: "rgba(147,13,24,0.13)",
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
    border: "rgba(255,255,255,0.75)",
    border_strong: "#ffffff",
    accent: "#99c1f1",
    accent_text: "#b5d3f7",
    shadow: "rgba(0,0,0,0)",
    info: "#b5d3f7",
    info_soft: "rgba(153,193,241,0.22)",
    success: "#a3f0bd",
    success_soft: "rgba(143,240,164,0.2)",
    warning: "#ffe58a",
    warning_soft: "rgba(248,228,92,0.2)",
    danger: "#ffaaa0",
    danger_soft: "rgba(255,123,99,0.24)",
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

/// Chart colors are the same in every scheme (upstream defaults).
pub(crate) const CHART: [&str; 6] = ["#0285ff", "#00a67d", "#8b5cf6", "#f4a340", "#e46d91", "#4b9ca6"];

/// Stylesheet template for one scheme. `S` is the scope (`.openui-view.openui-scheme-x`),
/// the other `{name}` placeholders are palette tokens.
const COMPONENT_CSS: &str = r#"
S { background-color: {canvas}; color: {ink}; }
S label { color: inherit; }
S label link { color: {accent_text}; }
S label link:hover { text-decoration: underline; }
S .openui-title { font-weight: 700; }
S .openui-title.openui-size-sm { font-size: 11.5pt; }
S .openui-title.openui-size-md { font-size: 13pt; letter-spacing: -0.2px; }
S .openui-title.openui-size-lg { font-size: 16pt; letter-spacing: -0.4px; }
S .openui-title.openui-size-xl { font-size: 19pt; letter-spacing: -0.6px; }
S .openui-title.openui-size-2xl { font-size: 24pt; letter-spacing: -0.8px; }
S .openui-title.openui-size-3xl { font-size: 30pt; letter-spacing: -1px; }
S .openui-text { font-size: 11.5pt; }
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
S .openui-caption { color: {muted}; font-size: 9.75pt; }
S .openui-label { font-weight: 600; font-size: 10.5pt; }
S .openui-card { background-color: {card}; border: 1px solid {border}; border-radius: 14px; box-shadow: 0 1px 3px {shadow}; font-size: 10.5pt; }
S .openui-card.openui-variant-soft { background-color: {surface}; border-color: transparent; box-shadow: none; }
S .openui-card .openui-card { border-radius: 12px; box-shadow: none; }
S .openui-card > .openui-title.openui-size-lg, S .openui-card > .openui-title.openui-size-xl, S .openui-card > .openui-title.openui-size-2xl, S .openui-card > .openui-title.openui-size-3xl { font-size: 13.5pt; letter-spacing: -0.3px; }
S .openui-card > .openui-text.openui-size-md, S .openui-card > .openui-text.openui-size-default { font-size: 11pt; }
S .openui-card > .openui-title.openui-size-sm:first-child, S .openui-card > .openui-title.openui-size-md:first-child { font-size: 10.5pt; font-weight: 600; }
S .openui-card > .openui-title.openui-size-sm:first-child + .openui-text, S .openui-card > .openui-title.openui-size-md:first-child + .openui-text, S .openui-card > .openui-title.openui-size-sm:first-child + .openui-caption, S .openui-card > .openui-title.openui-size-md:first-child + .openui-caption { color: {muted}; font-size: 9.75pt; }
S .openui-grid > .openui-col > .openui-text.openui-size-default, S .openui-carousel-item > .openui-col > .openui-text.openui-size-default { font-size: 11pt; }
S .openui-bordered { border: 1px solid {border}; }
S .openui-radius-sm { border-radius: 6px; }
S .openui-radius-md { border-radius: 10px; }
S .openui-radius-lg { border-radius: 12px; }
S .openui-radius-xl { border-radius: 14px; }
S .openui-radius-full { border-radius: 999px; }
S .openui-divider { background-color: {border}; min-height: 1px; min-width: 1px; }
S .openui-badge { background-color: {surface_strong}; color: {ink}; border-radius: 999px; padding: 3px 10px; font-size: 9.75pt; font-weight: 600; min-height: 18px; }
S .openui-badge.openui-tone-info { background-color: {info_soft}; color: {info}; }
S .openui-badge.openui-tone-success { background-color: {success_soft}; color: {success}; }
S .openui-badge.openui-tone-warning { background-color: {warning_soft}; color: {warning}; }
S .openui-badge.openui-tone-danger { background-color: {danger_soft}; color: {danger}; }
S .openui-badge.openui-tone-purple { background-color: {purple_soft}; color: {purple}; }
S .openui-badge.openui-tone-pink { background-color: {pink_soft}; color: {pink}; }
S .openui-badge image { color: inherit; margin-left: -2px; }
S .openui-link { color: {accent_text}; padding: 0; margin: 0; min-height: 0; min-width: 0; background: none; border: none; box-shadow: none; font-weight: 500; }
S .openui-link:hover label { text-decoration-line: underline; }
S .openui-link:focus-visible { outline: 2px solid {accent}; outline-offset: 2px; border-radius: 4px; }
S .openui-link image { color: inherit; }
S .openui-link-plain { color: {ink}; }
S .openui-quote { background-color: {surface}; border-left: 3px solid {ink}; border-radius: 0 12px 12px 0; padding: 14px 16px; }
S .openui-quote-text { font-size: 11.5pt; }
S .openui-quote-cite { color: {muted}; font-size: 9.75pt; }
S .openui-code { background-color: {surface}; border: 1px solid {border}; border-radius: 10px; }
S .openui-code-head { padding: 2px 4px 2px 12px; border-bottom: 1px solid {border}; }
S .openui-code-lang { color: {muted}; font-size: 9pt; font-weight: 600; }
S .openui-code-copy { min-height: 24px; padding: 2px 8px; font-size: 9pt; color: {muted}; background: none; border: none; box-shadow: none; }
S .openui-code-copy:hover { background-color: {surface_strong}; color: {ink}; }
S .openui-code-body { font-family: monospace; font-size: 10pt; padding: 10px 12px; }
S .openui-list-bullet { color: {muted}; font-weight: 700; }
S .openui-list-number { color: {muted}; font-feature-settings: "tnum"; font-weight: 600; }
S .openui-list-chip { background-color: {surface_strong}; color: {ink}; border-radius: 999px; min-width: 22px; min-height: 22px; font-size: 9pt; font-weight: 700; }
S .openui-list-marker-text { color: {muted}; font-weight: 600; font-feature-settings: "tnum"; }
S .openui-list-line { background-color: {border_strong}; min-width: 2px; margin-top: 4px; }
S .openui-list, S .openui-listitem { font-size: 11.5pt; }
S .openui-card .openui-list, S .openui-card .openui-listitem { font-size: 11pt; }
S .openui-listitem-title { font-weight: 600; }
S .openui-listitem-description { color: {muted}; font-size: 10pt; }
S .openui-carousel-nav { min-width: 34px; min-height: 34px; padding: 0; border-radius: 999px; background-color: alpha({card}, 0.88); color: {ink}; border: 1px solid {border}; box-shadow: 0 2px 8px {shadow}; }
S .openui-carousel-item:focus-visible { outline: 2px solid {accent}; outline-offset: -2px; border-radius: 12px; }
S .openui-popover-trigger { font-weight: normal; padding: 0 2px; min-height: 0; min-width: 0; background: none; border: none; box-shadow: none; }
S .openui-popover-trigger:hover { background-color: {surface_strong}; border-radius: 6px; }
S .openui-popover-trigger-text { border-bottom: 1px dotted {muted}; }
S .openui-popover-content { padding: 4px; }
S .openui-icon { color: inherit; }
S .openui-unknown { color: {warning}; background-color: {warning_soft}; border: 1px dashed {warning}; border-radius: 8px; padding: 8px 10px; font-style: italic; }
S .openui-on-dark { color: #ffffff; }
S .openui-on-light { color: #0d0d0d; }
S .openui-on-dark .openui-caption, S .openui-on-dark .openui-fg-muted, S .openui-on-dark .openui-listitem-description, S .openui-on-dark .openui-quote-cite { color: rgba(255,255,255,0.72); }
S .openui-on-light .openui-caption, S .openui-on-light .openui-fg-muted, S .openui-on-light .openui-listitem-description, S .openui-on-light .openui-quote-cite { color: rgba(13,13,13,0.72); }
"#;

/// A rule generated from validated numbers (never from model text).
#[derive(Clone, Copy, Debug)]
pub(crate) enum RawRule {
    Fg(gtk::gdk::RGBA),
    Bg(gtk::gdk::RGBA),
    Radius(u32),
}

/// At most this many generated classes; later ones are ignored (the prop has no effect).
/// Form controls (M2): field frames, button variants, choice groups, slider, timer. Native
/// GTK/libadwaita widgets underneath; only the openui-specific parts are styled here.
/// White text on filled controls sits on #1c71d8 (4.8:1), not the 3.8:1 accent #3584e4
/// (M5 contrast check). No CSS comments in templates: `S ` prefixes every line.
const FORMS_CSS: &str = r#"
S .openui-form { padding: 2px 0; }
S .openui-field-label { font-weight: 600; font-size: 0.92em; }
S .openui-required { color: {danger}; font-weight: 700; }
S .openui-field-error { color: {danger}; font-size: 0.86em; }
S .openui-field-description { font-size: 0.86em; opacity: 0.7; }
S .openui-placeholder { opacity: 0.7; }
S dropdown.openui-select-empty > button > box > stack { opacity: 0; }
S .openui-textarea { border-radius: 8px; border: 1px solid alpha(currentColor, 0.15); background: alpha(currentColor, 0.04); }
S .openui-textarea textview, S .openui-textarea textview text { background: transparent; }
S .openui-textarea.error { border-color: {danger}; }
S button.openui-btn-outline { background: transparent; box-shadow: inset 0 0 0 1px alpha(currentColor, 0.25); }
S button.openui-btn-soft { background: alpha({accent}, 0.16); color: {accent_text}; }
S button.openui-btn-soft.openui-color-danger { background: alpha({danger}, 0.16); color: {danger}; }
S button.openui-btn-soft.openui-color-success { background: alpha({success}, 0.16); color: {success}; }
S button.openui-btn-solid.openui-color-success { background: #1b7f4c; color: #ffffff; }
S button.openui-btn-outline.openui-color-danger, S button.openui-btn-ghost.openui-color-danger { color: {danger}; }
S button.openui-btn-outline.openui-color-success, S button.openui-btn-ghost.openui-color-success { color: {success}; }
S button.openui-size-sm { min-height: 26px; padding: 2px 10px; font-size: 0.9em; }
S button.openui-size-lg { min-height: 44px; padding: 8px 22px; font-size: 1.08em; }
S button.openui-pressable { padding: 0; background: alpha(currentColor, 0.04); border-radius: 12px; box-shadow: inset 0 0 0 1px alpha(currentColor, 0.10); }
S button.openui-pressable:hover { background: alpha(currentColor, 0.08); }
S button.openui-pressable.openui-selected { background: alpha({accent}, 0.14); box-shadow: inset 0 0 0 2px {accent}; }
S button.openui-pressable { font-weight: normal; }
S .openui-segmented button { padding: 4px 14px; }
S .openui-segmented button:checked { background: #1c71d8; color: #ffffff; }
S .openui-radio-pills button { border-radius: 9999px; padding: 4px 14px; }
S .openui-radio-pills button:checked { background: #1c71d8; color: #ffffff; }
S button.openui-btn-solid.suggested-action { background: #1c71d8; color: #ffffff; }
S .openui-radio-card { border-radius: 12px; padding: 10px 14px; background: alpha(currentColor, 0.03); box-shadow: inset 0 0 0 1px alpha(currentColor, 0.14); }
S .openui-radio-card:checked { background: alpha({accent}, 0.12); box-shadow: inset 0 0 0 2px {accent}; color: inherit; }
S .openui-radio-card label { font-weight: normal; }
S .openui-radio-card .openui-radio-title { font-weight: 600; }
S .openui-slider-readout { font-feature-settings: "tnum"; opacity: 0.75; }
S .openui-timer { padding: 12px 14px; border-radius: 12px; background: alpha(currentColor, 0.04); }
S .openui-timer-clock { font-size: 2.1em; font-weight: 700; font-feature-settings: "tnum"; }
S .openui-timer.openui-timer-running .openui-timer-clock { color: {accent_text}; }
S .openui-timer.openui-timer-done .openui-timer-clock { color: {success}; }
S checkbutton .openui-strike { opacity: 0.6; }
"#;

/// High contrast only (M5): placeholders and dimmed text at full strength and filled buttons on
/// the scheme's accent, so body text reaches WCAG AAA (7:1) on the rendered pixels.
const HC_CSS: &str = r#"
S .openui-placeholder, S .openui-field-description, S .openui-slider-readout { opacity: 1; }
S text > placeholder, S textview > text > placeholder { opacity: 1; color: {muted}; }
S button.openui-btn-solid.suggested-action, S .openui-segmented button:checked, S .openui-radio-pills button:checked { background: {accent}; color: {canvas}; }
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
    let mut out = template.replace("S ", &format!("{scope} ")).replace("S {", &format!("{scope} {{"));
    for (name, value) in [
        ("canvas", p.canvas),
        ("card", p.card),
        ("ink", p.ink),
        ("muted", p.muted),
        ("faint", p.faint),
        ("surface_strong", p.surface_strong),
        ("surface", p.surface),
        ("border_strong", p.border_strong),
        ("border", p.border),
        ("accent_text", p.accent_text),
        ("accent", p.accent),
        ("shadow", p.shadow),
        ("info_soft", p.info_soft),
        ("info", p.info),
        ("success_soft", p.success_soft),
        ("success", p.success),
        ("warning_soft", p.warning_soft),
        ("warning", p.warning),
        ("danger_soft", p.danger_soft),
        ("danger", p.danger),
        ("purple_soft", p.purple_soft),
        ("purple", p.purple),
        ("pink_soft", p.pink_soft),
        ("pink", p.pink),
    ] {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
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
        if matches!(scheme, Scheme::HcLight | Scheme::HcDark) {
            css.push_str(&fill(HC_CSS, &scope, &p));
        }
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
        for s in Scheme::ALL {
            assert!(css.contains(s.class()));
        }
    }

    #[test]
    fn palettes_keep_text_contrast() {
        // Ink on canvas and on card must stay readable (WCAG AA 4.5:1) in every scheme.
        fn lum(hex: &str) -> f64 {
            let rgba = gtk::gdk::RGBA::parse(hex).unwrap();
            let lin = |v: f32| {
                let v = v as f64;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * lin(rgba.red()) + 0.7152 * lin(rgba.green()) + 0.0722 * lin(rgba.blue())
        }
        fn ratio(a: &str, b: &str) -> f64 {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        }
        for s in Scheme::ALL {
            let p = s.palette();
            for fg in [p.ink, p.info, p.success, p.warning, p.danger, p.purple, p.pink, p.accent_text] {
                for bg in [p.canvas, p.card] {
                    let r = ratio(fg, bg);
                    let min = if matches!(s, Scheme::HcLight | Scheme::HcDark) { 7.0 } else { 4.5 };
                    assert!(r >= min, "{s:?}: {fg} on {bg} is {r:.2}:1");
                }
            }
        }
    }
}
