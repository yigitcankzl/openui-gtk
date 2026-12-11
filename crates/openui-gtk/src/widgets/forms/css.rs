//! The forms stylesheet: scoped to `.openui-view`, written by the SDK (never by the model),
//! installed once per display at application priority. Colors use GTK/libadwaita named colors
//! (`@accent_bg_color`, `@error_color`, ...) so light, dark and the host's accent follow.

use std::cell::Cell;

use gtk::prelude::*;

const FORMS_CSS: &str = "
.openui-view .openui-form { padding: 2px 0; }
.openui-view .openui-field-label { font-weight: 600; font-size: 0.92em; }
.openui-view .openui-required { color: @error_color; font-weight: 700; }
.openui-view .openui-field-error { color: @error_color; font-size: 0.86em; }
.openui-view .openui-field-description { font-size: 0.86em; opacity: 0.7; }
.openui-view .openui-placeholder { opacity: 0.55; }
.openui-view .openui-textarea { border-radius: 8px; border: 1px solid alpha(currentColor, 0.15); background: alpha(currentColor, 0.04); }
.openui-view .openui-textarea textview, .openui-view .openui-textarea textview text { background: transparent; }
.openui-view .openui-textarea.error { border-color: @error_color; }
.openui-view button.openui-btn-outline { background: transparent; box-shadow: inset 0 0 0 1px alpha(currentColor, 0.25); }
.openui-view button.openui-btn-soft { background: alpha(@accent_bg_color, 0.16); color: @accent_color; }
.openui-view button.openui-btn-soft.openui-color-danger { background: alpha(@destructive_bg_color, 0.16); color: @destructive_color; }
.openui-view button.openui-btn-soft.openui-color-success { background: alpha(@success_bg_color, 0.16); color: @success_color; }
.openui-view button.openui-btn-solid.openui-color-success { background: @success_bg_color; color: @success_fg_color; }
.openui-view button.openui-btn-outline.openui-color-danger, .openui-view button.openui-btn-ghost.openui-color-danger { color: @destructive_color; }
.openui-view button.openui-btn-outline.openui-color-success, .openui-view button.openui-btn-ghost.openui-color-success { color: @success_color; }
.openui-view button.openui-size-sm { min-height: 26px; padding: 2px 10px; font-size: 0.9em; }
.openui-view button.openui-size-lg { min-height: 44px; padding: 8px 22px; font-size: 1.08em; }
.openui-view button.openui-pressable { padding: 0; background: alpha(currentColor, 0.04); border-radius: 12px; box-shadow: inset 0 0 0 1px alpha(currentColor, 0.10); }
.openui-view button.openui-pressable:hover { background: alpha(currentColor, 0.08); }
.openui-view button.openui-pressable.openui-selected { background: alpha(@accent_bg_color, 0.14); box-shadow: inset 0 0 0 2px @accent_bg_color; }
.openui-view button.openui-pressable label { font-weight: normal; }
.openui-view .openui-radius-sm { border-radius: 4px; }
.openui-view .openui-radius-md { border-radius: 8px; }
.openui-view .openui-radius-lg { border-radius: 12px; }
.openui-view .openui-radius-xl { border-radius: 18px; }
.openui-view .openui-radius-full { border-radius: 9999px; }
.openui-view .openui-bg-info { background: alpha(@accent_bg_color, 0.14); }
.openui-view .openui-bg-success { background: alpha(@success_bg_color, 0.16); }
.openui-view .openui-bg-warning { background: alpha(@warning_bg_color, 0.18); }
.openui-view .openui-bg-danger { background: alpha(@destructive_bg_color, 0.16); }
.openui-view .openui-bg-surface { background: alpha(currentColor, 0.05); }
.openui-view .openui-bg-muted { background: alpha(currentColor, 0.08); }
.openui-view .openui-bg-purple { background: alpha(#9141ac, 0.16); }
.openui-view .openui-bg-pink { background: alpha(#e01b8a, 0.14); }
.openui-view .openui-segmented button { padding: 4px 14px; }
.openui-view .openui-segmented button:checked { background: @accent_bg_color; color: @accent_fg_color; }
.openui-view .openui-radio-pills button { border-radius: 9999px; padding: 4px 14px; }
.openui-view .openui-radio-pills button:checked { background: @accent_bg_color; color: @accent_fg_color; }
.openui-view .openui-radio-card { border-radius: 12px; padding: 10px 14px; background: alpha(currentColor, 0.03); box-shadow: inset 0 0 0 1px alpha(currentColor, 0.14); }
.openui-view .openui-radio-card:checked { background: alpha(@accent_bg_color, 0.12); box-shadow: inset 0 0 0 2px @accent_bg_color; color: inherit; }
.openui-view .openui-radio-card label { font-weight: normal; }
.openui-view .openui-radio-card .openui-radio-title { font-weight: 600; }
.openui-view .openui-slider-readout { font-feature-settings: \"tnum\"; opacity: 0.75; }
.openui-view .openui-timer { padding: 12px 14px; border-radius: 12px; background: alpha(currentColor, 0.04); }
.openui-view .openui-timer-clock { font-size: 2.1em; font-weight: 700; font-feature-settings: \"tnum\"; }
.openui-view .openui-timer.openui-timer-running .openui-timer-clock { color: @accent_color; }
.openui-view .openui-timer.openui-timer-done .openui-timer-clock { color: @success_color; }
.openui-view .openui-strike { text-decoration-line: line-through; opacity: 0.6; }
";

thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// Installs the forms stylesheet on the default display (idempotent).
pub(super) fn ensure() {
    if INSTALLED.with(Cell::get) {
        return;
    }
    let Some(display) = gtk::gdk::Display::default() else { return };
    let provider = gtk::CssProvider::new();
    provider.load_from_string(FORMS_CSS);
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    INSTALLED.with(|i| i.set(true));
}

/// Swaps the classes of one family (`openui-btn-`, `openui-size-`, ...) on a widget.
pub(super) fn set_class_family(w: &impl IsA<gtk::Widget>, prefix: &str, value: Option<&str>) {
    let w = w.as_ref();
    for c in w.css_classes() {
        if c.starts_with(prefix) && Some(&c[prefix.len()..]) != value {
            w.remove_css_class(&c);
        }
    }
    if let Some(v) = value {
        let class = format!("{prefix}{v}");
        if !w.has_css_class(&class) {
            w.add_css_class(&class);
        }
    }
}

/// Toggles one class.
pub(super) fn toggle_class(w: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    let w = w.as_ref();
    if on && !w.has_css_class(class) {
        w.add_css_class(class);
    } else if !on && w.has_css_class(class) {
        w.remove_css_class(class);
    }
}
