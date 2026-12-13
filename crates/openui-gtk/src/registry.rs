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
/// A reorder moves the fewest children (those outside the longest run already in order).
pub fn sync_box_children(container: &gtk::Box, children: &[MountedChild<'_>]) {
    let desired: Vec<gtk::Widget> = children.iter().map(|c| c.widget.clone()).collect();
    let as_widget = container.upcast_ref::<gtk::Widget>();
    place_children(as_widget, &desired, |w, before| {
        // `GtkBox` only has "after": the sibling before the anchor (or the last child).
        let after = match before {
            Some(next) => next.prev_sibling(),
            None => container.last_child(),
        };
        if after.as_ref() == Some(w) {
            return false;
        }
        if w.parent().is_some() {
            container.reorder_child_after(w, after.as_ref());
        } else {
            container.insert_child_after(w, after.as_ref());
        }
        true
    });
}

/// Removes `parent`'s children that are not in `desired` (with `remove`), then brings the rest
/// into `desired` order with the fewest moves: children whose current order is the longest
/// increasing run stay put, every other one is moved (or inserted) right before its desired
/// successor, walking from the end. `place(widget, before)` moves or inserts `widget` before
/// `before` (`None`: at the end) and returns whether it changed anything. Returns how many
/// widgets were moved or inserted.
pub(crate) fn place_children_with(
    parent: &gtk::Widget,
    desired: &[gtk::Widget],
    remove: impl Fn(&gtk::Widget),
    place: impl Fn(&gtk::Widget, Option<&gtk::Widget>) -> bool,
) -> usize {
    use std::collections::HashSet;
    let wanted: HashSet<&gtk::Widget> = desired.iter().collect();
    let mut current: Vec<gtk::Widget> = Vec::new();
    let mut child = parent.first_child();
    while let Some(c) = child {
        child = c.next_sibling();
        if wanted.contains(&c) {
            current.push(c);
        } else {
            remove(&c);
        }
    }
    let position: HashMap<&gtk::Widget, usize> = current.iter().enumerate().map(|(i, w)| (w, i)).collect();
    // For each desired widget: its current index among the kept children, if it is attached
    // here. A widget attached elsewhere is a reconciler bug: never reparent it silently.
    let mut seq: Vec<Option<usize>> = Vec::with_capacity(desired.len());
    for w in desired {
        match position.get(w) {
            Some(&i) => seq.push(Some(i)),
            None if w.parent().is_some() => {
                gtk::glib::g_warning!("openui-gtk", "a child widget is attached to another parent; not moved");
                seq.push(None);
            }
            None => seq.push(None),
        }
    }
    let stay = longest_increasing(&seq);
    let mut moved = 0;
    let mut anchor: Option<&gtk::Widget> = None;
    for (i, w) in desired.iter().enumerate().rev() {
        let elsewhere = seq[i].is_none() && w.parent().is_some();
        if !stay[i] && !elsewhere && place(w, anchor) {
            moved += 1;
        }
        if !elsewhere {
            anchor = Some(w);
        }
    }
    crate::instrumentation::child_moves(moved as u64);
    moved
}

fn place_children(
    parent: &gtk::Widget,
    desired: &[gtk::Widget],
    place: impl Fn(&gtk::Widget, Option<&gtk::Widget>) -> bool,
) {
    let container = parent.clone();
    place_children_with(
        parent,
        desired,
        move |c| {
            if let Some(b) = container.downcast_ref::<gtk::Box>() {
                b.remove(c);
            } else {
                c.unparent();
            }
        },
        place,
    );
}

/// Marks the entries of the longest strictly increasing subsequence of the `Some` values
/// (patience sorting, O(n log n)). `None` entries are never marked.
pub(crate) fn longest_increasing(seq: &[Option<usize>]) -> Vec<bool> {
    // tails[k] = index into seq of the smallest tail of an increasing run of length k + 1.
    let mut tails: Vec<usize> = Vec::new();
    let mut prev: Vec<Option<usize>> = vec![None; seq.len()];
    for (i, v) in seq.iter().enumerate() {
        let Some(v) = *v else { continue };
        let k = tails.partition_point(|&t| seq[t].is_some_and(|tv| tv < v));
        if k > 0 {
            prev[i] = Some(tails[k - 1]);
        }
        if k == tails.len() {
            tails.push(i);
        } else {
            tails[k] = i;
        }
    }
    let mut keep = vec![false; seq.len()];
    let mut at = tails.last().copied();
    while let Some(i) = at {
        keep[i] = true;
        at = prev[i];
    }
    keep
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

    /// The built-ins for `library`: Intelligent UI's set, with the default library's own
    /// factories on top when the library is OpenUI's default one.
    pub(crate) fn for_library(library: &crate::Library) -> Self {
        let mut r = Self::with_builtins();
        if library.is_openui_default() {
            crate::widgets::openui_default::register(&mut r);
        }
        r
    }

    pub(crate) fn insert(&mut self, name: &str, factory: Rc<dyn ComponentFactory>) {
        self.map.insert(name.to_string(), factory);
    }

    pub(crate) fn get(&self, name: &str) -> Option<Rc<dyn ComponentFactory>> {
        self.map.get(name).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::longest_increasing;

    fn kept(seq: &[Option<usize>]) -> usize {
        longest_increasing(seq).iter().filter(|k| **k).count()
    }

    #[test]
    fn longest_increasing_run_gives_the_fewest_moves() {
        // Moving the first child to the end is one move: the other three stay.
        assert_eq!(kept(&[Some(1), Some(2), Some(3), Some(0)]), 3);
        // Reversal: only one can stay.
        assert_eq!(kept(&[Some(3), Some(2), Some(1), Some(0)]), 1);
        // New widgets (None) never count as staying.
        assert_eq!(kept(&[None, Some(0), None, Some(1)]), 2);
        assert_eq!(kept(&[]), 0);
        let keep = longest_increasing(&[Some(0), Some(5), Some(1), Some(2), Some(3)]);
        assert_eq!(keep, [true, false, true, true, true]);
    }
}
