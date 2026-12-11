//! Per-view state: the runtime adapter, the effect queue, tool dispatch and the render loop.
//!
//! Re-entrancy rules (GTK signals are synchronous):
//! - No `RefCell` borrow is held while calling into host code (tools, event listeners) or
//!   while GTK may emit signals into a [`NodeHandle`], except the reconciler/registry borrows
//!   during a render, when the signal guard (`applying`) makes handles ignore input.
//! - User input updates the runtime state synchronously; effects and the re-render run from
//!   the queue in [`Session::flush`], scheduled on the GLib main context (coalesced).
//! - Tool handlers run from the queue, never from inside a render or a widget signal; a sync
//!   handler that answers at once re-enters [`Session::tool_reply`] with nothing borrowed.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::{Rc, Weak};

use gtk::glib;
use gtk::prelude::*;

use crate::bindings::{self, Annotation};
use crate::diagnostics::{Diagnostic, DiagnosticSource, Severity};
use crate::effects::{
    HostEvent, QueryStatus, ToolActivity, ToolCall, ToolError, ToolHandler, ToolKind, ToolOptions, ToolPhase,
    ToolResponder, ViewEvent,
};
use crate::node::{PropValue, RenderNode, WidgetKey};
use crate::reconcile::{Env, Reconciler};
use crate::registry::Registry;
use crate::runtime_adapter::{Adapter, Phase, RuntimeEffect, RuntimeEvent, ToolFailure};
use crate::theme::Theme;
use crate::view::ViewOptions;

/// How many effects one flush may process before it stops (a runaway plan guard).
const MAX_EFFECTS_PER_FLUSH: usize = 10_000;
/// How many tool/renderer diagnostics are kept.
const MAX_EXTRA_DIAGNOSTICS: usize = 200;

pub(crate) type Listener = Rc<dyn Fn(&ViewEvent)>;

/// A registered host tool and its policy.
pub(crate) struct RegisteredTool {
    pub(crate) handler: Rc<dyn ToolHandler>,
    pub(crate) options: ToolOptions,
}

/// A tool call handed to a handler and not answered yet.
struct Pending {
    tool: String,
    statement: String,
    kind: ToolKind,
    cancelled: Rc<Cell<bool>>,
    timeout: Option<glib::SourceId>,
}

pub(crate) struct Session {
    pub(crate) adapter: RefCell<Adapter>,
    pub(crate) registry: RefCell<Registry>,
    pub(crate) tools: RefCell<HashMap<String, Rc<RegisteredTool>>>,
    pub(crate) listeners: RefCell<Vec<(u64, Listener)>>,
    pub(crate) next_listener: Cell<u64>,
    reconciler: RefCell<Reconciler>,
    /// The tree last rendered (annotated, see `bindings`).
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
    /// Tool calls in flight, by request id.
    pending: RefCell<HashMap<u64, Pending>>,
    /// Calls waiting for a free slot under a tool's concurrency limit, by tool.
    waiting: RefCell<HashMap<String, VecDeque<ToolCall>>>,
    /// Requests cancelled because a newer fetch of the same query replaced them.
    abandoned: RefCell<HashSet<u64>>,
    /// Validation errors shown under fields, by (form, field).
    form_errors: RefCell<HashMap<(String, String), String>>,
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

    /// Whether the view this node belongs to still exists (timers use it to stop).
    pub fn is_alive(&self) -> bool {
        self.session.strong_count() > 0
    }

    /// Whether the view is applying a render right now (programmatic widget changes).
    pub fn is_applying(&self) -> bool {
        self.session.upgrade().is_some_and(|s| s.applying.get())
    }

    /// The node's prop `prop` as last rendered, as JSON (a binding gives its state value).
    /// Lets a handler read the model, for example to restore a number field's text on blur.
    pub fn value(&self, prop: &str) -> Option<serde_json::Value> {
        self.node(|n| n.prop(prop).map(bindings::prop_json)).flatten()
    }

    /// Reads the node as last rendered.
    pub(crate) fn node<R>(&self, f: impl FnOnce(&RenderNode) -> R) -> Option<R> {
        let s = self.session.upgrade()?;
        let tree = s.tree.borrow();
        let node = tree.as_ref()?.find(&self.key)?;
        Some(f(node))
    }

    /// The user changed this control's value. When the node's `prop` is a binding, the bound
    /// `$name` is written; otherwise the value is stored as a form field (spec section 5.3)
    /// named by the node's `name` prop, statement or label (see `bindings`), with `field_type`
    /// as its `componentType` (`"input"` for text inputs). An edit clears the field's
    /// validation error. Ignored while the view applies a render.
    pub fn user_input(&self, prop: &str, field_type: &str, value: serde_json::Value) {
        if let Some(s) = self.session.upgrade()
            && !s.applying.get()
        {
            s.user_input(&self.key, prop, field_type, value);
        }
    }

    /// The user followed a link shown by this node. Only an absolute http(s) URL is accepted;
    /// the view never opens anything itself: the host gets an `open_url` [`crate::HostEvent`]
    /// (the same event `@OpenUrl` produces) and decides. Returns whether the URL was accepted.
    /// Ignored while the view applies a render.
    pub fn open_url(&self, url: &str) -> bool {
        let Some(url) = crate::widgets::style::web_url(url) else { return false };
        match self.session.upgrade() {
            Some(s) if !s.applying.get() => {
                let plan = crate::node::ActionPlan(Rc::new(openui_lang::Plan {
                    steps: vec![openui_lang::Step::OpenUrl { url }],
                }));
                let fx = s.adapter.borrow_mut().act("", None, Some(&plan));
                s.enqueue(fx);
                true
            }
            _ => false,
        }
    }

    /// The user activated this control (click, Enter): runs the plan in the node's `prop`
    /// (usually `action`), or sends the node's `label` to the assistant when it has no plan.
    pub fn activate(&self, prop: &str) {
        self.activate_with(prop, None, true);
    }

    /// Like [`NodeHandle::activate`], with the message a plan-less send uses (`None`: the
    /// node's `label`) and whether a control without a plan sends at all (upstream: a
    /// `Button` does; an `IconButton` or `Pressable` without an action does nothing).
    /// Inside a `Form`, a send checks every field's rules first and stops on an error; while
    /// the program is still streaming nothing runs.
    pub fn activate_with(&self, prop: &str, message: Option<&str>, send_without_plan: bool) {
        if let Some(s) = self.session.upgrade()
            && !s.applying.get()
        {
            s.activate(&self.key, prop, message, send_without_plan);
        }
    }

    /// The control lost focus: checks its rules when it sits in a `Form` (spec section 5.4).
    pub fn validate(&self) {
        if let Some(s) = self.session.upgrade()
            && !s.applying.get()
        {
            s.validate(&self.key);
        }
    }

    /// Enter in a single-line field: inside a `Form`, activates the form's first sending
    /// `Button` (its keyboard submit); does nothing outside a form.
    pub fn submit(&self) {
        if let Some(s) = self.session.upgrade()
            && !s.applying.get()
        {
            s.submit(&self.key);
        }
    }
}

impl NodeHandle {
    /// Whether the view's program is still streaming (`push` without `finish`). Widgets that
    /// react to value changes (`Celebration`) wait for the stream to end.
    pub fn is_streaming(&self) -> bool {
        self.session.upgrade().is_some_and(|s| s.adapter.borrow().phase() == crate::runtime_adapter::Phase::Streaming)
    }
}

/// Finds `key` in `node`, with the nearest enclosing `Form`.
fn find_with_form<'a>(
    node: &'a RenderNode,
    key: &WidgetKey,
    form: Option<&'a RenderNode>,
) -> Option<(&'a RenderNode, Option<&'a RenderNode>)> {
    if &node.key == key {
        return Some((node, form));
    }
    let form = if node.component == "Form" { Some(node) } else { form };
    node.children().into_iter().find_map(|c| find_with_form(c.node, key, form))
}

fn now_ms() -> u64 {
    (glib::monotonic_time() / 1000).max(0) as u64
}

fn tool_diag(severity: Severity, code: &str, message: String, statement: Option<String>) -> Diagnostic {
    Diagnostic {
        severity,
        source: DiagnosticSource::Tool,
        code: code.into(),
        message,
        statement,
        component: None,
        key: None,
    }
}

impl Session {
    pub(crate) fn new(adapter: Adapter, options: ViewOptions) -> Rc<Self> {
        crate::theme::ensure_css();
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.add_css_class("openui-view");
        container.set_hexpand(true);
        crate::theme::apply(container.upcast_ref(), Theme::System);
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
            pending: RefCell::new(HashMap::new()),
            waiting: RefCell::new(HashMap::new()),
            abandoned: RefCell::new(HashSet::new()),
            form_errors: RefCell::new(HashMap::new()),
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

    pub(crate) fn pending_tool_calls(&self) -> usize {
        self.pending.borrow().len() + self.waiting.borrow().values().map(VecDeque::len).sum::<usize>()
    }

    pub(crate) fn query_status(&self, statement: &str) -> Option<QueryStatus> {
        let (loading, error, has_result) = self.adapter.borrow().query_status(statement)?;
        Some(QueryStatus { loading, error, has_result })
    }

    pub(crate) fn refresh(&self) {
        let fx = self.adapter.borrow_mut().refresh();
        self.enqueue(fx);
    }

    /// Reports a tool call step to listeners ([`ViewEvent::Tool`]).
    fn emit_tool(&self, call: &ToolCall, phase: ToolPhase) {
        self.emit(ViewEvent::Tool(ToolActivity {
            request_id: call.request_id,
            tool: call.tool.clone(),
            kind: Some(call.kind),
            statement: Some(call.statement.clone()),
            phase,
        }));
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
                let kind = if mutation { ToolKind::Mutation } else { ToolKind::Query };
                let call = ToolCall { tool, args: args.to_json(), kind, statement, request_id: id };
                self.dispatch(call);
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

    /// Applies the tool policy to one call and starts (or queues) it.
    fn dispatch(&self, call: ToolCall) {
        if call.kind == ToolKind::Query {
            // A later fetch of the same query is already queued: this one's arguments are
            // stale, and the runtime would drop its reply, so it is never sent.
            let superseded = self.effects.borrow().iter().any(|e| {
                matches!(e, RuntimeEffect::Fetch { statement, mutation: false, .. } if *statement == call.statement)
            });
            if superseded {
                return;
            }
            self.abandon_query(&call.statement);
        }
        let registered = self.tools.borrow().get(&call.tool).cloned();
        let Some(tool) = registered else {
            let registered: Vec<String> = self.tools.borrow().keys().cloned().collect();
            self.add_diagnostic(tool_diag(
                Severity::Error,
                "tool-not-registered",
                format!("The program called `{}`, which the host did not register; it was not run.", call.tool),
                Some(call.statement.clone()),
            ));
            self.replies.borrow_mut().push_back((call.request_id, Err(ToolFailure::NotFound { registered })));
            let message = format!("`{}` is not registered", call.tool);
            self.emit_tool(&call, ToolPhase::Refused { code: "tool-not-registered".into(), message });
            return;
        };
        let allowed = match call.kind {
            ToolKind::Query => tool.options.allow_query,
            ToolKind::Mutation => tool.options.allow_mutation,
        };
        if !allowed {
            let what = if call.kind == ToolKind::Mutation { "a Mutation" } else { "a Query" };
            let message = format!("Tool `{}` may not be called from {what}; it was not run.", call.tool);
            self.add_diagnostic(tool_diag(
                Severity::Error,
                "tool-not-allowed",
                message.clone(),
                Some(call.statement.clone()),
            ));
            self.replies.borrow_mut().push_back((call.request_id, Err(ToolFailure::Failed(message.clone()))));
            self.emit_tool(&call, ToolPhase::Refused { code: "tool-not-allowed".into(), message });
            return;
        }
        if let Some(schema) = &tool.options.input_schema
            && let Some(problem) = crate::effects::check_schema(schema, &call.args, "")
        {
            let message = format!("Invalid arguments for `{}`: {problem}", call.tool);
            self.add_diagnostic(tool_diag(
                Severity::Error,
                "tool-invalid-arguments",
                message.clone(),
                Some(call.statement.clone()),
            ));
            self.replies.borrow_mut().push_back((call.request_id, Err(ToolFailure::Failed(message.clone()))));
            self.emit_tool(&call, ToolPhase::Refused { code: "tool-invalid-arguments".into(), message });
            return;
        }
        let limit = tool.options.max_concurrent;
        let in_flight = self.pending.borrow().values().filter(|p| p.tool == call.tool).count();
        if limit > 0 && in_flight >= limit {
            self.emit_tool(&call, ToolPhase::Queued { args: call.args.clone() });
            self.waiting.borrow_mut().entry(call.tool.clone()).or_default().push_back(call);
            return;
        }
        self.start(call, &tool);
    }

    /// Cancels in-flight and waiting fetches of query `statement` (a newer fetch replaces them).
    fn abandon_query(&self, statement: &str) {
        let ids: Vec<u64> = self
            .pending
            .borrow()
            .iter()
            .filter(|(_, p)| p.kind == ToolKind::Query && p.statement == statement)
            .map(|(id, _)| *id)
            .collect();
        let mut freed = Vec::new();
        for id in ids {
            if let Some(p) = self.pending.borrow_mut().remove(&id) {
                p.cancelled.set(true);
                if let Some(src) = p.timeout {
                    src.remove();
                }
                self.abandoned.borrow_mut().insert(id);
                freed.push(p.tool);
            }
        }
        for queue in self.waiting.borrow_mut().values_mut() {
            queue.retain(|c| !(c.kind == ToolKind::Query && c.statement == statement));
        }
        for tool in freed {
            self.start_next(&tool);
        }
    }

    fn start(&self, call: ToolCall, tool: &RegisteredTool) {
        let id = call.request_id;
        let cancelled = Rc::new(Cell::new(false));
        let timeout = tool.options.timeout.map(|d| {
            let weak = self.weak_self.clone();
            let generation = self.generation.get();
            glib::timeout_add_local_once(d, move || {
                if let Some(s) = weak.upgrade()
                    && s.generation.get() == generation
                {
                    s.on_timeout(id, d);
                }
            })
        });
        self.pending.borrow_mut().insert(
            id,
            Pending {
                tool: call.tool.clone(),
                statement: call.statement.clone(),
                kind: call.kind,
                cancelled: cancelled.clone(),
                timeout,
            },
        );
        let responder = ToolResponder {
            session: self.weak_self.clone(),
            request_id: id,
            generation: self.generation.get(),
            tool: call.tool.clone(),
            cancelled,
        };
        let handler = tool.handler.clone();
        self.emit_tool(&call, ToolPhase::Started { args: call.args.clone() });
        handler.call(call, responder);
    }

    fn start_next(&self, tool: &str) {
        let Some(registered) = self.tools.borrow().get(tool).cloned() else { return };
        let limit = registered.options.max_concurrent;
        let in_flight = self.pending.borrow().values().filter(|p| p.tool == tool).count();
        if limit > 0 && in_flight >= limit {
            return;
        }
        let next = self.waiting.borrow_mut().get_mut(tool).and_then(VecDeque::pop_front);
        if let Some(call) = next {
            self.start(call, &registered);
        }
    }

    fn on_timeout(&self, id: u64, after: std::time::Duration) {
        let Some(mut p) = self.pending.borrow_mut().remove(&id) else { return };
        // The source is running now; dropping its id does not remove it again.
        p.timeout = None;
        p.cancelled.set(true);
        let message = format!("`{}` did not answer within {} ms", p.tool, after.as_millis());
        self.add_diagnostic(tool_diag(Severity::Error, "tool-timeout", message.clone(), Some(p.statement.clone())));
        self.replies.borrow_mut().push_back((id, Err(ToolFailure::Failed(message.clone()))));
        self.emit(ViewEvent::Tool(ToolActivity {
            request_id: id,
            tool: p.tool.clone(),
            kind: Some(p.kind),
            statement: Some(p.statement.clone()),
            phase: ToolPhase::Failed { code: "tool-timeout".into(), message },
        }));
        self.schedule_flush();
        self.start_next(&p.tool);
    }

    pub(crate) fn tool_reply(
        &self,
        id: u64,
        generation: u64,
        tool: &str,
        result: Result<serde_json::Value, ToolError>,
    ) {
        if generation != self.generation.get() {
            self.add_diagnostic(tool_diag(
                Severity::Warning,
                "tool-stale-reply",
                format!("A reply from `{tool}` (request {id}) arrived after reset/cancel and was ignored."),
                None,
            ));
            self.emit_ignored(id, tool, "tool-stale-reply");
            return;
        }
        let pending = self.pending.borrow_mut().remove(&id);
        let Some(p) = pending else {
            let superseded = self.abandoned.borrow_mut().remove(&id);
            if !superseded {
                self.add_diagnostic(tool_diag(
                    Severity::Warning,
                    "tool-late-reply",
                    format!("A reply from `{tool}` (request {id}) came after it timed out or was answered; ignored."),
                    None,
                ));
            }
            self.emit_ignored(id, tool, if superseded { "superseded" } else { "tool-late-reply" });
            return;
        };
        if let Some(src) = p.timeout {
            src.remove();
        }
        let phase = match &result {
            Ok(v) => ToolPhase::Succeeded { result: v.clone() },
            Err(e) => ToolPhase::Failed { code: e.code.clone(), message: e.message.clone() },
        };
        let result = match result {
            Ok(v) => Ok(v),
            Err(e) => {
                if e.code != "tool-error" {
                    self.add_diagnostic(tool_diag(
                        Severity::Error,
                        &e.code,
                        format!("`{tool}` failed: {}", e.message),
                        Some(p.statement.clone()),
                    ));
                }
                Err(ToolFailure::Failed(e.message))
            }
        };
        self.replies.borrow_mut().push_back((id, result));
        self.emit(ViewEvent::Tool(ToolActivity {
            request_id: id,
            tool: tool.to_string(),
            kind: Some(p.kind),
            statement: Some(p.statement.clone()),
            phase,
        }));
        self.schedule_flush();
        self.start_next(&p.tool);
    }

    fn emit_ignored(&self, id: u64, tool: &str, code: &str) {
        self.emit(ViewEvent::Tool(ToolActivity {
            request_id: id,
            tool: tool.to_string(),
            kind: None,
            statement: None,
            phase: ToolPhase::Ignored { code: code.to_string() },
        }));
    }

    /// Cancels every call in flight or waiting (reset, cancel, drop).
    pub(crate) fn cancel_tool_calls(&self) {
        let pending: Vec<Pending> = self.pending.borrow_mut().drain().map(|(_, p)| p).collect();
        for p in pending {
            p.cancelled.set(true);
            if let Some(src) = p.timeout {
                src.remove();
            }
        }
        self.waiting.borrow_mut().clear();
        self.abandoned.borrow_mut().clear();
    }

    fn render(&self) {
        let (mut tree, mut diags) = self.adapter.borrow().tree();
        if let Some(t) = tree.as_mut() {
            let adapter = self.adapter.borrow();
            let errors = self.form_errors.borrow();
            let field = |form: Option<&str>, name: &str| adapter.field_value(form, name);
            let a = Annotation {
                lib: &adapter.library().inner,
                field: &field,
                errors: &errors,
                streaming: adapter.phase() == Phase::Streaming,
            };
            bindings::annotate(t, None, &a);
        }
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
        self.cancel_tool_calls();
        self.form_errors.borrow_mut().clear();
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
        self.cancel_tool_calls();
    }

    /// The node for `key` in the last rendered tree, with its form; `f` reads them.
    fn with_node<R>(&self, key: &WidgetKey, f: impl FnOnce(&RenderNode, Option<&RenderNode>) -> R) -> Option<R> {
        let tree = self.tree.borrow();
        let (node, form) = tree.as_ref().and_then(|t| find_with_form(t, key, None))?;
        Some(f(node, form))
    }

    fn user_input(&self, key: &WidgetKey, prop: &str, field_type: &str, value: serde_json::Value) {
        let found = self.with_node(key, |node, form| {
            let form = form.map(bindings::form_name);
            let name = bindings::field_name(node);
            let target = match node.prop(prop) {
                Some(PropValue::Binding { target, .. }) => Input::Bound(target.clone()),
                _ => Input::Field,
            };
            (target, form, name)
        });
        let Some((target, form, name)) = found else { return };
        let cleared =
            form.as_ref().is_some_and(|f| self.form_errors.borrow_mut().remove(&(f.clone(), name.clone())).is_some());
        let field = matches!(target, Input::Field);
        let fx = {
            let mut a = self.adapter.borrow_mut();
            match target {
                Input::Bound(t) => a.write(&t, value),
                Input::Field => a.set_field(form.as_deref(), field_type, &name, value),
            }
        };
        // A form field is injected into the render tree (see `bindings::annotate`), so the
        // tree must be rebuilt even when no statement reads the field.
        if cleared || field {
            self.dirty.set(true);
        }
        self.enqueue(fx);
    }

    /// Checks one field's rules (blur).
    fn validate(&self, key: &WidgetKey) {
        // Apply queued edits first: the rules read the rendered (annotated) tree.
        self.flush();
        let lib = self.adapter.borrow().library().inner.clone();
        let found = self.with_node(key, |node, form| {
            let form = bindings::form_name(form?);
            let prop = bindings::value_prop(&lib, &node.component)?;
            let error = bindings::check(node, &bindings::current_value(node, prop));
            Some((form, bindings::field_name(node), error))
        });
        let Some(Some((form, name, error))) = found else { return };
        let changed = {
            let mut errors = self.form_errors.borrow_mut();
            let k = (form, name);
            match error {
                Some(e) => errors.insert(k, e.clone()).as_ref() != Some(&e),
                None => errors.remove(&k).is_some(),
            }
        };
        if changed {
            self.dirty.set(true);
            self.schedule_flush();
        }
    }

    /// Checks every field of `form` (a send); records the errors; true when all pass.
    fn validate_form(&self, form: &RenderNode) -> bool {
        let lib = self.adapter.borrow().library().inner.clone();
        let name = bindings::form_name(form);
        let mut found = Vec::new();
        for field in bindings::form_fields(form) {
            let Some(prop) = bindings::value_prop(&lib, &field.component) else { continue };
            if let Some(e) = bindings::check(field, &bindings::current_value(field, prop)) {
                found.push((bindings::field_name(field), e));
            }
        }
        let ok = found.is_empty();
        let changed = {
            let mut errors = self.form_errors.borrow_mut();
            let before = errors.len();
            errors.retain(|(f, _), _| f != &name);
            let removed = before != errors.len();
            for (field, e) in found {
                errors.insert((name.clone(), field), e);
            }
            removed || !ok
        };
        if changed {
            self.dirty.set(true);
            self.schedule_flush();
        }
        ok
    }

    fn activate(&self, key: &WidgetKey, prop: &str, message: Option<&str>, send_without_plan: bool) {
        // Apply queued edits first: the plan and the form's rules read the latest values.
        self.flush();
        if self.adapter.borrow().phase() == Phase::Streaming {
            let mut d = Diagnostic::renderer(
                "action-while-streaming",
                "An action was triggered before the program finished streaming; it did not run.",
            );
            d.key = Some(key.clone());
            self.add_diagnostic(d);
            return;
        }
        let found = self.with_node(key, |node, form| {
            let label = node.prop("label").and_then(PropValue::to_display_text).unwrap_or_default();
            (label, form.cloned(), bindings::plan_of(node.prop(prop)))
        });
        let Some((label, form, plan)) = found else { return };
        if plan.is_none() && !send_without_plan {
            return;
        }
        if let Some(f) = &form
            && bindings::plan_sends(plan.as_ref())
            && !self.validate_form(f)
        {
            return;
        }
        let form_name = form.as_ref().map(bindings::form_name);
        let message = message.map_or(label, str::to_string);
        let fx = self.adapter.borrow_mut().act(&message, form_name.as_deref(), plan.as_ref());
        // A started mutation turns `loading` without a redraw effect from the runtime.
        if fx.iter().any(|e| matches!(e, RuntimeEffect::Fetch { mutation: true, .. })) {
            self.dirty.set(true);
        }
        self.enqueue(fx);
    }

    fn submit(&self, key: &WidgetKey) {
        let target = self.with_node(key, |_, form| form.and_then(bindings::default_send).map(|n| n.key.clone()));
        if let Some(Some(button)) = target {
            self.activate(&button, "action", None, true);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        for (_, p) in self.pending.get_mut().drain() {
            p.cancelled.set(true);
            if let Some(src) = p.timeout {
                src.remove();
            }
        }
    }
}

enum Input {
    Bound(String),
    Field,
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
