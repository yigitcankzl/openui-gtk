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

// M5 hardening (confirmation, view-wide tool limit, source scan); hooks marked `M5 hook`.
pub(crate) mod policy;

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
    /// Native motion of this view (`motion.rs`).
    pub(crate) animator: Rc<crate::motion::Animator>,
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
    /// The one scheduled flush (at most one at a time), see [`Session::schedule`].
    scheduled: RefCell<Option<Scheduled>>,
    /// Monotonic time (µs) the last render ended, and what the last flush cost.
    last_apply_end: Cell<i64>,
    last_cost: Cell<i64>,
    /// Runtime time (µs) spent parsing since the last render (reported in `RenderStats`).
    parse_us: Cell<u64>,
    /// Query refresh wake-ups waiting on the main context, by local id.
    wakes: RefCell<HashMap<u64, glib::SourceId>>,
    next_wake: Cell<u64>,
    dirty: Cell<bool>,
    pub(crate) cancelled: Cell<bool>,
    /// Bytes of a character split across `push_bytes` calls.
    pub(crate) decoder: RefCell<crate::decoder::Utf8Decoder>,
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
    /// M5 hook: confirmation, source scan (`policy.rs`).
    pub(crate) guard: policy::Guard,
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
        let animator = crate::motion::Animator::new(container.upcast_ref(), options.motion);
        crate::instrumentation::session(1);
        let registry = Registry::for_library(adapter.library());
        Rc::new_cyclic(|weak| Session {
            adapter: RefCell::new(adapter),
            registry: RefCell::new(registry),
            tools: RefCell::new(HashMap::new()),
            listeners: RefCell::new(Vec::new()),
            next_listener: Cell::new(1),
            reconciler: RefCell::new(Reconciler::new(options.rebuild_all)),
            animator,
            tree: RefCell::new(None),
            container,
            theme: Cell::new(Theme::System),
            options,
            generation: Cell::new(0),
            applying: Cell::new(false),
            flushing: Cell::new(false),
            scheduled: RefCell::new(None),
            last_apply_end: Cell::new(0),
            last_cost: Cell::new(0),
            parse_us: Cell::new(0),
            wakes: RefCell::new(HashMap::new()),
            next_wake: Cell::new(1),
            dirty: Cell::new(false),
            cancelled: Cell::new(false),
            decoder: RefCell::new(crate::decoder::Utf8Decoder::new()),
            effects: RefCell::new(VecDeque::new()),
            replies: RefCell::new(VecDeque::new()),
            pending: RefCell::new(HashMap::new()),
            waiting: RefCell::new(HashMap::new()),
            abandoned: RefCell::new(HashSet::new()),
            form_errors: RefCell::new(HashMap::new()),
            render_diagnostics: RefCell::new(Vec::new()),
            extra_diagnostics: RefCell::new(Vec::new()),
            guard: policy::Guard::default(),
            weak_self: weak.clone(),
        })
    }

    pub(crate) fn enqueue(&self, effects: Vec<RuntimeEffect>) {
        self.effects.borrow_mut().extend(effects);
        self.schedule_flush();
    }

    /// Something other than streamed text changed (input, a tool reply, finish, a new
    /// program): flush on the next main-loop idle.
    fn schedule_flush(&self) {
        self.schedule(false);
    }

    pub(crate) fn schedule_now(&self) {
        self.schedule(false);
    }

    /// Streamed text arrived: render at the frame cadence (see [`Session::schedule`]). When
    /// more text than `max_unparsed_bytes` waits, it is parsed now (backpressure on the
    /// producer); text is never dropped.
    pub(crate) fn stream_pushed(&self) {
        let backlog = self.adapter.borrow().unparsed_bytes();
        if backlog > self.options.max_unparsed_bytes {
            self.sync_source();
        }
        self.schedule(true);
    }

    /// The minimum time between two stream renders: one frame, or as long as the last
    /// flush took when that was longer (the main thread is then at most half busy with
    /// streaming, so input and painting keep running).
    fn frame_interval_us(&self) -> i64 {
        let frame = self.options.frame_interval.as_micros() as i64;
        if frame == 0 { 0 } else { frame.max(self.last_cost.get()) }
    }

    /// Schedules the one coalesced flush. A paced (stream) flush is due one frame interval
    /// after the last render ended: when that time has passed it runs at the next idle,
    /// otherwise on the widget's frame clock (when the view is mapped) or a GLib timeout.
    /// An earlier due time replaces a later one; a later one never delays an earlier one.
    fn schedule(&self, paced: bool) {
        let now = glib::monotonic_time();
        let due = if paced { (self.last_apply_end.get() + self.frame_interval_us()).max(now) } else { now };
        if let Some(cur) = self.scheduled.borrow().as_ref()
            && cur.due <= due
        {
            return;
        }
        self.cancel_scheduled();
        let weak = self.weak_self.clone();
        let mut slot = Scheduled { due, source: None, tick: None };
        if due <= now {
            slot.source = Some(glib::idle_add_local_once(move || {
                if let Some(s) = weak.upgrade() {
                    s.run_scheduled(Via::Source);
                }
            }));
        } else {
            let delay = std::time::Duration::from_micros((due - now) as u64);
            if self.container.is_mapped() && self.container.frame_clock().is_some() {
                let w = weak.clone();
                slot.tick = Some(self.container.add_tick_callback(move |_, clock| match w.upgrade() {
                    Some(s) if clock.frame_time() >= due => {
                        s.run_scheduled(Via::Tick);
                        glib::ControlFlow::Break
                    }
                    Some(_) => glib::ControlFlow::Continue,
                    None => glib::ControlFlow::Break,
                }));
                // Backstop: a frame clock stops while the window is hidden.
                let backstop = delay + std::time::Duration::from_millis(BACKSTOP_MS);
                slot.source = Some(glib::timeout_add_local_once(backstop, move || {
                    if let Some(s) = weak.upgrade() {
                        s.run_scheduled(Via::Source);
                    }
                }));
            } else {
                slot.source = Some(glib::timeout_add_local_once(delay, move || {
                    if let Some(s) = weak.upgrade() {
                        s.run_scheduled(Via::Source);
                    }
                }));
            }
        }
        *self.scheduled.borrow_mut() = Some(slot);
        crate::instrumentation::scheduled_render(1);
    }

    /// The scheduled flush fired (from `via`, which GLib removes itself).
    fn run_scheduled(&self, via: Via) {
        if let Some(slot) = self.scheduled.borrow_mut().take() {
            crate::instrumentation::scheduled_render(-1);
            match via {
                Via::Source => {
                    if let Some(t) = slot.tick {
                        t.remove();
                    }
                }
                Via::Tick => {
                    if let Some(src) = slot.source {
                        src.remove();
                    }
                }
            }
        }
        self.flush();
    }

    /// Drops the scheduled flush, if any.
    fn cancel_scheduled(&self) {
        let slot = self.scheduled.borrow_mut().take();
        if let Some(slot) = slot {
            crate::instrumentation::scheduled_render(-1);
            if let Some(src) = slot.source {
                src.remove();
            }
            if let Some(t) = slot.tick {
                t.remove();
            }
        }
    }

    /// Whether a flush is scheduled.
    pub(crate) fn render_scheduled(&self) -> bool {
        self.scheduled.borrow().is_some()
    }

    /// Parses streamed text received since the last parse (one vendored `Stream::push` for
    /// all of it) and queues the runtime's effects. Called once per flush and before anything
    /// reads the program, so laziness is never observable.
    pub(crate) fn sync_source(&self) {
        if self.adapter.borrow().unparsed_bytes() == 0 {
            return;
        }
        let t = std::time::Instant::now();
        let fx = self.adapter.borrow_mut().sync();
        self.parse_us.set(self.parse_us.get() + t.elapsed().as_micros() as u64);
        self.dirty.set(true);
        self.effects.borrow_mut().extend(fx);
    }

    /// Runs `f` (a runtime call that finalizes or replaces the program) and counts its time
    /// as parse time of the next render.
    pub(crate) fn timed_runtime<R>(&self, f: impl FnOnce(&mut Adapter) -> R) -> R {
        let t = std::time::Instant::now();
        let out = f(&mut self.adapter.borrow_mut());
        self.parse_us.set(self.parse_us.get() + t.elapsed().as_micros() as u64);
        out
    }

    /// Cancels every pending query wake-up (reset, drop).
    fn cancel_wakes(&self) {
        let wakes: Vec<glib::SourceId> = self.wakes.borrow_mut().drain().map(|(_, s)| s).collect();
        for src in wakes {
            src.remove();
            crate::instrumentation::wake_timer(-1);
        }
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
        // M5 hook: diagnostics may reach logs and recordings; never with a secret in them.
        out.into_iter().map(crate::redact::redact_diagnostic).collect()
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
        self.pending.borrow().len()
            + self.waiting.borrow().values().map(VecDeque::len).sum::<usize>()
            + self.guard.awaiting()
    }

    pub(crate) fn query_status(&self, statement: &str) -> Option<QueryStatus> {
        self.sync_source();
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
        let started = glib::monotonic_time();
        self.cancel_scheduled();
        self.sync_source();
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
            let end = glib::monotonic_time();
            self.last_apply_end.set(end);
            self.last_cost.set(end - started);
        }
        self.flushing.set(false);
    }

    fn handle_effect(&self, effect: RuntimeEffect) {
        match effect {
            RuntimeEffect::Redraw => self.dirty.set(true),
            // M5 hook: `@OpenUrl` reaches the host only with an absolute http(s) URL.
            RuntimeEffect::Event(ev) if !self.url_allowed(&ev) => {}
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
                let id = self.next_wake.get();
                self.next_wake.set(id + 1);
                let src = glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
                    let Some(s) = weak.upgrade() else { return };
                    if s.wakes.borrow_mut().remove(&id).is_some() {
                        crate::instrumentation::wake_timer(-1);
                    }
                    if s.generation.get() == generation {
                        let fx = s.adapter.borrow_mut().tick(now_ms());
                        s.enqueue(fx);
                    }
                });
                self.wakes.borrow_mut().insert(id, src);
                crate::instrumentation::wake_timer(1);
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
        // M5 hook: destructive tools need the user's approval; tool and view-wide limits.
        if tool.options.destructive {
            self.request_confirmation(call);
            return;
        }
        self.admit(call, &tool);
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
        // M5 hook: a freed slot may go to another tool under the view-wide limit.
        self.start_waiting(tool);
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
        self.guard.cancel_all();
    }

    fn render(&self) {
        let t0 = std::time::Instant::now();
        let (mut tree, mut diags) = render_tree_for(&self.adapter.borrow(), &self.form_errors.borrow());
        // M5 hook: depth, node and list limits, before any widget is built.
        if let Some(t) = tree.as_mut() {
            diags.extend(crate::limits::prune(t, &self.options.limits));
        }
        let t1 = std::time::Instant::now();
        self.applying.set(true);
        let (mut stats, renderer_diags) = {
            let registry = self.registry.borrow();
            let weak = self.weak_self.clone();
            let handle_for = move |k: &WidgetKey| NodeHandle { session: weak.clone(), key: k.clone() };
            let env = Env {
                registry: &registry,
                theme: self.theme.get(),
                handle_for: &handle_for,
                animator: Some(&self.animator),
            };
            let mut rec = self.reconciler.borrow_mut();
            let prev = self.tree.borrow();
            let out = rec.render(tree.as_ref(), prev.as_ref(), &env);
            drop(prev);
            self.place_root(rec.root_widget());
            // Motion: only sets opacity/transforms; never parses or renders again.
            self.animator.enter(&rec.take_entered());
            out
        };
        self.applying.set(false);
        stats.parse_us = self.parse_us.replace(0);
        stats.build_us = (t1 - t0).as_micros() as u64;
        stats.apply_us = t1.elapsed().as_micros() as u64;
        stats.sequence = self.adapter.borrow().parsed_sequence();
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
        *self.decoder.borrow_mut() = crate::decoder::Utf8Decoder::new();
        self.cancel_scheduled();
        self.cancel_wakes();
        self.parse_us.set(0);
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
            self.animator.finish_all();
            let env = Env {
                registry: &registry,
                theme: self.theme.get(),
                handle_for: &handle_for,
                animator: Some(&self.animator),
            };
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
        // The runtime must know every statement received before the input lands.
        self.sync_source();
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
        self.cancel_scheduled();
        self.cancel_wakes();
        self.animator.finish_all();
        crate::instrumentation::session(-1);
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

/// A safety timeout for a frame-clock flush: a hidden window's frame clock stops.
const BACKSTOP_MS: u64 = 250;

/// Which source ran a scheduled flush (GLib removes that one itself).
#[derive(Clone, Copy)]
enum Via {
    Source,
    Tick,
}

/// The one scheduled flush: its due time (monotonic µs) and the sources that may run it.
struct Scheduled {
    due: i64,
    source: Option<glib::SourceId>,
    tick: Option<gtk::TickCallbackId>,
}

/// The tree the reconciler renders: the runtime's evaluated tree, annotated with bindings,
/// form values and errors (`bindings::annotate`), with unique keys. No GTK; the stream fuzz
/// test drives it directly.
pub(crate) fn render_tree_for(
    adapter: &Adapter,
    form_errors: &HashMap<(String, String), String>,
) -> (Option<RenderNode>, Vec<Diagnostic>) {
    let (mut tree, mut diags) = adapter.tree();
    if let Some(t) = tree.as_mut() {
        let field = |form: Option<&str>, name: &str| adapter.field_value(form, name);
        let a = Annotation {
            lib: &adapter.library().inner,
            field: &field,
            errors: form_errors,
            streaming: adapter.phase() == Phase::Streaming,
        };
        bindings::annotate(t, None, &a);
        if adapter.library().is_openui_default() {
            crate::widgets::openui_default::normalize(t);
        }
        dedupe_keys(t, &mut diags);
    }
    (tree, diags)
}

/// Gives every node a unique key. Statement and positional keys can only collide through map
/// keys written by the model (`{"0.1": X, "0": {"1": Y}}` gives two `.0.1` paths); the later
/// node gets `~n` appended and a `renderer-key-collision` warning names it.
pub(crate) fn dedupe_keys(root: &mut RenderNode, diags: &mut Vec<Diagnostic>) {
    fn walk(node: &mut RenderNode, seen: &mut HashSet<WidgetKey>, diags: &mut Vec<Diagnostic>) {
        if !seen.insert(node.key.clone()) {
            let mut n = 1;
            let fresh = loop {
                let k = WidgetKey::new(format!("{}~{n}", node.key.as_str()));
                if !seen.contains(&k) {
                    break k;
                }
                n += 1;
            };
            let mut d = Diagnostic::renderer(
                "renderer-key-collision",
                format!("Two nodes had the key `{}`; the later one is keyed `{}`.", node.key, fresh),
            );
            d.severity = Severity::Warning;
            d.component = Some(node.component.clone());
            d.statement = node.statement.clone();
            d.key = Some(fresh.clone());
            diags.push(d);
            node.key = fresh.clone();
            seen.insert(fresh);
        }
        fn children(v: &mut PropValue, seen: &mut HashSet<WidgetKey>, diags: &mut Vec<Diagnostic>) {
            match v {
                PropValue::Node(n) => walk(n, seen, diags),
                PropValue::List(items) => items.iter_mut().for_each(|i| children(i, seen, diags)),
                PropValue::Map(m) => m.values_mut().for_each(|i| children(i, seen, diags)),
                _ => {}
            }
        }
        for v in node.props.values_mut() {
            children(v, seen, diags);
        }
    }
    let mut seen = HashSet::new();
    walk(root, &mut seen, diags);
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
