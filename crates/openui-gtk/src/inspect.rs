//! Live introspection of one [`OpenUiView`] for inspector panels, logs and tests.
//!
//! An [`Inspector`] listens to a view's events and, after every render pass, records what the
//! reconciler did to each node: the native widget type, the instance key, the source
//! statement, whether the widget was created, updated in place, reused untouched or replaced,
//! and which props changed. It also keeps running totals, a bounded and redacted log of tool
//! calls, and chunk-to-widgets latency samples. Everything comes from the view itself (its
//! render tree, its mounted widgets and its [`ViewEvent`]s); nothing is estimated.
//!
//! ```no_run
//! use openui_gtk::{Library, OpenUiView, ViewOptions, inspect::Inspector};
//! # gtk::init().unwrap();
//! let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
//! let inspector = Inspector::attach(&view);
//! inspector.mark_input(); // the host is about to push a chunk
//! view.push("root = Card([Text(\"Hi\")])").unwrap();
//! view.flush();
//! for n in inspector.nodes() {
//!     println!("{:indent$}{} {:?} {:?}", "", n.component, n.native_type, n.outcome, indent = n.depth * 2);
//! }
//! ```
//!
//! How outcomes are derived: before a pass the inspector holds a weak reference to each
//! key's widget and the node it rendered. After the pass, a key whose widget is the same
//! object is `Reused` (own props equal, compared like the reconciler does) or `Updated`; a key
//! with a different widget is `Replaced` when it existed before, otherwise `Created`. The
//! totals therefore line up with the view's own [`RenderStats`]: `created + replaced` equals
//! its `created`, and `updated`, `reused`, `replaced` match.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;

use crate::effects::{RenderStats, ToolActivity, ToolKind, ToolPhase, ViewEvent};
use crate::node::{PropValue, RenderNode};
use crate::session::Session;
use crate::view::{OpenUiView, SubscriptionId};

/// How many tool log entries and latency samples are kept.
const MAX_ACTIVITY: usize = 200;
const MAX_SAMPLES: usize = 500;

/// What the last render pass did to a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeOutcome {
    /// A new key: its factory created a widget.
    Created,
    /// The same widget, its own props changed (`update` ran in place).
    Updated,
    /// The same widget, nothing of its own changed.
    Reused,
    /// The key existed but got a new widget (type change or a factory asked to replace).
    Replaced,
}

impl NodeOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeOutcome::Created => "created",
            NodeOutcome::Updated => "updated",
            NodeOutcome::Reused => "reused",
            NodeOutcome::Replaced => "replaced",
        }
    }
}

/// One node of the last rendered tree, in depth-first order.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct NodeRecord {
    /// The [`crate::WidgetKey`] string.
    pub key: String,
    pub depth: usize,
    pub component: String,
    /// The statement the node was written as, when it has one.
    pub statement: Option<String>,
    /// The GType name of the mounted widget (`GtkEntry`, `OpenUiLayout`, ...).
    pub native_type: Option<String>,
    pub outcome: NodeOutcome,
    /// Props whose value differs from the previous pass (child nodes compared by key).
    pub changed_props: Vec<String>,
    /// How many consecutive passes reused this exact widget (0 on the pass it was created).
    pub reuse_streak: u32,
    /// Whether the node is still being streamed (its statement is incomplete).
    pub partial: bool,
}

/// Counts over every pass since the inspector was attached or cleared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Totals {
    pub renders: usize,
    pub created: usize,
    pub updated: usize,
    pub reused: usize,
    pub replaced: usize,
    pub disposed: usize,
    pub tool_calls: usize,
    pub tool_failures: usize,
}

/// A tool log entry with redacted payloads.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ActivityRecord {
    /// Time since the inspector was attached.
    pub at: Duration,
    pub request_id: u64,
    pub tool: String,
    pub kind: Option<ToolKind>,
    pub statement: Option<String>,
    /// `started`, `queued`, `refused`, `succeeded`, `failed` or `ignored`.
    pub phase: &'static str,
    /// The error or ignore code, if any.
    pub code: Option<String>,
    /// Redacted, size-limited JSON of the arguments or the result (see [`redact`]).
    pub payload: String,
    /// Time from `started` to the answer, for answered calls.
    pub duration: Option<Duration>,
}

/// Latency from [`Inspector::mark_input`] to the end of the render pass that showed it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Latency {
    pub samples: usize,
    pub last: Option<Duration>,
    pub p50: Option<Duration>,
    pub p95: Option<Duration>,
    pub max: Option<Duration>,
}

type Changed = Rc<dyn Fn()>;

struct Prev {
    widget: glib::WeakRef<gtk::Widget>,
    node: RenderNode,
    streak: u32,
}

struct State {
    started: Instant,
    prev: HashMap<String, Prev>,
    nodes: Vec<NodeRecord>,
    totals: Totals,
    last_stats: Option<RenderStats>,
    activity: VecDeque<ActivityRecord>,
    call_started: HashMap<u64, Instant>,
    input_at: Option<Instant>,
    samples: VecDeque<Duration>,
}

/// Watches one view; see the module docs. Cloning gives another handle to the same record.
/// Dropping the last handle does not detach it; call [`Inspector::detach`].
#[derive(Clone)]
pub struct Inspector {
    state: Rc<RefCell<State>>,
    session: Weak<Session>,
    subscription: Rc<Cell<Option<SubscriptionId>>>,
    listeners: Rc<RefCell<Vec<Changed>>>,
}

impl std::fmt::Debug for Inspector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inspector").field("totals", &self.totals()).finish()
    }
}

impl Inspector {
    /// Starts watching `view`. The view's current tree (if any) is taken as the baseline.
    pub fn attach(view: &OpenUiView) -> Inspector {
        let session = Rc::downgrade(view.session());
        let state = Rc::new(RefCell::new(State {
            started: Instant::now(),
            prev: HashMap::new(),
            nodes: Vec::new(),
            totals: Totals::default(),
            last_stats: None,
            activity: VecDeque::new(),
            call_started: HashMap::new(),
            input_at: None,
            samples: VecDeque::new(),
        }));
        let inspector = Inspector {
            state,
            session,
            subscription: Rc::new(Cell::new(None)),
            listeners: Rc::new(RefCell::new(Vec::new())),
        };
        inspector.snapshot_baseline();
        let weak_state = Rc::downgrade(&inspector.state);
        let session = inspector.session.clone();
        let listeners = Rc::downgrade(&inspector.listeners);
        let id = view.on_event(move |event| {
            let Some(state) = weak_state.upgrade() else { return };
            match event {
                ViewEvent::Rendered(stats) => {
                    if let Some(s) = session.upgrade() {
                        on_render(&state, &s, *stats);
                    }
                }
                ViewEvent::Tool(activity) => on_tool(&state, activity),
                _ => return,
            }
            if let Some(listeners) = listeners.upgrade() {
                let ls: Vec<Changed> = listeners.borrow().clone();
                for l in ls {
                    l();
                }
            }
        });
        inspector.subscription.set(Some(id));
        inspector
    }

    /// Stops watching. The records stay readable.
    pub fn detach(&self) {
        if let (Some(id), Some(s)) = (self.subscription.take(), self.session.upgrade()) {
            OpenUiView::from_session(s).remove_event_listener(id);
        }
    }

    /// Calls `f` after each render pass and each tool step the inspector recorded (on the
    /// main thread, with no SDK borrow held).
    pub fn connect_changed(&self, f: impl Fn() + 'static) {
        self.listeners.borrow_mut().push(Rc::new(f));
    }

    /// Notes that the host is about to give the view new input (a chunk, a program, a
    /// patch). The next render pass records the latency from now; marks before that pass
    /// keep the earliest time.
    pub fn mark_input(&self) {
        let mut st = self.state.borrow_mut();
        if st.input_at.is_none() {
            st.input_at = Some(Instant::now());
        }
    }

    /// Forgets records, totals, the log and samples (for example when the host resets the
    /// view). The current tree becomes the new baseline.
    pub fn clear(&self) {
        {
            let mut st = self.state.borrow_mut();
            st.prev.clear();
            st.nodes.clear();
            st.totals = Totals::default();
            st.last_stats = None;
            st.activity.clear();
            st.call_started.clear();
            st.input_at = None;
            st.samples.clear();
        }
        self.snapshot_baseline();
    }

    /// The last rendered tree, depth-first, with what the last pass did to each node.
    pub fn nodes(&self) -> Vec<NodeRecord> {
        self.state.borrow().nodes.clone()
    }

    pub fn totals(&self) -> Totals {
        self.state.borrow().totals
    }

    /// The view's own [`RenderStats`] of the last pass.
    pub fn last_render_stats(&self) -> Option<RenderStats> {
        self.state.borrow().last_stats
    }

    /// The tool log, oldest first (at most 200 entries).
    pub fn activity(&self) -> Vec<ActivityRecord> {
        self.state.borrow().activity.iter().cloned().collect()
    }

    pub fn latency(&self) -> Latency {
        let st = self.state.borrow();
        let mut sorted: Vec<Duration> = st.samples.iter().copied().collect();
        sorted.sort();
        let pick = |q: f64| -> Option<Duration> {
            if sorted.is_empty() {
                return None;
            }
            let i = ((sorted.len() as f64 - 1.0) * q).round() as usize;
            sorted.get(i).copied()
        };
        Latency {
            samples: sorted.len(),
            last: st.samples.back().copied(),
            p50: pick(0.5),
            p95: pick(0.95),
            max: sorted.last().copied(),
        }
    }

    /// The node record for `key` from the last pass.
    pub fn node(&self, key: &str) -> Option<NodeRecord> {
        self.state.borrow().nodes.iter().find(|n| n.key == key).cloned()
    }

    fn snapshot_baseline(&self) {
        let Some(session) = self.session.upgrade() else { return };
        let Some(tree) = session.tree() else { return };
        let mut st = self.state.borrow_mut();
        walk(&tree, 0, &mut |node, _| {
            if let Some(w) = session.widget_for(node.key.as_str()) {
                st.prev.insert(node.key.to_string(), Prev { widget: w.downgrade(), node: shallow(node), streak: 0 });
            }
        });
    }
}

fn walk(node: &RenderNode, depth: usize, f: &mut impl FnMut(&RenderNode, usize)) {
    f(node, depth);
    for c in node.children() {
        walk(c.node, depth + 1, f);
    }
}

/// The node with child subtrees cut to their key (what "own props" compares).
fn shallow(node: &RenderNode) -> RenderNode {
    fn cut(v: &PropValue) -> PropValue {
        match v {
            PropValue::Node(n) => PropValue::Node(Box::new(RenderNode {
                key: n.key.clone(),
                component: n.component.clone(),
                statement: n.statement.clone(),
                props: Default::default(),
                partial: false,
            })),
            PropValue::List(items) => PropValue::List(items.iter().map(cut).collect()),
            PropValue::Map(m) => PropValue::Map(m.iter().map(|(k, v)| (k.clone(), cut(v))).collect()),
            other => other.clone(),
        }
    }
    RenderNode {
        key: node.key.clone(),
        component: node.component.clone(),
        statement: node.statement.clone(),
        props: node.props.iter().map(|(k, v)| (k.clone(), cut(v))).collect(),
        partial: node.partial,
    }
}

fn prop_eq(a: &PropValue, b: &PropValue) -> bool {
    match (a, b) {
        (PropValue::Node(x), PropValue::Node(y)) => x.key == y.key && x.component == y.component,
        (PropValue::List(x), PropValue::List(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| prop_eq(a, b)),
        (PropValue::Map(x), PropValue::Map(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|((ka, a), (kb, b))| ka == kb && prop_eq(a, b))
        }
        _ => a == b,
    }
}

fn changed_props(old: &RenderNode, new: &RenderNode) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (k, v) in &new.props {
        match old.props.get(k) {
            Some(o) if prop_eq(o, v) => {}
            _ => out.push(k.clone()),
        }
    }
    for k in old.props.keys() {
        if !new.props.contains_key(k) {
            out.push(k.clone());
        }
    }
    if old.partial != new.partial && out.is_empty() {
        out.push("(partial)".into());
    }
    out
}

fn on_render(state: &Rc<RefCell<State>>, session: &Rc<Session>, stats: RenderStats) {
    let tree = session.tree();
    let mut st = state.borrow_mut();
    let mut next: HashMap<String, Prev> = HashMap::new();
    let mut nodes = Vec::new();
    let mut totals = st.totals;
    if let Some(tree) = tree.as_ref() {
        walk(tree, 0, &mut |node, depth| {
            let key = node.key.to_string();
            let widget = session.widget_for(&key);
            let own = shallow(node);
            let prev = st.prev.get(&key);
            let same_widget = match (prev.and_then(|p| p.widget.upgrade()), widget.as_ref()) {
                (Some(a), Some(b)) => a == *b,
                _ => false,
            };
            let (outcome, changed, streak) = match prev {
                Some(p) if same_widget => {
                    if p.node.same_own_props(&own) {
                        (NodeOutcome::Reused, Vec::new(), p.streak + 1)
                    } else {
                        (NodeOutcome::Updated, changed_props(&p.node, &own), p.streak + 1)
                    }
                }
                Some(p) => (NodeOutcome::Replaced, changed_props(&p.node, &own), 0),
                None => (NodeOutcome::Created, own.props.keys().cloned().collect(), 0),
            };
            match outcome {
                NodeOutcome::Created => totals.created += 1,
                NodeOutcome::Updated => totals.updated += 1,
                NodeOutcome::Reused => totals.reused += 1,
                NodeOutcome::Replaced => totals.replaced += 1,
            }
            nodes.push(NodeRecord {
                key: key.clone(),
                depth,
                component: node.component.clone(),
                statement: node.statement.clone(),
                native_type: widget.as_ref().map(|w| w.type_().name().to_string()),
                outcome,
                changed_props: changed,
                reuse_streak: streak,
                partial: node.partial,
            });
            if let Some(w) = widget {
                next.insert(key, Prev { widget: w.downgrade(), node: own, streak });
            }
        });
    }
    totals.disposed += st.prev.keys().filter(|k| !next.contains_key(*k)).count();
    totals.renders += 1;
    st.totals = totals;
    st.prev = next;
    st.nodes = nodes;
    st.last_stats = Some(stats);
    if let Some(t0) = st.input_at.take() {
        st.samples.push_back(t0.elapsed());
        if st.samples.len() > MAX_SAMPLES {
            st.samples.pop_front();
        }
    }
}

fn on_tool(state: &Rc<RefCell<State>>, a: &ToolActivity) {
    let mut st = state.borrow_mut();
    let now = Instant::now();
    let (phase, code, payload) = match &a.phase {
        ToolPhase::Started { args } => {
            st.call_started.insert(a.request_id, now);
            st.totals.tool_calls += 1;
            ("started", None, redact(args))
        }
        ToolPhase::Queued { args } => ("queued", None, redact(args)),
        ToolPhase::Refused { code, message } => {
            st.totals.tool_failures += 1;
            ("refused", Some(code.clone()), redact_text(message))
        }
        ToolPhase::Succeeded { result } => ("succeeded", None, redact(result)),
        ToolPhase::Failed { code, message } => {
            st.totals.tool_failures += 1;
            ("failed", Some(code.clone()), redact_text(message))
        }
        ToolPhase::Ignored { code } => ("ignored", Some(code.clone()), String::new()),
        #[allow(unreachable_patterns)]
        _ => ("other", None, String::new()),
    };
    let duration = match phase {
        "succeeded" | "failed" | "ignored" => st.call_started.remove(&a.request_id).map(|t| now - t),
        _ => None,
    };
    let at = now - st.started;
    st.activity.push_back(ActivityRecord {
        at,
        request_id: a.request_id,
        tool: a.tool.clone(),
        kind: a.kind,
        statement: a.statement.clone(),
        phase,
        code,
        payload,
        duration,
    });
    if st.activity.len() > MAX_ACTIVITY {
        st.activity.pop_front();
    }
}

/// Whether an object key names a secret (`password`, `token`, `api_key`, `secret`,
/// `authorization`, `cookie`, `credential`, `session`).
pub fn is_secret_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    ["pass", "secret", "token", "apikey", "api_key", "api-key", "authorization", "cookie", "credential", "session"]
        .iter()
        .any(|s| k.contains(s))
}

/// JSON for logs and inspectors: values under secret-looking keys become `"[redacted]"`,
/// strings that look like bearer tokens or API keys are masked, long strings are cut to 120
/// characters, arrays show at most 8 items plus a count, and the whole text is cut to 600
/// characters.
pub fn redact(value: &serde_json::Value) -> String {
    let v = redact_value(value, 0);
    let text = v.to_string();
    // M5: also credential shapes inside values and host-registered secrets (`register_secret`).
    cut(&crate::redact::redact_secrets(&text), 600)
}

/// [`redact`] for free text (error messages): token-like words are masked.
pub fn redact_text(text: &str) -> String {
    let words: Vec<String> = text.split(' ').map(mask_token).collect();
    cut(&crate::redact::redact_secrets(&words.join(" ")), 600)
}

fn mask_token(w: &str) -> String {
    let looks_secret = (w.starts_with("sk-") && w.len() > 12)
        || (w.len() >= 32 && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    if looks_secret { "[redacted]".to_string() } else { w.to_string() }
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

fn redact_value(v: &serde_json::Value, depth: usize) -> serde_json::Value {
    use serde_json::Value as J;
    if depth > 6 {
        return J::String("…".into());
    }
    match v {
        J::Object(m) => J::Object(
            m.iter()
                .map(|(k, v)| {
                    let v = if is_secret_key(k) { J::String("[redacted]".into()) } else { redact_value(v, depth + 1) };
                    (k.clone(), v)
                })
                .collect(),
        ),
        J::Array(a) => {
            let mut out: Vec<J> = a.iter().take(8).map(|v| redact_value(v, depth + 1)).collect();
            if a.len() > 8 {
                out.push(J::String(format!("… {} more", a.len() - 8)));
            }
            J::Array(out)
        }
        J::String(s) => J::String(cut(&s.split(' ').map(mask_token).collect::<Vec<_>>().join(" "), 120)),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redaction_masks_secrets_and_limits_size() {
        let v = json!({
            "api_key": "abc", "Authorization": "Bearer x", "nested": {"password": 1},
            "note": "token sk-1234567890abcdef here",
            "rows": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
            "long": "x".repeat(300)
        });
        let r = redact(&v);
        assert!(!r.contains("abc") && !r.contains("Bearer") && !r.contains("sk-1234567890abcdef"));
        assert!(r.contains("[redacted]") && r.contains("… 2 more"));
        assert!(r.chars().count() <= 601);
        assert_eq!(redact_text("failed for sk-abcdefghijklmnop now"), "failed for [redacted] now");
    }
}
