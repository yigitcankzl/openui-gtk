//! The field frame every labelled input shares (upstream `Field`): a header with the label and
//! a required marker, the control, and an error line under it. The children are always these
//! three, in this order; parts that do not apply are hidden, never removed, so the control
//! never moves (focus and caret survive an error appearing or going).

use gtk::prelude::*;

use super::css;
use crate::bindings::{self, ERROR_PROP, FORM_PROP};
use crate::node::RenderNode;

/// Builds the frame around `control`.
pub(super) fn new(control: &impl IsA<gtk::Widget>) -> gtk::Box {
    css::ensure();
    let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
    root.add_css_class("openui-field");
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    header.add_css_class("openui-field-header");
    let label = gtk::Label::new(None);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_use_markup(false);
    label.add_css_class("openui-field-label");
    // The control itself reports `required`; the star is visual only (M5 AT-SPI check).
    let required: gtk::Label = crate::widgets::decorative();
    required.set_text("*");
    required.add_css_class("openui-required");
    required.set_visible(false);
    header.append(&label);
    header.append(&required);
    header.set_visible(false);
    let error = gtk::Label::new(None);
    error.set_xalign(0.0);
    error.set_wrap(true);
    error.set_use_markup(false);
    error.add_css_class("openui-field-error");
    error.set_visible(false);
    root.append(&header);
    root.append(control);
    root.append(&error);
    root
}

/// The parts of a frame built by [`new`].
pub(super) struct Parts {
    pub header: gtk::Widget,
    pub label: gtk::Label,
    pub required: gtk::Label,
    pub error: gtk::Label,
}

pub(super) fn parts(root: &gtk::Widget) -> Option<Parts> {
    let header = root.first_child()?;
    let label = header.first_child()?.downcast::<gtk::Label>().ok()?;
    let required = label.next_sibling()?.downcast::<gtk::Label>().ok()?;
    let error = header.next_sibling()?.next_sibling()?.downcast::<gtk::Label>().ok()?;
    Some(Parts { header, label, required, error })
}

/// The control inside a frame.
pub(super) fn control(root: &gtk::Widget) -> Option<gtk::Widget> {
    root.first_child()?.next_sibling()
}

fn set_text(l: &gtk::Label, text: &str) {
    if l.text() != text {
        l.set_text(text);
    }
}

/// Shows the node's label, required marker (inside a `Form` with `required`), and error
/// (`override_error` first, then the form's validation error), and sets the accessible name,
/// `required` and `invalid` of `a11y` (the focusable control).
pub(super) fn apply(
    root: &gtk::Widget,
    node: &RenderNode,
    label: Option<&str>,
    a11y: &gtk::Widget,
    override_error: Option<&str>,
) {
    let Some(p) = parts(root) else { return };
    let label = label.filter(|l| !l.is_empty());
    set_text(&p.label, label.unwrap_or(""));
    p.header.set_visible(label.is_some());
    let required = node.prop(FORM_PROP).is_some() && bindings::is_required(node);
    p.required.set_visible(required && label.is_some());
    let error = override_error.or_else(|| node.str_prop(ERROR_PROP));
    set_text(&p.error, error.unwrap_or(""));
    p.error.set_visible(error.is_some());
    css::toggle_class(a11y, "error", error.is_some());

    // GtkDropDown and GtkMenuButton take focus on an inner toggle button; name that one too.
    let inner = (a11y.is::<gtk::DropDown>() || a11y.is::<gtk::MenuButton>())
        .then(|| {
            let mut c = a11y.first_child();
            while let Some(w) = c {
                if w.is::<gtk::ToggleButton>() {
                    return Some(w);
                }
                c = w.next_sibling();
            }
            None
        })
        .flatten();
    for target in std::iter::once(a11y).chain(inner.as_ref()) {
        match label {
            Some(_) => target.update_relation(&[gtk::accessible::Relation::LabelledBy(&[p.label.upcast_ref()])]),
            None => {
                if let Some(ph) = node.str_prop("placeholder").filter(|s| !s.is_empty()) {
                    target.update_property(&[gtk::accessible::Property::Label(ph)]);
                }
            }
        }
    }
    a11y.update_property(&[gtk::accessible::Property::Required(required)]);
    a11y.update_state(&[gtk::accessible::State::Invalid(if error.is_some() {
        gtk::AccessibleInvalidState::True
    } else {
        gtk::AccessibleInvalidState::False
    })]);
    if error.is_some() {
        a11y.update_relation(&[gtk::accessible::Relation::DescribedBy(&[p.error.upcast_ref()])]);
    } else {
        a11y.reset_relation(gtk::AccessibleRelation::DescribedBy);
    }
}
