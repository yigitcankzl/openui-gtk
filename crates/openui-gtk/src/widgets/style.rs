//! Shared helpers for the built-in factories: reading the Intelligent UI prop vocabulary
//! (4px spacing steps, color tokens, radii, lengths), toggling scoped CSS classes, per-widget
//! factory state, child placement for set-parent containers, and the link URL policy.
//!
//! Nothing here turns model text into CSS: colors are parsed into numbers first
//! ([`gtk::gdk::RGBA::parse`]) and only then written into the SDK's own stylesheet
//! (see [`crate::theme::raw_class`]).

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use crate::node::{PropValue, RenderNode};
use crate::registry::MountedChild;

/// Text and icon color tokens (spec "Color" note). Anything else is tried as a CSS color.
pub(crate) const FG_TOKENS: &[&str] = &[
    "ink", "muted", "faint", "canvas", "surface", "info", "success", "warning", "danger", "purple", "pink", "chart1",
    "chart2", "chart3", "chart4", "chart5", "chart6",
];
/// Background tokens: the text tokens plus `surface-strong` and `border`; status tokens become
/// their soft tints.
pub(crate) const BG_TOKENS: &[&str] = &[
    "ink",
    "muted",
    "faint",
    "canvas",
    "surface",
    "surface-strong",
    "border",
    "info",
    "success",
    "warning",
    "danger",
    "purple",
    "pink",
    "chart1",
    "chart2",
    "chart3",
    "chart4",
    "chart5",
    "chart6",
];

/// Spacing counts 4px steps; negative and non-finite values give `None`.
pub(crate) fn space(node: &RenderNode, prop: &str) -> Option<f64> {
    node.f64_prop(prop).filter(|n| n.is_finite()).map(|n| (n.max(0.0) * 4.0).min(512.0))
}

/// A `Length`: px, or a percentage of the parent's content width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Px(f64),
    Percent(f64),
}

/// Parses a `Length` (number = px; `"12"`, `"12px"`, `"50%"`, `"1.5em"`/`"rem"` at 16px).
/// `auto`, `vh`, `vw`, `fr` and anything else give `None` (no size), as upstream ignores
/// lengths it cannot read.
pub(crate) fn length(v: Option<&PropValue>) -> Option<Length> {
    match v? {
        PropValue::Number(n) if n.is_finite() => Some(Length::Px(n.clamp(0.0, 10_000.0))),
        PropValue::String(s) => {
            let s = s.trim();
            let num = |t: &str| t.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0);
            if let Some(n) = num(s) {
                return Some(Length::Px(n.min(10_000.0)));
            }
            if let Some(n) = s.strip_suffix("px").and_then(num) {
                return Some(Length::Px(n.min(10_000.0)));
            }
            if let Some(n) = s.strip_suffix('%').and_then(num) {
                return Some(Length::Percent((n / 100.0).min(1.0)));
            }
            if let Some(n) = s.strip_suffix("rem").or_else(|| s.strip_suffix("em")).and_then(num) {
                return Some(Length::Px((n * 16.0).min(10_000.0)));
            }
            None
        }
        _ => None,
    }
}

/// A color prop: a theme token, or a parsed CSS color (never passed through as text).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ColorValue {
    Token(String),
    Raw(gtk::gdk::RGBA),
}

pub(crate) fn color(v: Option<&str>, tokens: &[&str]) -> Option<ColorValue> {
    let s = v?.trim();
    if s.is_empty() {
        return None;
    }
    if tokens.contains(&s) {
        return Some(ColorValue::Token(s.to_string()));
    }
    // Only plain color syntax; anything that looks like a function other than rgb/hsl, or
    // carries CSS punctuation, is rejected before the parser sees it.
    let lower = s.to_ascii_lowercase();
    let allowed_fn = ["rgb(", "rgba(", "hsl(", "hsla("].iter().any(|p| lower.starts_with(p));
    if s.contains([';', '{', '}', '\\', '<', '>', '@', '"', '\'']) || (s.contains('(') && !allowed_fn) {
        return None;
    }
    gtk::gdk::RGBA::parse(s).ok().map(ColorValue::Raw)
}

/// Relative luminance check for text on a raw background (upstream `contrastOn`).
pub(crate) fn is_light(c: &gtk::gdk::RGBA) -> bool {
    let lin = |v: f32| {
        let v = v as f64;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.red()) + 0.7152 * lin(c.green()) + 0.0722 * lin(c.blue()) > 0.36
}

/// The class for a text color prop (`openui-fg-<token>` or a generated raw-color class).
pub(crate) fn fg_class(v: Option<&str>) -> Option<String> {
    match color(v, FG_TOKENS)? {
        ColorValue::Token(t) => Some(format!("openui-fg-{t}")),
        ColorValue::Raw(c) => Some(crate::theme::raw_class(crate::theme::RawRule::Fg(c))),
    }
}

/// Replaces every class of `widget` that starts with `prefix` by `class` (if any).
pub(crate) fn set_class_group(widget: &impl IsA<gtk::Widget>, prefix: &str, class: Option<&str>) {
    let w = widget.as_ref();
    for c in w.css_classes() {
        if c.starts_with(prefix) && Some(c.as_str()) != class {
            w.remove_css_class(&c);
        }
    }
    if let Some(c) = class
        && !w.has_css_class(c)
    {
        w.add_css_class(c);
    }
}

/// Adds or removes one class.
pub(crate) fn toggle_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    let w = widget.as_ref();
    if on { w.add_css_class(class) } else { w.remove_css_class(class) }
}

/// Factory state attached to a widget, one value per type `T`.
pub(crate) fn set_state<T: 'static>(widget: &impl IsA<glib::Object>, value: T) -> Rc<RefCell<T>> {
    let rc = Rc::new(RefCell::new(value));
    // SAFETY: the key is unique per `T` (its type name), so `data::<Rc<RefCell<T>>>` below
    // always reads back the same type that was stored.
    unsafe { widget.as_ref().set_data::<Rc<RefCell<T>>>(std::any::type_name::<T>(), rc.clone()) };
    rc
}

pub(crate) fn state<T: 'static>(widget: &impl IsA<glib::Object>) -> Option<Rc<RefCell<T>>> {
    // SAFETY: see `set_state`; the stored value is an `Rc<RefCell<T>>` under T's key.
    unsafe { widget.as_ref().data::<Rc<RefCell<T>>>(std::any::type_name::<T>()).map(|p| p.as_ref().clone()) }
}

/// Places exactly `desired` as the children of a container that owns its children through
/// `set_parent` (the SDK's own layout widget), in order, moving only what is out of place.
/// Children that stay are never unparented, so focus, caret and scroll survive.
pub(crate) fn sync_parented_children(parent: &gtk::Widget, desired: &[gtk::Widget]) {
    let removed = std::cell::Cell::new(false);
    let moved = crate::registry::place_children_with(
        parent,
        desired,
        |c| {
            removed.set(true);
            c.unparent()
        },
        |w, before| {
            let in_place = match before {
                Some(next) => w.next_sibling().as_ref() == Some(next) && w.parent().as_ref() == Some(parent),
                None => w.parent().as_ref() == Some(parent) && w.next_sibling().is_none(),
            };
            if in_place {
                return false;
            }
            w.insert_before(parent, before);
            true
        },
    );
    if moved > 0 || removed.get() {
        // Motion: staying children slide to their new places on the next allocation.
        if let Some(l) = parent.downcast_ref::<super::layout_widget::OpenUiLayout>() {
            l.note_children_changed();
        }
    }
    if moved > 0 {
        parent.queue_resize();
    }
}

/// The widgets of `children` whose slot is `slot`, in order.
pub(crate) fn slot_widgets(children: &[MountedChild<'_>], slot: &str) -> Vec<gtk::Widget> {
    children.iter().filter(|c| c.slot == slot).map(|c| c.widget.clone()).collect()
}

/// An absolute http(s) URL with a host, or `None`. Relative URLs, `javascript:`, `file:`,
/// `data:` and anything with whitespace or control characters are refused (upstream `webUrl`).
pub(crate) fn web_url(s: &str) -> Option<String> {
    let s = s.trim();
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = if host.starts_with('[') { host } else { host.split(':').next().unwrap_or("") };
    if host.is_empty() || host.contains(['<', '>', '"', '\'', '`', '\\']) {
        return None;
    }
    Some(s.to_string())
}

/// The host name of a URL accepted by [`web_url`].
pub(crate) fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = if host.starts_with('[') { host } else { host.split(':').next().unwrap_or("") };
    host.to_string()
}

/// A string prop as display text (`null`/missing → empty).
pub(crate) fn text_prop(node: &RenderNode, prop: &str) -> String {
    node.prop(prop).and_then(PropValue::to_display_text).unwrap_or_default()
}

/// An enum prop restricted to `allowed`.
pub(crate) fn enum_prop<'a>(node: &'a RenderNode, prop: &str, allowed: &[&str]) -> Option<&'a str> {
    node.str_prop(prop).filter(|v| allowed.contains(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_url_accepts_only_absolute_http() {
        assert_eq!(web_url(" https://example.com/a?b#c "), Some("https://example.com/a?b#c".into()));
        assert!(web_url("http://x.org").is_some());
        for bad in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "/relative",
            "https://",
            "data:text/html,x",
            "https://a b.com",
            "ftp://x.org",
        ] {
            assert_eq!(web_url(bad), None, "{bad}");
        }
        assert_eq!(host_of("https://user@docs.example.org:8443/x"), "docs.example.org");
    }

    #[test]
    fn lengths_follow_upstream_units() {
        let s = |t: &str| length(Some(&PropValue::String(t.into())));
        assert_eq!(length(Some(&PropValue::Number(120.0))), Some(Length::Px(120.0)));
        assert_eq!(s("50%"), Some(Length::Percent(0.5)));
        assert_eq!(s("12px"), Some(Length::Px(12.0)));
        assert_eq!(s("2em"), Some(Length::Px(32.0)));
        assert_eq!(s("auto"), None);
        assert_eq!(s("calc(1px)"), None);
    }

    #[test]
    fn colors_are_tokens_or_parsed_values_only() {
        assert_eq!(color(Some("muted"), FG_TOKENS), Some(ColorValue::Token("muted".into())));
        assert!(matches!(color(Some("#ff0000"), FG_TOKENS), Some(ColorValue::Raw(_))));
        assert!(matches!(color(Some("rgb(0, 128, 0)"), FG_TOKENS), Some(ColorValue::Raw(_))));
        for bad in ["red; background: url(x)", "url(http://x)", "var(--x)", "}", "@define-color"] {
            assert_eq!(color(Some(bad), FG_TOKENS), None, "{bad}");
        }
        assert_eq!(color(Some("surface-strong"), FG_TOKENS), None, "background-only token");
    }
}
