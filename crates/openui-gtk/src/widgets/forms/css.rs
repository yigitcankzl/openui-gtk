//! CSS class helpers for the form widgets. Their rules live in `theme.rs` (`FORMS_CSS`),
//! filled with the palette tokens of every scheme (light, dark, high contrast).

use gtk::prelude::*;

/// Installs the SDK stylesheet (the forms rules are part of `theme`'s token stylesheet).
pub(super) fn ensure() {
    crate::theme::ensure_css();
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
