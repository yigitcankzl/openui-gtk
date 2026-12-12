//! Keyed reconciliation: the evaluated [`RenderNode`] tree → native widgets.
//!
//! A mounted widget is reused when a node with the same [`WidgetKey`] and component type (and
//! the same registered factory) appears in the next tree. Change analysis against the tree
//! rendered last: an identical subtree is skipped as a whole; otherwise the factory's
//! `update` runs only when the node's own props changed, and children are synced through
//! `mount_children` only when the ordered child widget list changed (containers then move the
//! fewest children). Everything not seen in the new tree is disposed; a disposed widget is
//! never reused (its key is dropped from the mounted set before anything else can see it).

use std::collections::HashMap;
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
    component: String,
    factory: Rc<dyn ComponentFactory>,
    /// Child keys in the order last mounted.
    children: Vec<WidgetKey>,
    /// Child widgets in the order last mounted (compared by identity).
    child_widgets: Vec<gtk::Widget>,
    /// The render pass that last saw this key.
    pass: u64,
}

/// Inputs a render pass needs besides the tree.
pub(crate) struct Env<'a> {
    pub registry: &'a Registry,
    pub theme: Theme,
    pub handle_for: &'a dyn Fn(&WidgetKey) -> NodeHandle,
    /// The view's motion driver: disposed widgets end their animations here.
    pub animator: Option<&'a crate::motion::Animator>,
}

#[derive(Default)]
pub(crate) struct Reconciler {
    mounted: HashMap<WidgetKey, Mounted>,
    root: Option<WidgetKey>,
    pass: u64,
    /// Benchmark baseline: dispose everything and create every widget again on each render.
    rebuild_all: bool,
    /// Widgets the last render created under a parent that already existed, with that
    /// parent's key, in tree order (enter motion; see `motion.rs`).
    entered: Vec<(Option<WidgetKey>, gtk::Widget)>,
}

/// One render pass: the previous tree indexed by key, and what happened.
struct Pass<'p> {
    prev: HashMap<&'p str, &'p RenderNode>,
    stats: RenderStats,
    diags: Vec<Diagnostic>,
}

impl Reconciler {
    pub(crate) fn new(rebuild_all: bool) -> Self {
        Self { rebuild_all, ..Self::default() }
    }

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

    /// The entry roots of the last render (see `entered`), taken.
    pub(crate) fn take_entered(&mut self) -> Vec<(Option<WidgetKey>, gtk::Widget)> {
        std::mem::take(&mut self.entered)
    }

    /// Renders `tree`; `prev` is the tree the mounted widgets show now (the last one rendered).
    /// Returns stats and renderer diagnostics.
    pub(crate) fn render(
        &mut self,
        tree: Option<&RenderNode>,
        prev: Option<&RenderNode>,
        env: &Env<'_>,
    ) -> (RenderStats, Vec<Diagnostic>) {
        let mut pass = Pass { prev: HashMap::new(), stats: RenderStats::default(), diags: Vec::new() };
        if self.rebuild_all {
            pass.stats.disposed += self.mounted.len();
            self.clear(env);
        } else if let Some(p) = prev {
            index(p, &mut pass.prev);
        }
        self.pass += 1;
        self.entered.clear();
        self.root = tree.map(|root| {
            self.sync(root, env, &mut pass, None, false);
            root.key.clone()
        });
        let current = self.pass;
        let gone: Vec<WidgetKey> =
            self.mounted.iter().filter(|(_, m)| m.pass != current).map(|(k, _)| k.clone()).collect();
        for key in gone {
            if let Some(m) = self.mounted.remove(&key) {
                Self::dispose(&key, m, env);
                pass.stats.disposed += 1;
            }
        }
        (pass.stats, pass.diags)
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
        if let Some(a) = env.animator {
            a.forget(&m.widget);
        }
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

    /// Marks a mounted subtree as seen in this pass without visiting its nodes' props.
    fn mark_subtree(&mut self, key: &WidgetKey) -> usize {
        let pass = self.pass;
        let mut stack = vec![key.clone()];
        let mut n = 0;
        while let Some(k) = stack.pop() {
            if let Some(m) = self.mounted.get_mut(&k) {
                m.pass = pass;
                n += 1;
                stack.extend(m.children.iter().cloned());
            }
        }
        n
    }

    /// Whether every child of `key` as last mounted is still attached under its widget.
    fn children_attached(&self, key: &WidgetKey) -> bool {
        self.mounted.get(key).is_some_and(|m| m.child_widgets.iter().all(|w| w.parent().is_some()))
    }

    fn sync(
        &mut self,
        node: &RenderNode,
        env: &Env<'_>,
        pass: &mut Pass<'_>,
        parent: Option<&WidgetKey>,
        parent_fresh: bool,
    ) -> gtk::Widget {
        if self.mounted.get(&node.key).is_some_and(|m| m.pass == self.pass) {
            // The session makes keys unique before rendering; never mount one widget twice.
            let mut d = Diagnostic::renderer(
                "renderer-key-collision",
                format!("Two nodes have the key `{}`; the second was not rendered.", node.key),
            );
            d.key = Some(node.key.clone());
            d.component = Some(node.component.clone());
            pass.diags.push(d);
            let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 0);
            return placeholder.upcast();
        }
        let factory = Self::factory_for(node, env, &mut pass.diags);
        let ctx = NodeContext { handle: (env.handle_for)(&node.key), theme: env.theme };
        let old: Option<&RenderNode> = pass.prev.get(node.key.as_str()).copied();
        // Whether `create` or `update` ran for this node in this pass.
        let mut touched = true;
        // Whether this node's widget is new in this pass (children may hang on a dying parent).
        let mut fresh = false;

        let reusable = old.is_some()
            && self.mounted.get(&node.key).is_some_and(|m| {
                m.component == node.component
                    && (Rc::ptr_eq(&m.factory, &factory) || env.registry.get(&node.component).is_none())
            });
        if reusable {
            let old = old.expect("checked");
            // Change analysis: an identical subtree whose children are all still attached is
            // skipped as a whole (no factory call, no GTK call, no child visit).
            if old == node && self.children_attached(&node.key) {
                let n = self.mark_subtree(&node.key);
                pass.stats.reused += n;
                pass.stats.skipped += n;
                return self.mounted[&node.key].widget.clone();
            }
            let m = self.mounted.get_mut(&node.key).expect("checked");
            if old.same_own_props(node) {
                pass.stats.reused += 1;
                touched = false;
            } else {
                match m.factory.update(&m.widget, old, node, &ctx) {
                    UpdateOutcome::Updated => pass.stats.updated += 1,
                    UpdateOutcome::Replace => {
                        let gone = self.mounted.remove(&node.key).expect("checked");
                        Self::dispose(&node.key, gone, env);
                        pass.stats.replaced += 1;
                        self.create(node, factory, &ctx, &mut pass.stats);
                        fresh = true;
                    }
                }
            }
        } else {
            if let Some(gone) = self.mounted.remove(&node.key) {
                Self::dispose(&node.key, gone, env);
                pass.stats.replaced += 1;
            }
            self.create(node, factory, &ctx, &mut pass.stats);
            fresh = true;
        }
        self.mounted.get_mut(&node.key).expect("mounted above").pass = self.pass;
        if fresh && !parent_fresh && !self.rebuild_all {
            self.entered.push((parent.cloned(), self.mounted[&node.key].widget.clone()));
        }

        // Children: sync each, then mount the ordered list if it changed.
        let children = node.children();
        let mut child_widgets = Vec::with_capacity(children.len());
        for c in &children {
            child_widgets.push(self.sync(c.node, env, pass, Some(&node.key), fresh));
        }
        let m = self.mounted.get_mut(&node.key).expect("mounted above");
        if fresh {
            // A reused child whose old parent was replaced (root or type replacement) is still
            // attached to that dying widget: detach it with the old container's own API first.
            for w in &child_widgets {
                if w.parent().is_some() && !w.is_ancestor(&m.widget) {
                    crate::widgets::detach(w);
                }
            }
        }
        let attached_ok = child_widgets.iter().all(|w| w.parent().is_some());
        if touched || m.child_widgets != child_widgets || !attached_ok {
            let list: Vec<MountedChild<'_>> = children
                .iter()
                .zip(&child_widgets)
                .map(|(c, w)| MountedChild { slot: c.slot, key: &c.node.key, widget: w })
                .collect();
            m.factory.mount_children(&m.widget, &list, &ctx);
            m.children = children.iter().map(|c| c.node.key.clone()).collect();
            m.child_widgets = child_widgets;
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
        self.mounted.insert(
            node.key.clone(),
            Mounted {
                widget,
                component: node.component.clone(),
                factory,
                children: Vec::new(),
                child_widgets: Vec::new(),
                pass: self.pass,
            },
        );
    }
}

/// Indexes a tree by key.
fn index<'p>(node: &'p RenderNode, out: &mut HashMap<&'p str, &'p RenderNode>) {
    out.insert(node.key.as_str(), node);
    for c in node.children() {
        index(c.node, out);
    }
}
