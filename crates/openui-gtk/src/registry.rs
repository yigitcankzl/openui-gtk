//! The native widget registry: component name → [`ComponentFactory`].
//!
//! # Contract
//!
//! The reconciler owns widget lifetime; factories only build and adjust widgets.
//!
//! 1. [`ComponentFactory::create`] is called once per new [`WidgetKey`] (or after a
//!    replacement). It returns a fresh widget with no parent.
//! 2. [`ComponentFactory::update`] is called when a mounted node's *own* props changed (child
//!    nodes are compared by key only). It must update the widget in place and return
//!    [`UpdateOutcome::Updated`], or return [`UpdateOutcome::Replace`] when the change cannot be
//!    applied in place; the reconciler then disposes the widget and calls `create` again
//!    (focus and caret inside it are lost, so replacing is a last resort).
//! 3. [`ComponentFactory::mount_children`] is called after the node's children were created or
//!    reused, whenever the ordered list of child widgets changed, and also right after `create`
//!    or `update` ran for the node (so a factory that mixes its own widgets with child widgets,
//!    such as a list of strings and items, can re-arrange them after a prop change). It must be
//!    idempotent. Containers must place exactly these widgets, in order, reusing widgets
//!    already attached (never remove and re-add a widget that stays, or its focus is lost).
//!    [`sync_box_children`] does this for `gtk::Box`. A child counts as attached when it is
//!    anywhere under the node's widget (inner frames are fine). Leaf factories keep the
//!    default, which ignores children.
//! 4. [`ComponentFactory::dispose`] is called once when the node leaves the tree, before the
//!    widget is dropped. Release timers, sources and external resources here; signal handlers
//!    that only capture a [`NodeHandle`] need no cleanup.
//!
//! Programmatic changes made inside `create`/`update`/`mount_children` never reach the runtime:
//! [`NodeHandle`] ignores user input while the reconciler applies a render (signal guard).
//! Widgets report user changes with [`NodeHandle::user_input`] and activations with
//! [`NodeHandle::activate`]; both always act on the node's *current* props, so handlers
//! connected in `create` never see stale props.

use std::collections::HashMap;
use std::rc::Rc;

use gtk::prelude::*;

use crate::node::{RenderNode, WidgetKey};
use crate::session::NodeHandle;
use crate::theme::Theme;

/// What [`ComponentFactory::update`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// The widget now reflects the new props.
    Updated,
    /// The change needs a new widget; the reconciler disposes this one and calls `create`.
    Replace,
}

/// A child widget in a parent's ordered child list.
#[derive(Clone, Copy, Debug)]
pub struct MountedChild<'a> {
    /// The prop the child came from (`children`, `header`, ...).
    pub slot: &'a str,
    pub key: &'a WidgetKey,
    pub widget: &'a gtk::Widget,
}

/// What a factory gets besides the node: a handle for reporting user input, and the theme.
pub struct NodeContext {
    pub(crate) handle: NodeHandle,
    pub(crate) theme: Theme,
}

impl NodeContext {
    /// A handle to clone into signal handlers.
    pub fn handle(&self) -> &NodeHandle {
        &self.handle
    }

    pub fn theme(&self) -> Theme {
        self.theme
    }
}

/// Builds and updates the native widget of one component type.
pub trait ComponentFactory: 'static {
    /// Creates the widget for a new node. The widget must have no parent.
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget;

    /// Applies changed props to an existing widget (see the module docs).
    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome;

    /// Places the node's child widgets, in order. The default ignores children (leaf).
    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], ctx: &NodeContext) {
        let _ = (widget, children, ctx);
    }

    /// The node left the tree.
    fn dispose(&self, widget: &gtk::Widget, ctx: &NodeContext) {
        let _ = (widget, ctx);
    }
}

/// Places exactly `children` into `container`, in order, moving only what is out of place.
/// Widgets that stay attached are never removed, so their focus, caret and scroll survive.
pub fn sync_box_children(container: &gtk::Box, children: &[MountedChild<'_>]) {
    let desired: Vec<&gtk::Widget> = children.iter().map(|c| c.widget).collect();
    let mut child = container.first_child();
    while let Some(c) = child {
        child = c.next_sibling();
        if !desired.contains(&&c) {
            container.remove(&c);
        }
    }
    let as_widget = container.upcast_ref::<gtk::Widget>();
    for (i, w) in desired.iter().enumerate() {
        let prev = if i == 0 { None } else { Some(desired[i - 1]) };
        match w.parent() {
            Some(p) if &p == as_widget => {
                if w.prev_sibling().as_ref() != prev {
                    container.reorder_child_after(*w, prev);
                }
            }
            Some(_) => {
                // Attached elsewhere: a reconciler bug, never reparent silently.
                gtk::glib::g_warning!("openui-gtk", "widget for {} is attached to another parent", children[i].key);
            }
            None => container.insert_child_after(*w, prev),
        }
    }
}

/// Factories by component name.
#[derive(Clone, Default)]
pub(crate) struct Registry {
    map: HashMap<String, Rc<dyn ComponentFactory>>,
}

impl Registry {
    pub(crate) fn with_builtins() -> Self {
        let mut r = Self::default();
        crate::widgets::register_builtins(&mut r);
        r
    }

    pub(crate) fn insert(&mut self, name: &str, factory: Rc<dyn ComponentFactory>) {
        self.map.insert(name.to_string(), factory);
    }

    pub(crate) fn get(&self, name: &str) -> Option<Rc<dyn ComponentFactory>> {
        self.map.get(name).cloned()
    }
}
