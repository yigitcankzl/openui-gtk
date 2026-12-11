//! Per-view state: the runtime adapter, the effect queue, tool dispatch and the render loop.
//!
//! Re-entrancy rules (GTK signals are synchronous):
//! - No `RefCell` borrow is held while calling into host code (tools, event listeners) or
//!   while GTK may emit signals into a [`NodeHandle`], except the reconciler/registry borrows
//!   during a render, when the signal guard (`applying`) makes handles ignore input.
//! - User input updates the runtime state synchronously; effects and the re-render run from
//!   the queue in [`Session::flush`], scheduled on the GLib main context (coalesced).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

use gtk::glib;
use gtk::prelude::*;

use crate::diagnostics::{Diagnostic, DiagnosticSource, Severity};
use crate::effects::{HostEvent, ToolCall, ToolHandler, ToolKind, ToolResponder, ViewEvent};
use crate::node::{PropValue, RenderNode, WidgetKey};
use crate::reconcile::{Env, Reconciler};
use crate::registry::Registry;
use crate::runtime_adapter::{Adapter, RuntimeEffect, RuntimeEvent, ToolFailure};
use crate::theme::Theme;
use crate::view::ViewOptions;

/// How many effects one flush may process before it stops (a runaway plan guard).
const MAX_EFFECTS_PER_FLUSH: usize = 10_000;
/// How many tool/renderer diagnostics are kept.
const MAX_EXTRA_DIAGNOSTICS: usize = 200;

pub(crate) type Listener = Rc<dyn Fn(&ViewEvent)>;

pub(crate) struct Session {
    pub(crate) adapter: RefCell<Adapter>,
    pub(crate) registry: RefCell<Registry>,
    pub(crate) tools: RefCell<HashMap<String, Rc<dyn ToolHandler>>>,
    pub(crate) listeners: RefCell<Vec<(u64, Listener)>>,
    pub(crate) next_listener: Cell<u64>,
    reconciler: RefCell<Reconciler>,
    /// The tree last rendered.
    tree: RefCell<Option<RenderNode>>,
    pub(crate) container: gtk::Box,
    pub(crate) theme: Cell<Theme>,
    pub(crate) options: ViewOptions,
    /// Bumped by `reset`/`cancel`: replies from older generations are stale.
    pub(crate) generation: Cell<u64>,
    /// True while the reconciler applies a render (signal guard).
    applying: Cell<bool>,
    flushing: Cell<bool>,
    flush_scheduled: Cell<bool>,
    dirty: Cell<bool>,
    pub(crate) cancelled: Cell<bool>,
    effects: RefCell<VecDeque<RuntimeEffect>>,
    replies: RefCell<VecDeque<(u64, Result<serde_json::Value, ToolFailure>)>>,
    /// Diagnostics of the last render (language + renderer).
    render_diagnostics: RefCell<Vec<Diagnostic>>,
    /// Tool and lifecycle diagnostics, most recent last.
    extra_diagnostics: RefCell<Vec<Diagnostic>>,
    weak_self: Weak<Session>,
}

/// A rendered node's link back to its view, for signal handlers. Cheap to clone; holds only a
/// weak reference, so handlers never keep a view alive.
#[derive(Clone)]
pub struct NodeHandle {
    session: Weak<Session>,
    key: WidgetKey,
}

impl std::fmt::Debug for NodeHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeHandle").field("key", &self.key).finish()
    }
}

impl NodeHandle {
    pub fn key(&self) -> &WidgetKey {
        &self.key
    }

    /// The user changed this control's value. When the node's `prop` is a binding, the bound
    /// `$name` is written; otherwise the value is stored as a form field (spec section 5.3)
    /// named by the node's `name` prop (or its statement), with `field_type` as its
    /// `componentType` (`"input"` for text inputs). Ignored while the view applies a render.
    pub fn user_input(&self, prop: &str, field_type: &str, value: serde_json::Value) {
        if let Some(s) = self.session.upgrade()
            && !s.applying.get()
        {
            s.user_input(&self.key, prop, field_type, value);
        }
    }

    /// The user activated this control (click, Enter): runs the plan in the node's `prop`
    /// (usually `action`), or sends the node's `label` to the assistant when it has no plan.
    pub fn activate(&self, prop: &str) {
        if let Some(s) = self.session.upgrade()
            && !s.applying.get()
        {
            s.activate(&self.key, prop);
        }
    }
}

impl NodeHandle {
    /// The user followed a link inside this node (a Markdown or table-cell link): emits a
    /// [`HostEvent`] of kind `open_url` with `params.url`, exactly as an `@OpenUrl` step does.
    /// The SDK never opens anything itself; the host applies its URL policy. Ignored while the
    /// view applies a render.
    pub fn open_url(&self, url: &str) {
        if let Some(s) = self.session.upgrade()
            && !s.applying.get()
        {
            s.emit(ViewEvent::Host(HostEvent {
                kind: "open_url".into(),
                params: serde_json::json!({ "url": url }),
                message: String::new(),
                form_state: serde_json::Value::Null,
                form_name: None,
            }));
        }
    }

    /// Whether the view's program is still streaming (`push` without `finish`). Widgets that
    /// react to value changes (`Celebration`) wait for the stream to end.
    pub fn is_streaming(&self) -> bool {
        self.session.upgrade().is_some_and(|s| s.adapter.borrow().phase() == crate::runtime_adapter::Phase::Streaming)
    }
}

/// Finds `key` in `node`, with the name of the nearest enclosing `Form` that has one.
fn find_with_form<'a>(
    node: &'a RenderNode,
    key: &WidgetKey,
    form: Option<&'a str>,
) -> Option<(&'a RenderNode, Option<&'a str>)> {
    if &node.key == key {
        return Some((node, form));
    }
    let form = if node.component == "Form" { node.str_prop("name").or(form) } else { form };
    node.children().into_iter().find_map(|c| find_with_form(c.node, key, form))
}

fn now_ms() -> u64 {
    (glib::monotonic_time() / 1000).max(0) as u64
}

impl Session {
    pub(crate) fn new(adapter: Adapter, options: ViewOptions) -> Rc<Self> {
        crate::theme::ensure_css();
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.add_css_class("openui-view");
        container.set_hexpand(true);
        Rc::new_cyclic(|weak| Session {
            adapter: RefCell::new(adapter),
            registry: RefCell::new(Registry::with_builtins()),
            tools: RefCell::new(HashMap::new()),
            listeners: RefCell::new(Vec::new()),
            next_listener: Cell::new(1),
            reconciler: RefCell::new(Reconciler::default()),
            tree: RefCell::new(None),
            container,
            theme: Cell::new(Theme::System),
            options,
            generation: Cell::new(0),
            applying: Cell::new(false),
            flushing: Cell::new(false),
            flush_scheduled: Cell::new(false),
            dirty: Cell::new(false),
            cancelled: Cell::new(false),
            effects: RefCell::new(VecDeque::new()),
            replies: RefCell::new(VecDeque::new()),
            render_diagnostics: RefCell::new(Vec::new()),
            extra_diagnostics: RefCell::new(Vec::new()),
            weak_self: weak.clone(),
        })
    }

    pub(crate) fn enqueue(&self, effects: Vec<RuntimeEffect>) {
        self.effects.borrow_mut().extend(effects);
        self.schedule_flush();
    }

    fn schedule_flush(&self) {
        if self.flush_scheduled.replace(true) {
            return;
        }
        let weak = self.weak_self.clone();
        glib::idle_add_local_once(move || {
            if let Some(s) = weak.upgrade() {
                s.flush_scheduled.set(false);
                s.flush();
            }
        });
    }

    pub(crate) fn add_diagnostic(&self, d: Diagnostic) {
        let mut v = self.extra_diagnostics.borrow_mut();
        v.push(d);
        let len = v.len();
        if len > MAX_EXTRA_DIAGNOSTICS {
            v.drain(..len - MAX_EXTRA_DIAGNOSTICS);
        }
    }

    pub(crate) fn diagnostics(&self) -> Vec<Diagnostic> {
        let mut out = self.render_diagnostics.borrow().clone();
        out.extend(self.extra_diagnostics.borrow().iter().cloned());
        out
    }

    pub(crate) fn tree(&self) -> Option<RenderNode> {
        self.tree.borrow().clone()
    }

    pub(crate) fn widget_for(&self, key: &str) -> Option<gtk::Widget> {
        self.reconciler.borrow().widget(&WidgetKey::new(key)).cloned()
    }

    pub(crate) fn mounted_count(&self) -> usize {
        self.reconciler.borrow().len()
    }

    fn emit(&self, event: ViewEvent) {
        let listeners: Vec<Listener> = self.listeners.borrow().iter().map(|(_, l)| l.clone()).collect();
        for l in listeners {
            l(&event);
        }
    }

    /// Runs queued effects and tool replies until quiet, then renders once if needed.
    pub(crate) fn flush(&self) {
        if self.flushing.replace(true) {
            return;
        }
        let mut processed = 0;
        loop {
            if processed >= MAX_EFFECTS_PER_FLUSH {
                let mut d = Diagnostic::renderer(
                    "renderer-effect-limit",
                    "Too many effects in one update; the rest were dropped.",
                );
                d.severity = Severity::Error;
                self.add_diagnostic(d);
                self.effects.borrow_mut().clear();
                self.replies.borrow_mut().clear();
                break;
            }
            let effect = self.effects.borrow_mut().pop_front();
            if let Some(effect) = effect {
                processed += 1;
                self.handle_effect(effect);
                continue;
            }
            let reply = self.replies.borrow_mut().pop_front();
            if let Some((id, result)) = reply {
                processed += 1;
                let fx = self.adapter.borrow_mut().deliver(id, result, now_ms());
                self.effects.borrow_mut().extend(fx);
                continue;
            }
            break;
        }
        if self.dirty.replace(false) {
            self.render();
        }
        self.flushing.set(false);
    }

    fn handle_effect(&self, effect: RuntimeEffect) {
        match effect {
            RuntimeEffect::Redraw => self.dirty.set(true),
            RuntimeEffect::Event(ev) => self.emit(ViewEvent::Host(host_event(ev))),
            RuntimeEffect::Fetch { id, statement, tool, args, mutation } => {
                let handler = self.tools.borrow().get(&tool).cloned();
                match handler {
                    Some(h) => {
                        let call = ToolCall {
                            tool: tool.clone(),
                            args: args.to_json(),
                            kind: if mutation { ToolKind::Mutation } else { ToolKind::Query },
                            statement,
                            request_id: id,
                        };
                        let responder = ToolResponder {
                            session: self.weak_self.clone(),
                            request_id: id,
                            generation: self.generation.get(),
                            tool,
                        };
                        h.call(call, responder);
                    }
                    None => {
                        let registered: Vec<String> = self.tools.borrow().keys().cloned().collect();
                        self.add_diagnostic(Diagnostic {
                            severity: Severity::Error,
                            source: DiagnosticSource::Tool,
                            code: "tool-not-registered".into(),
                            message: format!(
                                "The program called `{tool}`, which the host did not register; it was not run."
                            ),
                            statement: Some(statement),
                            component: None,
                            key: None,
                        });
                        self.replies.borrow_mut().push_back((id, Err(ToolFailure::NotFound { registered })));
                    }
                }
            }
            RuntimeEffect::Wake { at_ms } => {
                let generation = self.generation.get();
                let delay = at_ms.saturating_sub(now_ms());
                let weak = self.weak_self.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
                    if let Some(s) = weak.upgrade()
                        && s.generation.get() == generation
                    {
                        let fx = s.adapter.borrow_mut().tick(now_ms());
                        s.enqueue(fx);
                    }
                });
            }
        }
    }

    pub(crate) fn tool_reply(&self, id: u64, generation: u64, tool: &str, result: Result<serde_json::Value, String>) {
        if generation != self.generation.get() {
            self.add_diagnostic(Diagnostic {
                severity: Severity::Warning,
                source: DiagnosticSource::Tool,
                code: "tool-stale-reply".into(),
                message: format!("A reply from `{tool}` (request {id}) arrived after reset/cancel and was ignored."),
                statement: None,
                component: None,
                key: None,
            });
            return;
        }
        self.replies.borrow_mut().push_back((id, result.map_err(ToolFailure::Failed)));
        self.schedule_flush();
    }

    fn render(&self) {
        let (tree, mut diags) = self.adapter.borrow().tree();
        self.applying.set(true);
        let (stats, renderer_diags) = {
            let registry = self.registry.borrow();
            let weak = self.weak_self.clone();
            let handle_for = move |k: &WidgetKey| NodeHandle { session: weak.clone(), key: k.clone() };
            let env = Env { registry: &registry, theme: self.theme.get(), handle_for: &handle_for };
            let mut rec = self.reconciler.borrow_mut();
            let out = rec.render(tree.as_ref(), &env);
            self.place_root(rec.root_widget());
            out
        };
        self.applying.set(false);
        *self.tree.borrow_mut() = tree;
        diags.extend(renderer_diags);
        *self.render_diagnostics.borrow_mut() = diags;
        self.emit(ViewEvent::Rendered(stats));
    }

    fn place_root(&self, root: Option<&gtk::Widget>) {
        let mut child = self.container.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            if Some(&c) != root {
                self.container.remove(&c);
            }
        }
        if let Some(root) = root
            && root.parent().is_none()
        {
            self.container.append(root);
        }
    }

    /// Drops every widget and pending effect (used by `reset`).
    pub(crate) fn clear(&self) {
        self.effects.borrow_mut().clear();
        self.replies.borrow_mut().clear();
        self.dirty.set(false);
        self.applying.set(true);
        {
            let registry = self.registry.borrow();
            let weak = self.weak_self.clone();
            let handle_for = move |k: &WidgetKey| NodeHandle { session: weak.clone(), key: k.clone() };
            let env = Env { registry: &registry, theme: self.theme.get(), handle_for: &handle_for };
            self.reconciler.borrow_mut().clear(&env);
        }
        self.place_root(None);
        self.applying.set(false);
        *self.tree.borrow_mut() = None;
        self.render_diagnostics.borrow_mut().clear();
        self.extra_diagnostics.borrow_mut().clear();
    }

    pub(crate) fn drop_pending_replies(&self) {
        self.replies.borrow_mut().clear();
    }

    fn user_input(&self, key: &WidgetKey, prop: &str, field_type: &str, value: serde_json::Value) {
        let target = {
            let tree = self.tree.borrow();
            let Some((node, form)) = tree.as_ref().and_then(|t| find_with_form(t, key, None)) else { return };
            match node.prop(prop) {
                Some(PropValue::Binding { target, .. }) => Input::Bound(target.clone()),
                _ => {
                    let name = node
                        .str_prop("name")
                        .map(str::to_string)
                        .or_else(|| node.statement.clone())
                        .unwrap_or_else(|| node.key.to_string());
                    Input::Field { form: form.map(str::to_string), name }
                }
            }
        };
        let fx = {
            let mut a = self.adapter.borrow_mut();
            match target {
                Input::Bound(t) => a.write(&t, value),
                Input::Field { form, name } => a.set_field(form.as_deref(), field_type, &name, value),
            }
        };
        self.enqueue(fx);
    }

    fn activate(&self, key: &WidgetKey, prop: &str) {
        let (label, form, plan) = {
            let tree = self.tree.borrow();
            let Some((node, form)) = tree.as_ref().and_then(|t| find_with_form(t, key, None)) else { return };
            let label = node.prop("label").and_then(PropValue::to_display_text).unwrap_or_default();
            (label, form.map(str::to_string), plan_of(node.prop(prop)))
        };
        let fx = self.adapter.borrow_mut().act(&label, form.as_deref(), plan.as_ref());
        self.enqueue(fx);
    }
}

enum Input {
    Bound(String),
    Field { form: Option<String>, name: String },
}

/// An action prop as one plan: a single plan, or a list of plans run in order.
fn plan_of(v: Option<&PropValue>) -> Option<crate::node::ActionPlan> {
    match v? {
        PropValue::Action(p) => Some(p.clone()),
        PropValue::List(items) => {
            let mut steps = Vec::new();
            for i in items {
                if let PropValue::Action(p) = i {
                    steps.extend(p.0.steps.iter().cloned());
                }
            }
            (!steps.is_empty()).then(|| crate::node::ActionPlan(Rc::new(openui_lang::Plan { steps })))
        }
        _ => None,
    }
}

fn host_event(ev: RuntimeEvent) -> HostEvent {
    HostEvent {
        kind: ev.kind,
        params: openui_lang::Value::Map(ev.params).to_json(),
        message: ev.message,
        form_state: ev.form_state.to_json(),
        form_name: ev.form_name,
    }
}
