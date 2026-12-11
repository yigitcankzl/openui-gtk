//! Keyed reconciliation: the evaluated [`RenderNode`] tree → native widgets.
//!
//! A mounted widget is reused when a node with the same [`WidgetKey`] and component type (and
//! the same registered factory) appears in the next tree. Its factory's `update` runs only
//! when the node's own props changed; children are synced through `mount_children` only when
//! the ordered child widget list changed. Everything not seen in the new tree is disposed.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gtk::prelude::*;

use crate::diagnostics::Diagnostic;
use crate::effects::RenderStats;
use crate::node::{RenderNode, WidgetKey};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome};
use crate::session::NodeHandle;
use crate::theme::Theme;
use crate::widgets::FallbackFactory;

struct Mounted {
    widget: gtk::Widget,
    node: RenderNode,
    factory: Rc<dyn ComponentFactory>,
    /// Child keys in the order last mounted.
    children: Vec<WidgetKey>,
}

/// Inputs a render pass needs besides the tree.
pub(crate) struct Env<'a> {
    pub registry: &'a Registry,
    pub theme: Theme,
    pub handle_for: &'a dyn Fn(&WidgetKey) -> NodeHandle,
}

#[derive(Default)]
pub(crate) struct Reconciler {
    mounted: HashMap<WidgetKey, Mounted>,
    root: Option<WidgetKey>,
}

impl Reconciler {
    /// The widget mounted for `key`, if any.
    pub(crate) fn widget(&self, key: &WidgetKey) -> Option<&gtk::Widget> {
        self.mounted.get(key).map(|m| &m.widget)
    }

    pub(crate) fn root_widget(&self) -> Option<&gtk::Widget> {
        self.root.as_ref().and_then(|k| self.widget(k))
    }

    pub(crate) fn len(&self) -> usize {
        self.mounted.len()
    }

    /// Renders `tree`; returns stats and renderer diagnostics.
    pub(crate) fn render(&mut self, tree: Option<&RenderNode>, env: &Env<'_>) -> (RenderStats, Vec<Diagnostic>) {
        let mut stats = RenderStats::default();
        let mut diags = Vec::new();
        let mut seen = HashSet::new();
        self.root = tree.map(|root| {
            self.sync(root, env, &mut seen, &mut stats, &mut diags);
            root.key.clone()
        });
        let gone: Vec<WidgetKey> = self.mounted.keys().filter(|k| !seen.contains(*k)).cloned().collect();
        for key in gone {
            if let Some(m) = self.mounted.remove(&key) {
                Self::dispose(&key, m, env);
                stats.disposed += 1;
            }
        }
        (stats, diags)
    }

    /// Disposes every mounted widget.
    pub(crate) fn clear(&mut self, env: &Env<'_>) {
        for (key, m) in std::mem::take(&mut self.mounted) {
            Self::dispose(&key, m, env);
        }
        self.root = None;
    }

    fn dispose(key: &WidgetKey, m: Mounted, env: &Env<'_>) {
        let ctx = NodeContext { handle: (env.handle_for)(key), theme: env.theme };
        m.factory.dispose(&m.widget, &ctx);
        // Detach from a parent that is itself staying (a parent being disposed drops it anyway).
        // Normally the parent's `mount_children` already removed it; this is a safety net that
        // uses each container's own API.
        crate::widgets::detach(&m.widget);
    }

    fn factory_for(node: &RenderNode, env: &Env<'_>, diags: &mut Vec<Diagnostic>) -> Rc<dyn ComponentFactory> {
        match env.registry.get(&node.component) {
            Some(f) => f,
            None => {
                let mut d = Diagnostic::renderer(
                    "renderer-unknown-component",
                    format!("No native widget is registered for `{}`; showing a placeholder.", node.component),
                );
                d.component = Some(node.component.clone());
                d.statement = node.statement.clone();
                d.key = Some(node.key.clone());
                diags.push(d);
                Rc::new(FallbackFactory)
            }
        }
    }

    fn sync(
        &mut self,
        node: &RenderNode,
        env: &Env<'_>,
        seen: &mut HashSet<WidgetKey>,
        stats: &mut RenderStats,
        diags: &mut Vec<Diagnostic>,
    ) -> gtk::Widget {
        seen.insert(node.key.clone());
        let factory = Self::factory_for(node, env, diags);
        let ctx = NodeContext { handle: (env.handle_for)(&node.key), theme: env.theme };
        // Whether `create` or `update` ran for this node in this pass.
        let mut touched = true;

        let reusable = self.mounted.get(&node.key).is_some_and(|m| {
            m.node.component == node.component
                && (Rc::ptr_eq(&m.factory, &factory) || env.registry.get(&node.component).is_none())
        });
        if reusable {
            let m = self.mounted.get_mut(&node.key).expect("checked");
            if m.node.same_own_props(node) {
                stats.reused += 1;
                touched = false;
            } else {
                match m.factory.update(&m.widget, &m.node, node, &ctx) {
                    UpdateOutcome::Updated => stats.updated += 1,
                    UpdateOutcome::Replace => {
                        let old = self.mounted.remove(&node.key).expect("checked");
                        Self::dispose(&node.key, old, env);
                        stats.replaced += 1;
                        self.create(node, factory, &ctx, stats);
                    }
                }
            }
        } else {
            if let Some(old) = self.mounted.remove(&node.key) {
                Self::dispose(&node.key, old, env);
                stats.replaced += 1;
            }
            self.create(node, factory, &ctx, stats);
        }
        if let Some(m) = self.mounted.get_mut(&node.key) {
            m.node = node.clone();
        }

        // Children: sync each, then mount the ordered list if it changed.
        let children = node.children();
        let mut child_widgets = Vec::with_capacity(children.len());
        for c in &children {
            child_widgets.push(self.sync(c.node, env, seen, stats, diags));
        }
        let keys: Vec<WidgetKey> = children.iter().map(|c| c.node.key.clone()).collect();
        let m = self.mounted.get_mut(&node.key).expect("mounted above");
        // A reused child whose old parent was replaced (root or type replacement) is still
        // attached to that dying widget: detach it with the old container's own API first.
        for w in &child_widgets {
            if w.parent().is_some() && !w.is_ancestor(&m.widget) {
                crate::widgets::detach(w);
            }
        }
        // A container may hold children inside its own inner widgets (a frame, a popover), so
        // "attached" means "somewhere under this node's widget".
        let attached_ok = child_widgets.iter().all(|w| w.parent().is_some() && w.is_ancestor(&m.widget));
        if touched || m.children != keys || !attached_ok {
            let list: Vec<MountedChild<'_>> = children
                .iter()
                .zip(&child_widgets)
                .map(|(c, w)| MountedChild { slot: c.slot, key: &c.node.key, widget: w })
                .collect();
            m.factory.mount_children(&m.widget, &list, &ctx);
            m.children = keys;
        }
        m.widget.clone()
    }

    fn create(
        &mut self,
        node: &RenderNode,
        factory: Rc<dyn ComponentFactory>,
        ctx: &NodeContext,
        stats: &mut RenderStats,
    ) {
        let widget = factory.create(node, ctx);
        widget.add_css_class("openui-node");
        stats.created += 1;
        self.mounted.insert(node.key.clone(), Mounted { widget, node: node.clone(), factory, children: Vec::new() });
    }
}
