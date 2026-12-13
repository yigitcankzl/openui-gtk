//! Built-in native factories. M1 adds the layout set (`layout.rs`: Col, Row, Box, Card, Grid,
//! Spacer, Divider, Carousel, Popover) and the text set (`text.rs`: Title, Text, Caption, Label,
//! Badge, Link, Quote, Code, List, ListItem, Icon). M2 adds the forms set (`forms/`: Button,
//! IconButton, Pressable, Input, TextArea, Select, SegmentedControl, Slider, Checkbox,
//! RadioGroup, DatePicker, Timer, Form); the rest lands in M3 (see `artifacts/coverage.json`).

use std::rc::Rc;

use gtk::prelude::*;

use crate::node::RenderNode;
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome, sync_box_children};

mod forms;
mod inline;
mod layout;
pub(crate) mod layout_widget;
pub(crate) mod openui_default;
mod pending;
pub(crate) mod style;
mod text;

pub(crate) mod data;

pub(crate) fn register_builtins(r: &mut Registry) {
    // `Stack` is not an Intelligent UI component; kept as a plain column for host libraries.
    r.insert("Stack", Rc::new(BoxFactory { orientation: gtk::Orientation::Vertical, class: None }));
    layout::register(r);
    text::register(r);
    forms::register(r);
    data::register(r);
    r.insert(crate::library::PENDING_COMPONENT, Rc::new(pending::PendingFactory));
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

/// A widget kept out of the accessibility tree (an icon next to a label, a list marker, a
/// required star). GTK 4.14 ignores the `hidden` accessible state over AT-SPI, so the role
/// must be `none`, which is construct-only (M5: checked with libatspi in `gtk_a11y`).
pub(crate) fn decorative<T: IsA<gtk::Widget> + IsA<gtk::glib::Object> + gtk::glib::object::IsClass>() -> T {
    gtk::glib::Object::builder::<T>().property("accessible-role", gtk::AccessibleRole::None).build()
}

/// Selectable text that does not join the Tab order unless it holds links (keyboard users then
/// reach the links); avoids every paragraph becoming a focus stop. `can-focus` is cleared too:
/// in GTK 4.14 a selectable label that is merely not `focusable` still claims Tab (its `focus`
/// handler reports success without taking focus), which traps keyboard users (M5, `gtk_a11y`).
/// Mouse selection and the context menu's Copy keep working.
pub(crate) fn set_selectable(l: &gtk::Label, has_links: bool) {
    if !l.is_selectable() {
        l.set_selectable(true);
    }
    l.set_focusable(has_links);
    l.set_can_focus(has_links);
    l.set_focus_on_click(false);
}
