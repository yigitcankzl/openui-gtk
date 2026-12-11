//! Built-in native factories. M1 adds the layout set (`layout.rs`: Col, Row, Box, Card, Grid,
//! Spacer, Divider, Carousel, Popover) and the text set (`text.rs`: Title, Text, Caption, Label,
//! Badge, Link, Quote, Code, List, ListItem, Icon). The form vertical slice (Input, Button,
//! Form) is from M0; the rest of the Intelligent UI set lands in M2-M3 (see
//! `artifacts/coverage.json`).

use std::rc::Rc;

use gtk::prelude::*;

use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome, sync_box_children};

mod icons;
mod inline;
mod layout;
pub(crate) mod layout_widget;
pub(crate) mod style;
mod text;

pub(crate) fn register_builtins(r: &mut Registry) {
    // `Stack` is not an Intelligent UI component; kept as a plain column for host libraries.
    r.insert("Stack", Rc::new(BoxFactory { orientation: gtk::Orientation::Vertical, class: None }));
    r.insert("Form", Rc::new(BoxFactory { orientation: gtk::Orientation::Vertical, class: Some("openui-form") }));
    r.insert("Input", Rc::new(InputFactory));
    r.insert("Button", Rc::new(ButtonFactory));
    layout::register(r);
    text::register(r);
}

/// A vertical or horizontal `gtk::Box` holding the node's children in order.
struct BoxFactory {
    orientation: gtk::Orientation,
    class: Option<&'static str>,
}

impl BoxFactory {
    fn apply(&self, b: &gtk::Box, node: &RenderNode) {
        let gap = node.f64_prop("gap").unwrap_or(8.0).clamp(0.0, 256.0);
        b.set_spacing(gap as i32);
    }
}

impl ComponentFactory for BoxFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(self.orientation, 0);
        if let Some(c) = self.class {
            b.add_css_class(c);
        }
        b.add_css_class(&format!("openui-{}", node.component.to_lowercase()));
        self.apply(&b, node);
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Box>() {
            Some(b) => {
                self.apply(b, new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        if let Some(b) = widget.downcast_ref::<gtk::Box>() {
            sync_box_children(b, children);
        }
    }
}

/// `Input`: a `gtk::Box` with an optional caption label and a `gtk::Entry` (always the last
/// child). Typing writes the bound `$name` (or the form field) on every change.
struct InputFactory;

impl InputFactory {
    fn entry(widget: &gtk::Widget) -> Option<gtk::Entry> {
        widget.last_child().and_downcast::<gtk::Entry>()
    }

    fn caption(widget: &gtk::Widget) -> Option<gtk::Label> {
        widget.first_child().and_downcast::<gtk::Label>()
    }

    fn value_text(node: &RenderNode) -> String {
        node.prop("value").and_then(PropValue::to_display_text).unwrap_or_default()
    }

    fn apply(widget: &gtk::Widget, node: &RenderNode) {
        let Some(entry) = Self::entry(widget) else { return };
        let label = node.str_prop("label");
        match (Self::caption(widget), label) {
            (Some(l), Some(text)) => l.set_text(text),
            (Some(l), None) => widget.downcast_ref::<gtk::Box>().expect("input box").remove(&l),
            (None, Some(text)) => {
                let l = gtk::Label::new(Some(text));
                l.set_xalign(0.0);
                l.add_css_class("openui-input-label");
                widget.downcast_ref::<gtk::Box>().expect("input box").prepend(&l);
                entry.update_relation(&[gtk::accessible::Relation::LabelledBy(&[l.upcast_ref()])]);
            }
            (None, None) => {}
        }
        let placeholder = node.str_prop("placeholder");
        if entry.placeholder_text().as_deref() != placeholder {
            entry.set_placeholder_text(placeholder);
        }
        entry.set_input_purpose(if node.str_prop("type") == Some("number") {
            gtk::InputPurpose::Number
        } else {
            gtk::InputPurpose::FreeForm
        });
        // Only touch the text when the model/state value differs from what is shown, so the
        // caret, selection and focus survive unrelated updates.
        let want = Self::value_text(node);
        if entry.text() != want {
            entry.set_text(&want);
        }
    }
}

impl ComponentFactory for InputFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let entry = gtk::Entry::new();
        entry.set_hexpand(true);
        b.append(&entry);
        let widget: gtk::Widget = b.upcast();
        Self::apply(&widget, node);
        let handle = ctx.handle().clone();
        let is_number = node.str_prop("type") == Some("number");
        entry.connect_changed(move |e| {
            let text = e.text();
            let value = if is_number {
                if text.trim().is_empty() {
                    serde_json::Value::Null
                } else {
                    match text.trim().parse::<f64>().ok().and_then(serde_json::Number::from_f64) {
                        Some(n) => serde_json::Value::Number(n),
                        None => return, // keep the last valid number while the user types
                    }
                }
            } else {
                serde_json::Value::String(text.to_string())
            };
            handle.user_input("value", "input", value);
        });
        widget
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        // The number/text mode is captured by the change handler: switching it needs a new widget.
        if old.str_prop("type") != new.str_prop("type") || Self::entry(widget).is_none() {
            return UpdateOutcome::Replace;
        }
        Self::apply(widget, new);
        UpdateOutcome::Updated
    }
}

/// `Button`: a `gtk::Button`; a click runs the `action` plan (or sends the label).
struct ButtonFactory;

impl ButtonFactory {
    fn apply(b: &gtk::Button, node: &RenderNode) {
        let label = node.prop("label").and_then(PropValue::to_display_text).unwrap_or_default();
        if b.label().as_deref() != Some(label.as_str()) {
            b.set_label(&label);
        }
        b.set_sensitive(!node.bool_prop("disabled").unwrap_or(false));
    }
}

impl ComponentFactory for ButtonFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Button::new();
        Self::apply(&b, node);
        let handle = ctx.handle().clone();
        b.connect_clicked(move |_| handle.activate("action"));
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Button>() {
            Some(b) => {
                Self::apply(b, new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }
}

/// Shown for a component with no registered factory: a visible placeholder (plus a
/// `renderer-unknown-component` diagnostic). Children are still mounted inside it.
pub(crate) struct FallbackFactory;

impl ComponentFactory for FallbackFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
        b.add_css_class("openui-unknown");
        let l = gtk::Label::new(Some(&format!("Unsupported component: {}", node.component)));
        l.set_xalign(0.0);
        b.append(&l);
        b.upcast()
    }

    fn update(&self, _widget: &gtk::Widget, _old: &RenderNode, _new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(b) = widget.downcast_ref::<gtk::Box>() else { return };
        // Keep the placeholder label first; children follow it.
        let label = b.first_child();
        let mut all: Vec<MountedChild<'_>> = Vec::with_capacity(children.len() + 1);
        let key = crate::node::WidgetKey::new("placeholder");
        if let Some(l) = &label {
            all.push(MountedChild { slot: "", key: &key, widget: l });
        }
        all.extend_from_slice(children);
        sync_box_children(b, &all);
    }
}

/// Removes a node widget from its parent with that container's own API (`GtkBox::remove`, or
/// `unparent` for the SDK's own `OpenUiLayout`). Other parents are left alone: node widgets are
/// only ever placed in those two.
pub(crate) fn detach(widget: &gtk::Widget) {
    let Some(parent) = widget.parent() else { return };
    if let Some(b) = parent.downcast_ref::<gtk::Box>() {
        b.remove(widget);
    } else if parent.is::<layout_widget::OpenUiLayout>() {
        widget.unparent();
    }
}
