//! Built-in native factories. M0 ships the vertical-slice set (layout boxes, text, input,
//! button, form); the full Intelligent UI set lands in M1-M3 (see `artifacts/coverage.json`).

use std::rc::Rc;

use gtk::prelude::*;

use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome, sync_box_children};

mod forms;

pub(crate) fn register_builtins(r: &mut Registry) {
    let column: Rc<dyn ComponentFactory> = Rc::new(BoxFactory { orientation: gtk::Orientation::Vertical, class: None });
    r.insert("Col", column.clone());
    r.insert("Stack", column.clone());
    r.insert("Row", Rc::new(BoxFactory { orientation: gtk::Orientation::Horizontal, class: None }));
    r.insert("Card", Rc::new(BoxFactory { orientation: gtk::Orientation::Vertical, class: Some("openui-card") }));
    r.insert("Text", Rc::new(LabelFactory { class: None }));
    r.insert("Title", Rc::new(LabelFactory { class: Some("openui-title") }));
    forms::register(r);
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

/// The text of a `text` prop: a string, or (M0 simplification) the display text of each
/// scalar element of a list. Rich inline nodes are rendered by M1.
fn text_of(node: &RenderNode) -> String {
    match node.prop("text") {
        Some(PropValue::List(items)) => {
            items.iter().filter_map(PropValue::to_display_text).collect::<Vec<_>>().join("")
        }
        Some(v) => v.to_display_text().unwrap_or_default(),
        None => String::new(),
    }
}

/// A wrapping `gtk::Label`. Text is set as plain text, never as markup.
struct LabelFactory {
    class: Option<&'static str>,
}

impl ComponentFactory for LabelFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let l = gtk::Label::new(Some(&text_of(node)));
        l.set_use_markup(false);
        l.set_wrap(true);
        l.set_xalign(0.0);
        if let Some(c) = self.class {
            l.add_css_class(c);
        }
        l.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(l) = widget.downcast_ref::<gtk::Label>() else { return UpdateOutcome::Replace };
        let text = text_of(new);
        if l.text() != text {
            l.set_text(&text);
        }
        UpdateOutcome::Updated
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
