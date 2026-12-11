//! Choice controls: `Select` (`gtk::DropDown`), `SegmentedControl` and `RadioGroup` (grouped
//! toggle/check buttons) and `Checkbox` (`gtk::CheckButton`).
//!
//! Options are identified by their value, not their position: when the option list changes
//! the selection follows the selected value to its new position (or clears if it is gone).
//! An unchanged option list is never touched, so an open dropdown stays open and keeps its
//! highlighted row across unrelated updates.

use gtk::prelude::*;

use super::{css, field};
use crate::bindings::{self, Choice, FORM_PROP, choice_value, choices};
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};

fn label_of(node: &RenderNode) -> Option<String> {
    node.prop("label").and_then(PropValue::to_display_text).filter(|s| !s.is_empty())
}

/// `Select(value, options, label?, placeholder?, rules?)`: a framed `gtk::DropDown` over a
/// `gtk::StringList` of the option labels, with a placeholder shown while nothing is chosen.
pub(super) struct SelectFactory;

impl SelectFactory {
    /// (overlay, dropdown, placeholder label)
    fn parts(root: &gtk::Widget) -> Option<(gtk::DropDown, gtk::Label)> {
        let overlay = field::control(root)?.downcast::<gtk::Overlay>().ok()?;
        let dd = overlay.child()?.downcast::<gtk::DropDown>().ok()?;
        let placeholder = dd.next_sibling()?.downcast::<gtk::Label>().ok()?;
        Some((dd, placeholder))
    }

    fn model(dd: &gtk::DropDown) -> Option<gtk::StringList> {
        dd.model().and_downcast::<gtk::StringList>()
    }

    fn labels(model: &gtk::StringList) -> Vec<String> {
        (0..model.n_items()).filter_map(|i| model.string(i)).map(|s| s.to_string()).collect()
    }

    fn apply(root: &gtk::Widget, old: Option<&RenderNode>, node: &RenderNode) {
        let Some((dd, placeholder)) = Self::parts(root) else { return };
        field::apply(root, node, label_of(node).as_deref(), dd.upcast_ref(), None);
        let Some(model) = Self::model(&dd) else { return };
        let opts = choices(node.prop("options"));
        let labels: Vec<&str> = opts.iter().map(|c| c.label.as_str()).collect();
        let same_options = old.is_some_and(|o| choices(o.prop("options")) == opts) && Self::labels(&model) == labels;
        if !same_options {
            model.splice(0, model.n_items(), &labels);
        }
        let value = choice_value(node.prop("value"));
        let want = opts
            .iter()
            .position(|c| !value.is_empty() && c.value == value)
            .map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
        if dd.selected() != want {
            dd.set_selected(want);
        }
        let text = node.str_prop("placeholder").unwrap_or("Choose…");
        if placeholder.text() != text {
            placeholder.set_text(text);
        }
        placeholder.set_visible(want == gtk::INVALID_LIST_POSITION);
        // GTK 4.14 draws "(None)" in the button when nothing is selected; the placeholder
        // overlay replaces it.
        super::css::toggle_class(&dd, "openui-select-empty", want == gtk::INVALID_LIST_POSITION);
        if label_of(node).is_none() {
            dd.update_property(&[gtk::accessible::Property::Label(text)]);
        }
    }
}

impl ComponentFactory for SelectFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let model = gtk::StringList::new(&[]);
        let expression =
            gtk::PropertyExpression::new(gtk::StringObject::static_type(), None::<&gtk::Expression>, "string");
        let dd = gtk::DropDown::new(Some(model), Some(expression));
        dd.set_hexpand(true);
        dd.set_selected(gtk::INVALID_LIST_POSITION);
        // GTK 4.14 can leave the window's focus on a row of the closed popup. Keyboard focus
        // would then sit on a hidden row, and the window's reference keeps that row alive
        // after the dropdown is freed; disposing it later crashes (its unbind disconnects
        // from the freed dropdown). So focus goes back to the dropdown when the popup closes,
        // and is dropped if it is still inside when the dropdown leaves the window.
        let mut child = dd.first_child();
        while let Some(c) = child {
            if let Some(popover) = c.downcast_ref::<gtk::Popover>() {
                let weak = dd.downgrade();
                popover.connect_closed(move |p| {
                    if let Some(dd) = weak.upgrade()
                        && focus_inside(p.upcast_ref())
                    {
                        dd.grab_focus();
                    }
                });
            }
            child = c.next_sibling();
        }
        dd.connect_unrealize(|dd| {
            if focus_inside(dd.upcast_ref())
                && let Some(root) = dd.root()
            {
                root.set_focus(None::<&gtk::Widget>);
            }
        });
        let placeholder = gtk::Label::new(None);
        placeholder.set_use_markup(false);
        placeholder.set_can_target(false);
        placeholder.set_halign(gtk::Align::Start);
        placeholder.set_margin_start(12);
        placeholder.add_css_class("openui-placeholder");
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&dd));
        overlay.add_overlay(&placeholder);
        let root: gtk::Widget = field::new(&overlay).upcast();
        root.add_css_class("openui-select");
        Self::apply(&root, None, node);

        let handle = ctx.handle().clone();
        dd.connect_selected_notify(move |dd| {
            let index = dd.selected();
            if index == gtk::INVALID_LIST_POSITION || handle.is_applying() {
                return;
            }
            // Map the row back to the option's value with the node's current options.
            let value = handle.node(|n| choices(n.prop("options")).get(index as usize).map(|c| c.value.clone()));
            if let Some(Some(v)) = value {
                if handle.value("value").as_ref().and_then(|j| j.as_str()) == Some(v.as_str()) {
                    return;
                }
                handle.user_input("value", "select", serde_json::Value::String(v));
            }
        });
        root
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        if Self::parts(widget).is_none() {
            return UpdateOutcome::Replace;
        }
        Self::apply(widget, Some(old), new);
        UpdateOutcome::Updated
    }
}

/// Whether the window's focus widget is `w` or inside it.
fn focus_inside(w: &gtk::Widget) -> bool {
    w.root().and_then(|r| r.focus()).is_some_and(|f| f == *w || f.is_ancestor(w))
}

/// The value of the option button `b` among its siblings, from the node's current options.
fn option_value(handle: &crate::NodeHandle, b: &gtk::Widget) -> Option<String> {
    let parent = b.parent()?;
    let mut i = 0usize;
    let mut c = parent.first_child();
    while let Some(w) = c {
        if &w == b {
            break;
        }
        i += 1;
        c = w.next_sibling();
    }
    handle.node(|n| choices(n.prop("options")).get(i).map(|c| c.value.clone())).flatten()
}

/// Sets which option button is active (all inactive when `value` matches none).
fn select_buttons(container: &gtk::Widget, opts: &[Choice], value: &str) {
    let mut c = container.first_child();
    let mut i = 0;
    while let Some(w) = c {
        let on = opts.get(i).is_some_and(|o| !value.is_empty() && o.value == value);
        if let Some(t) = w.downcast_ref::<gtk::ToggleButton>() {
            if t.is_active() != on {
                t.set_active(on);
            }
        } else if let Some(t) = w.downcast_ref::<gtk::CheckButton>()
            && t.is_active() != on
        {
            t.set_active(on);
        }
        c = w.next_sibling();
        i += 1;
    }
}

fn clear_children(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

/// `SegmentedControl(value, options, block?)`: linked toggle buttons in one group.
pub(super) struct SegmentedFactory;

impl SegmentedFactory {
    fn rebuild(b: &gtk::Box, opts: &[Choice], handle: &crate::NodeHandle) {
        clear_children(b);
        let mut first: Option<gtk::ToggleButton> = None;
        for o in opts {
            let t = gtk::ToggleButton::with_label(&o.label);
            if let Some(l) = t.child().and_downcast::<gtk::Label>() {
                l.set_use_markup(false);
                l.set_use_underline(false);
            }
            t.set_group(first.as_ref());
            if first.is_none() {
                first = Some(t.clone());
            }
            let h = handle.clone();
            t.connect_toggled(move |t| {
                if !t.is_active() || h.is_applying() {
                    return;
                }
                if let Some(v) = option_value(&h, t.upcast_ref()) {
                    h.user_input("value", "segmented-control", serde_json::Value::String(v));
                }
            });
            b.append(&t);
        }
    }

    fn apply(b: &gtk::Box, old: Option<&RenderNode>, node: &RenderNode, handle: &crate::NodeHandle) {
        let opts = choices(node.prop("options"));
        if old.is_none_or(|o| choices(o.prop("options")) != opts) {
            Self::rebuild(b, &opts, handle);
        }
        let block = node.bool_prop("block").unwrap_or(false);
        b.set_homogeneous(block);
        b.set_hexpand(block);
        b.set_halign(if block { gtk::Align::Fill } else { gtk::Align::Start });
        let mut c = b.first_child();
        while let Some(w) = c {
            w.set_hexpand(block);
            c = w.next_sibling();
        }
        select_buttons(b.upcast_ref(), &opts, &choice_value(node.prop("value")));
    }
}

impl ComponentFactory for SegmentedFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        css::ensure();
        let b = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .accessible_role(gtk::AccessibleRole::RadioGroup)
            .build();
        b.add_css_class("linked");
        b.add_css_class("openui-segmented");
        Self::apply(&b, None, node, ctx.handle());
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Box>() {
            Some(b) => {
                Self::apply(b, Some(old), new, ctx.handle());
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }
}

/// `RadioGroup(value, options, label?, variant?, rules?)`: `list` uses radio check buttons,
/// `pills` rounded toggle buttons in a row, `cards` toggle buttons with a description line.
pub(super) struct RadioGroupFactory;

impl RadioGroupFactory {
    fn variant(node: &RenderNode) -> &str {
        match node.str_prop("variant") {
            Some(v @ ("pills" | "cards")) => v,
            _ => "list",
        }
    }

    fn container(root: &gtk::Widget) -> Option<gtk::Box> {
        field::control(root).and_downcast::<gtk::Box>()
    }

    fn option_child(o: &Choice, card: bool) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let title = gtk::Label::new(Some(&o.label));
        title.set_use_markup(false);
        title.set_xalign(0.0);
        title.set_wrap(true);
        if card {
            title.add_css_class("openui-radio-title");
        }
        b.append(&title);
        if let Some(d) = &o.description {
            let desc = gtk::Label::new(Some(d));
            desc.set_use_markup(false);
            desc.set_xalign(0.0);
            desc.set_wrap(true);
            desc.add_css_class("openui-field-description");
            b.append(&desc);
        }
        b.upcast()
    }

    fn rebuild(b: &gtk::Box, variant: &str, opts: &[Choice], handle: &crate::NodeHandle) {
        clear_children(b);
        b.set_orientation(if variant == "pills" { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical });
        b.set_spacing(if variant == "list" { 2 } else { 8 });
        css::toggle_class(b, "openui-radio-pills", variant == "pills");
        let on_toggle = |h: crate::NodeHandle| {
            move |w: &gtk::Widget, active: bool| {
                if !active || h.is_applying() {
                    return;
                }
                if let Some(v) = option_value(&h, w) {
                    h.user_input("value", "radio-group", serde_json::Value::String(v));
                }
            }
        };
        if variant == "list" {
            let mut first: Option<gtk::CheckButton> = None;
            for o in opts {
                // GTK 4.14 keeps the check box role on a grouped check button; screen
                // readers need the radio role (construct-only, M5 AT-SPI check).
                let c: gtk::CheckButton =
                    gtk::glib::Object::builder().property("accessible-role", gtk::AccessibleRole::Radio).build();
                c.set_child(Some(&Self::option_child(o, false)));
                c.set_group(first.as_ref());
                if first.is_none() {
                    first = Some(c.clone());
                }
                let f = on_toggle(handle.clone());
                c.connect_toggled(move |c| f(c.upcast_ref(), c.is_active()));
                b.append(&c);
            }
        } else {
            let mut first: Option<gtk::ToggleButton> = None;
            for o in opts {
                let t = gtk::ToggleButton::new();
                if variant == "cards" {
                    t.set_child(Some(&Self::option_child(o, true)));
                    t.add_css_class("openui-radio-card");
                    t.set_hexpand(true);
                } else {
                    t.set_label(&o.label);
                    if let Some(l) = t.child().and_downcast::<gtk::Label>() {
                        l.set_use_markup(false);
                        l.set_use_underline(false);
                    }
                }
                t.set_group(first.as_ref());
                if first.is_none() {
                    first = Some(t.clone());
                }
                let f = on_toggle(handle.clone());
                t.connect_toggled(move |t| f(t.upcast_ref(), t.is_active()));
                b.append(&t);
            }
        }
    }

    fn apply(root: &gtk::Widget, old: Option<&RenderNode>, node: &RenderNode, handle: &crate::NodeHandle) {
        let Some(b) = Self::container(root) else { return };
        let opts = choices(node.prop("options"));
        let variant = Self::variant(node);
        if old.is_none_or(|o| choices(o.prop("options")) != opts || Self::variant(o) != variant) {
            Self::rebuild(&b, variant, &opts, handle);
        }
        field::apply(root, node, label_of(node).as_deref(), b.upcast_ref(), None);
        select_buttons(b.upcast_ref(), &opts, &choice_value(node.prop("value")));
    }
}

impl ComponentFactory for RadioGroupFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .accessible_role(gtk::AccessibleRole::RadioGroup)
            .build();
        b.set_halign(gtk::Align::Fill);
        let root: gtk::Widget = field::new(&b).upcast();
        root.add_css_class("openui-radio-group");
        Self::apply(&root, None, node, ctx.handle());
        root
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        if Self::container(widget).is_none() {
            return UpdateOutcome::Replace;
        }
        Self::apply(widget, Some(old), new, ctx.handle());
        UpdateOutcome::Updated
    }
}

/// `Checkbox(checked, label, lineThrough?, rules?)`: a `gtk::CheckButton`; `lineThrough`
/// strikes the label while checked.
pub(super) struct CheckboxFactory;

impl CheckboxFactory {
    /// The check, its label, and the required star after the label.
    fn parts(root: &gtk::Widget) -> Option<(gtk::CheckButton, gtk::Label, gtk::Label)> {
        let check = field::control(root)?.downcast::<gtk::CheckButton>().ok()?;
        let row = check.child()?;
        let label = row.first_child()?.downcast::<gtk::Label>().ok()?;
        let star = label.next_sibling()?.downcast::<gtk::Label>().ok()?;
        Some((check, label, star))
    }

    fn apply(root: &gtk::Widget, node: &RenderNode) {
        let Some((check, label, star)) = Self::parts(root) else { return };
        let text = label_of(node).unwrap_or_default();
        if label.text() != text {
            label.set_text(&text);
        }
        let checked = bindings::current_value(node, "checked") == serde_json::Value::Bool(true);
        if check.is_active() != checked {
            check.set_active(checked);
        }
        css::toggle_class(&label, "openui-strike", checked && node.bool_prop("lineThrough").unwrap_or(false));
        // The check's own label names it; the frame shows only the required marker and error.
        field::apply(root, node, None, check.upcast_ref(), None);
        // The star sits after the check's own label, like a field's after its label; the check
        // reports `required` to assistive technology (field::apply), the star is visual only.
        // Upstream sets only aria-required here; the star keeps forms consistent.
        star.set_visible(node.prop(FORM_PROP).is_some() && bindings::is_required(node) && !text.is_empty());
        check.update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
    }
}

impl ComponentFactory for CheckboxFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let check = gtk::CheckButton::new();
        let label = gtk::Label::new(None);
        label.set_use_markup(false);
        label.set_xalign(0.0);
        label.set_wrap(true);
        let star: gtk::Label = crate::widgets::decorative();
        star.set_text("*");
        star.add_css_class("openui-required");
        star.set_valign(gtk::Align::Start);
        star.set_visible(false);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        row.append(&label);
        row.append(&star);
        check.set_child(Some(&row));
        let root: gtk::Widget = field::new(&check).upcast();
        root.add_css_class("openui-checkbox");
        Self::apply(&root, node);
        let handle = ctx.handle().clone();
        check.connect_toggled(move |c| {
            if handle.is_applying() {
                return;
            }
            handle.user_input("checked", "checkbox", serde_json::Value::Bool(c.is_active()));
        });
        root
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        if Self::parts(widget).is_none() {
            return UpdateOutcome::Replace;
        }
        Self::apply(widget, new);
        UpdateOutcome::Updated
    }
}
