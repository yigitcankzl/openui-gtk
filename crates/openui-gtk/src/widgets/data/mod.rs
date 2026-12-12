//! Data, media and drawing components (milestone M3): `Table`, `Chart`, `Svg` and its shapes,
//! `Markdown`, `Math`, `Image`, `Icon`, `Flashcard`, `Celebration`, plus the web-only
//! `YouTube` and `HtmlView` shown as safe native placeholders.
//!
//! Pure logic (geometry, chart math, TeX parsing and layout, markdown blocks) lives in
//! modules with no widget code so it is unit-tested without a display.

use std::rc::Rc;

use crate::registry::Registry;

pub(crate) mod area;
pub(crate) mod chart;
pub(crate) mod chart_math;
pub(crate) mod icon;
pub(crate) mod image;
pub(crate) mod markdown;
pub(crate) mod math;
mod math_symbols;
pub(crate) mod math_tex;
pub(crate) mod paint;
pub(crate) mod play;
pub(crate) mod svg;
pub(crate) mod svg_geom;
pub(crate) mod table;
pub mod testing;

/// Scoped styles of the data widgets, installed once per display beside the base sheet
/// (`theme.rs` stays untouched). Colors derive from `currentColor`, so they follow light,
/// dark and the host theme.
const DATA_CSS: &str = "
.openui-view .openui-table { border: 1px solid alpha(currentColor, 0.12); border-radius: 12px; }
.openui-view .openui-table columnview { background: transparent; }
.openui-view .openui-table columnview > header > button { padding: 8px 12px; font-weight: 600; font-size: 0.92em; color: alpha(currentColor, 0.7); background: alpha(currentColor, 0.03); border-bottom: 1px solid alpha(currentColor, 0.1); box-shadow: none; }
.openui-view .openui-table columnview > listview > row { padding: 0; }
.openui-view .openui-table columnview > listview > row > cell { padding: 8px 12px; }
.openui-view .openui-table .openui-table-empty { color: alpha(currentColor, 0.7); }
.openui-view .openui-table-no-rows { padding: 16px; color: alpha(currentColor, 0.7); }
.openui-view .openui-chart-legend-chip { background: alpha(currentColor, 0.05); border-radius: 999px; padding: 4px 11px 4px 9px; }
.openui-view .openui-chart-legend flowboxchild { padding: 0; }
.openui-view .openui-chart-legend-label { font-size: 0.95em; color: alpha(currentColor, 0.8); }
.openui-view .openui-chart-legend-value { font-size: 0.95em; font-weight: 600; font-feature-settings: 'tnum'; }
.openui-view .openui-chart-data-toggle { font-size: 0.88em; padding: 2px 8px; min-height: 0; color: alpha(currentColor, 0.7); }
.openui-view .openui-chart-table { padding: 8px 2px; }
.openui-view .openui-chart-table-head { font-weight: 600; }
.openui-view .openui-md-heading { font-weight: 640; }
.openui-view .openui-md-h1 { font-size: 1.45em; }
.openui-view .openui-md-h2 { font-size: 1.25em; }
.openui-view .openui-md-h3 { font-size: 1.08em; }
.openui-view .openui-md-marker { color: alpha(currentColor, 0.7); font-feature-settings: 'tnum'; }
.openui-view .openui-md-quote { border-left: 3px solid alpha(currentColor, 0.18); padding-left: 12px; color: alpha(currentColor, 0.78); }
.openui-view .openui-md-codeblock { background: alpha(currentColor, 0.05); border-radius: 8px; }
.openui-view .openui-md-code { font-family: monospace; font-size: 0.92em; padding: 10px 12px; }
.openui-view .openui-md-table-scroll { border: 1px solid alpha(currentColor, 0.12); border-radius: 8px; }
.openui-view .openui-md-th { font-weight: 600; padding: 6px 10px; border-bottom: 1px solid alpha(currentColor, 0.14); background: alpha(currentColor, 0.03); }
.openui-view .openui-md-td { padding: 6px 10px; border-bottom: 1px solid alpha(currentColor, 0.07); }
.openui-view .openui-md-rule { margin-top: 6px; margin-bottom: 6px; }
.openui-view button.openui-flashcard { min-height: 168px; padding: 0; border-radius: 14px; border: 1px solid alpha(currentColor, 0.12); background: alpha(currentColor, 0.015); box-shadow: none; color: inherit; }
.openui-view button.openui-flashcard:hover { border-color: alpha(currentColor, 0.24); }
.openui-view button.openui-flashcard:checked { background: alpha(currentColor, 0.045); color: inherit; }
.openui-view .openui-flashcard-face { padding: 20px 18px 8px 18px; }
.openui-view .openui-flashcard-front .openui-flashcard-word { font-size: 21px; font-weight: 640; letter-spacing: -0.4px; }
.openui-view .openui-flashcard-back .openui-flashcard-word { font-size: 16px; font-weight: 560; }
.openui-view .openui-flashcard-hint { font-size: 0.85em; color: alpha(currentColor, 0.7); margin-bottom: 10px; }
.openui-view .openui-embed { border: 1px solid alpha(currentColor, 0.12); border-radius: 12px; padding: 14px 16px; background: alpha(currentColor, 0.03); }
.openui-view .openui-embed-title { font-weight: 600; }
.openui-view .openui-embed-note { font-size: 0.92em; color: alpha(currentColor, 0.7); }
";

thread_local! {
    static CSS_INSTALLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Installs [`DATA_CSS`] on the default display (idempotent).
pub(crate) fn ensure_css() {
    if CSS_INSTALLED.with(std::cell::Cell::get) {
        return;
    }
    let Some(display) = gtk::gdk::Display::default() else { return };
    let provider = gtk::CssProvider::new();
    provider.load_from_string(DATA_CSS);
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    CSS_INSTALLED.with(|i| i.set(true));
}

/// Registers this module's factories.
pub(crate) fn register(r: &mut Registry) {
    ensure_css();
    for (name, kind) in svg::ShapeKind::ALL {
        r.insert(name, Rc::new(svg::ShapeFactory(kind)));
    }
    r.insert("Svg", Rc::new(svg::SvgFactory));
    r.insert("Chart", Rc::new(chart::ChartFactory));
    r.insert("Markdown", Rc::new(markdown::MarkdownFactory));
    r.insert("Table", Rc::new(table::TableFactory));
    r.insert("Math", Rc::new(math::MathFactory));
    r.insert("Image", Rc::new(image::ImageFactory::new(image::ImagePolicy::default())));
    r.insert("Flashcard", Rc::new(play::FlashcardFactory));
    r.insert("Celebration", Rc::new(play::CelebrationFactory));
    r.insert("YouTube", Rc::new(image::EmbedPlaceholder { youtube: true }));
    // HtmlView keeps no factory: the SDK's visible "unsupported" fallback plus a
    // `renderer-unknown-component` diagnostic (no HTML rendering, D-005).
}
