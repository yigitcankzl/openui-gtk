//! Bridge to the pinned OpenUI Lang runtime (vendored `openui-lang`, see `UPSTREAM.md`).
//!
//! Owns one view's stream, runtime and program text, and turns the runtime's evaluated tree
//! into the SDK's keyed [`RenderNode`] tree. No GTK types live here, so everything in this
//! module is testable without a display.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;
use openui_lang::runtime::{Effect, Runtime, ToolError};
use openui_lang::{Element, Stream, Value};

use crate::diagnostics::Diagnostic;
use crate::library::{FunctionImpl, Library};
use crate::node::{ActionPlan, PropValue, RenderNode, WidgetKey};

pub(crate) use openui_lang::runtime::{Effect as RuntimeEffect, Event as RuntimeEvent};

/// Builds the runtime's function table from the library's implementations.
pub(crate) fn function_table(functions: Arc<HashMap<String, FunctionImpl>>) -> openui_lang::runtime::Functions {
    Arc::new(move |name: &str, args: &openui_lang::Map| match functions.get(name) {
        Some(f) => {
            let json: serde_json::Map<String, serde_json::Value> =
                args.iter().map(|(k, v)| (k.clone(), crate::functions::value_to_json(v))).collect();
            // Non-finite numbers from the built-in functions come back as numbers.
            f(&json).map(|v| crate::functions::json_to_value(&v))
        }
        None => Err(format!("no implementation of @{name}")),
    })
}

/// Where the program text came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Nothing pushed yet.
    Empty,
    /// Chunks are arriving.
    Streaming,
    /// The stream ended, or a whole program was set.
    Complete,
}

/// One view's language state.
///
/// Streamed text is parsed lazily: [`Adapter::push`] only appends, and [`Adapter::sync`]
/// hands everything received since the last sync to the vendored `Stream` in one call. The
/// session syncs once per scheduled frame (and before anything reads the program), so a
/// burst of chunks costs one parse instead of one per chunk. Measured in M4: the vendored
/// `Stream::push` re-builds the whole program per call (`docs/BENCH.md`, D-012).
pub(crate) struct Adapter {
    lib: Library,
    stream: Stream,
    runtime: Runtime,
    phase: Phase,
    /// All program text received (parsed or not).
    text: String,
    /// How much of `text` the stream has seen.
    parsed_len: usize,
    /// Chunks received so far in this stream (the stream sequence number).
    chunks: u64,
    /// The sequence number the runtime's program reflects.
    parsed_seq: u64,
    /// Parse a stream that has not ended with the library's `pending` element set (patch
    /// 0004), so references that have not arrived keep a placeholder in their list. On by
    /// default (0.2.0), like `ViewOptions::placeholders`.
    placeholders: bool,
}

impl Adapter {
    pub(crate) fn new(lib: Library) -> Self {
        let runtime = Self::new_runtime(&lib);
        Self {
            lib,
            stream: Stream::new(),
            runtime,
            phase: Phase::Empty,
            text: String::new(),
            parsed_len: 0,
            chunks: 0,
            parsed_seq: 0,
            placeholders: true,
        }
    }

    pub(crate) fn set_placeholders(&mut self, on: bool) {
        self.placeholders = on;
    }

    fn new_runtime(lib: &Library) -> Runtime {
        let mut runtime = Runtime::new(lib.inner.clone());
        runtime.set_functions(lib.function_table());
        runtime
    }

    pub(crate) fn library(&self) -> &Library {
        &self.lib
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    /// All program text received so far (including text not parsed yet).
    pub(crate) fn source(&self) -> &str {
        &self.text
    }

    /// Bytes received and not parsed yet.
    pub(crate) fn unparsed_bytes(&self) -> usize {
        self.text.len() - self.parsed_len
    }

    /// Chunks received in this stream (monotonic until `reset`/`set_program`).
    pub(crate) fn sequence(&self) -> u64 {
        self.chunks
    }

    /// The stream sequence number the parsed program reflects.
    pub(crate) fn parsed_sequence(&self) -> u64 {
        self.parsed_seq
    }

    /// Appends a chunk of a streaming reply. Nothing is parsed until [`Adapter::sync`].
    pub(crate) fn push(&mut self, chunk: &str) {
        self.phase = Phase::Streaming;
        self.text.push_str(chunk);
        self.chunks += 1;
    }

    /// Parses the text received since the last sync (one `Stream::push` for all of it) and
    /// updates the runtime. Returns no effects when there was nothing new.
    pub(crate) fn sync(&mut self) -> Vec<Effect> {
        if self.parsed_len == self.text.len() {
            self.parsed_seq = self.chunks;
            return Vec::new();
        }
        let lib = if self.placeholders { &self.lib.streaming_inner } else { &self.lib.inner };
        let parsed = self.stream.push(&self.text[self.parsed_len..], false, lib);
        self.parsed_len = self.text.len();
        self.parsed_seq = self.chunks;
        self.runtime.set_program(parsed, true)
    }

    /// Ends the stream: the final parse, then queries may run.
    ///
    /// Incremental finalize: when everything was parsed already and the text does not end
    /// in a `$name` (the only thing the vendored `Stream` parses differently once the stream
    /// is complete, see `trailing_state` in `crates/openui-gtk-lang/src/stream.rs`), the final
    /// parse would equal the last one, so the runtime keeps its program and only learns that
    /// the stream ended. This avoids a second whole-program build on `finish` (measured in
    /// M4: it was the largest single main-thread stall of the 2,000-statement stress case).
    pub(crate) fn finish(&mut self) -> Vec<Effect> {
        // A streaming parse that left placeholders must be redone without them.
        let placeholders_left = self.placeholders && !self.runtime.parsed().unresolved.is_empty();
        if self.parsed_len == self.text.len()
            && self.chunks > 0
            && !ends_with_state_ref(&self.text)
            && !placeholders_left
        {
            self.parsed_seq = self.chunks;
            self.phase = Phase::Complete;
            return self.runtime.stream_ended();
        }
        let parsed = self.stream.push(&self.text[self.parsed_len..], true, &self.lib.inner);
        self.parsed_len = self.text.len();
        self.parsed_seq = self.chunks;
        self.phase = Phase::Complete;
        let mut fx = self.runtime.set_program(parsed, true);
        fx.extend(self.runtime.stream_ended());
        fx
    }

    /// Replaces the program with a complete text. State the user changed is kept.
    pub(crate) fn set_program(&mut self, text: &str) -> Vec<Effect> {
        self.stream = Stream::new();
        let parsed = self.stream.push(text, true, &self.lib.inner);
        self.text = text.to_string();
        self.parsed_len = text.len();
        self.chunks = 0;
        self.parsed_seq = 0;
        self.phase = Phase::Complete;
        self.runtime.set_program(parsed, false)
    }

    /// Merges an edit (changed statements only, spec section 7) into the current program.
    pub(crate) fn apply_patch(&mut self, patch: &str) -> Vec<Effect> {
        let merged = openui_lang::merge::merge(&self.text, patch);
        self.set_program(&merged)
    }

    /// Drops program, state and in-flight requests.
    pub(crate) fn reset(&mut self) {
        self.stream = Stream::new();
        self.runtime = Self::new_runtime(&self.lib);
        self.phase = Phase::Empty;
        self.text.clear();
        self.parsed_len = 0;
        self.chunks = 0;
        self.parsed_seq = 0;
    }

    pub(crate) fn write(&mut self, target: &str, value: serde_json::Value) -> Vec<Effect> {
        self.runtime.write(target, Value::from_json(&value))
    }

    pub(crate) fn set_field(
        &mut self,
        form: Option<&str>,
        component_type: &str,
        name: &str,
        value: serde_json::Value,
    ) -> Vec<Effect> {
        self.runtime.set_field(form, component_type, name, Value::from_json(&value))
    }

    pub(crate) fn act(&mut self, label: &str, form: Option<&str>, plan: Option<&ActionPlan>) -> Vec<Effect> {
        self.runtime.act(label, form, plan.map(|p| p.0.as_ref()))
    }

    pub(crate) fn deliver(
        &mut self,
        id: u64,
        result: Result<serde_json::Value, ToolFailure>,
        now_ms: u64,
    ) -> Vec<Effect> {
        let result = match result {
            Ok(v) => Ok(Value::from_json(&v)),
            Err(ToolFailure::NotFound { registered }) => Err(ToolError::NotFound { tools: registered }),
            Err(ToolFailure::Failed(m)) => Err(ToolError::Failed(m)),
        };
        self.runtime.deliver(id, result, now_ms)
    }

    /// Time passed: due query refreshes fetch again.
    pub(crate) fn tick(&mut self, now_ms: u64) -> Vec<Effect> {
        self.runtime.tick(now_ms)
    }

    /// Fetches every query again (a host refresh); failed ones retry.
    pub(crate) fn refresh(&mut self) -> Vec<Effect> {
        if self.phase == Phase::Streaming {
            return Vec::new();
        }
        self.runtime.refresh()
    }

    /// A form field's stored value (`{value, componentType}` unwrapped); null when unset.
    pub(crate) fn field_value(&self, form: Option<&str>, name: &str) -> serde_json::Value {
        self.runtime.field(form, name).to_json()
    }

    /// A query's fetch state: (fetching, error message, has a live or saved result).
    pub(crate) fn query_status(&self, statement: &str) -> Option<(bool, Option<String>, bool)> {
        if !self.runtime.parsed().queries.iter().any(|q| q.id == statement) {
            return None;
        }
        let (loading, failed) = self.runtime.query_status(statement);
        let error = failed
            .then(|| {
                self.runtime
                    .problems()
                    .into_iter()
                    .find(|p| p.statement_id.as_deref() == Some(statement) && p.code.starts_with("tool-"))
                    .map(|p| p.message)
            })
            .flatten();
        Some((loading, error, self.runtime.read_at(statement).is_some()))
    }

    pub(crate) fn state_snapshot(&self) -> serde_json::Map<String, serde_json::Value> {
        self.runtime.store().snapshot().iter().map(|(k, v)| (k.clone(), v.to_json())).collect()
    }

    /// The evaluated, keyed tree and every current problem.
    /// M5: the evaluation step budget ([`crate::Limits::max_eval_steps`]); `reset` makes a new
    /// runtime, so the view sets it again.
    pub(crate) fn set_max_eval_steps(&mut self, steps: usize) {
        self.runtime.set_max_steps(steps);
    }

    pub(crate) fn tree(&self) -> (Option<RenderNode>, Vec<Diagnostic>) {
        let (root, _) = self.runtime.tree();
        let problems = self.runtime.problems();
        let node = root.map(|el| {
            let key = WidgetKey::new(match &el.statement {
                Some(s) => format!("@{s}"),
                None => "root".to_string(),
            });
            convert_element(&el, key, &self.runtime)
        });
        (node, problems.iter().map(Diagnostic::from_problem).collect())
    }
}

/// `/\$\w+$/`: the text ends in a `$name` that may still be growing (mirrors the vendored
/// stream's `trailing_state`).
fn ends_with_state_ref(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = b.len();
    while i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_') {
        i -= 1;
    }
    i > 0 && i < b.len() && b[i - 1] == b'$'
}

/// Why a tool call failed, as the host reports it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ToolFailure {
    NotFound { registered: Vec<String> },
    Failed(String),
}

fn convert_element(el: &Element, key: WidgetKey, rt: &Runtime) -> RenderNode {
    let mut occurrences: HashMap<(String, String), usize> = HashMap::new();
    let mut props = IndexMap::new();
    for (name, v) in &el.props {
        if v.is_null() {
            continue;
        }
        let pv = convert_value(v, &key, name, name, &mut occurrences, rt);
        props.insert(name.clone(), pv);
    }
    RenderNode { key, component: el.name.clone(), statement: el.statement.clone(), props, partial: el.partial }
}

/// `prop` is the top-level prop name; `path` the positional path inside it.
fn convert_value(
    v: &Value,
    parent: &WidgetKey,
    prop: &str,
    path: &str,
    occurrences: &mut HashMap<(String, String), usize>,
    rt: &Runtime,
) -> PropValue {
    match v {
        Value::Null | Value::Expr(_) => PropValue::Null,
        Value::Bool(b) => PropValue::Bool(*b),
        Value::Num(n) => PropValue::Number(*n),
        Value::Str(s) => PropValue::String(s.clone()),
        Value::List(items) => PropValue::List(
            items
                .iter()
                .enumerate()
                .map(|(i, item)| convert_value(item, parent, prop, &format!("{path}.{i}"), occurrences, rt))
                .collect(),
        ),
        Value::Map(m) => PropValue::Map(
            m.iter()
                .map(|(k, item)| {
                    (k.clone(), convert_value(item, parent, prop, &format!("{path}.{k}"), occurrences, rt))
                })
                .collect(),
        ),
        Value::Element(el) => {
            let segment = match &el.statement {
                Some(stmt) => {
                    let n = occurrences.entry((prop.to_string(), stmt.clone())).or_insert(0);
                    let seg = if *n == 0 { format!("{prop}/@{stmt}") } else { format!("{prop}/@{stmt}#{n}") };
                    *n += 1;
                    seg
                }
                None => path.to_string(),
            };
            PropValue::Node(Box::new(convert_element(el, parent.child(&segment), rt)))
        }
        Value::Plan(p) => PropValue::Action(ActionPlan(Rc::new(p.clone()))),
        Value::Bind(target) => PropValue::Binding {
            target: target.clone(),
            value: rt.store().get(target).map_or(serde_json::Value::Null, Value::to_json),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib() -> Library {
        Library::intelligent_ui()
    }

    #[test]
    fn statement_identity_survives_evaluation() {
        let mut a = Adapter::new(lib());
        a.set_program("root = Card([title, field])\ntitle = Text(\"Hi\")\nfield = Input($q)\n$q = \"\"");
        let (tree, _) = a.tree();
        let tree = tree.expect("tree");
        assert_eq!(tree.key.as_str(), "@root");
        let keys: Vec<_> = tree.children().iter().map(|c| c.node.key.as_str().to_string()).collect();
        assert_eq!(keys, ["@root/children/@title", "@root/children/@field"]);
    }

    #[test]
    fn sibling_insertion_keeps_statement_keys() {
        let mut a = Adapter::new(lib());
        a.set_program("root = Card([field])\nfield = Input($q)");
        let before = a.tree().0.unwrap().children()[0].node.key.clone();
        a.set_program("root = Card([Text(\"new\"), field])\nfield = Input($q)");
        let tree = a.tree().0.unwrap();
        let after = tree.children()[1].node.key.clone();
        assert_eq!(before, after);
        assert_eq!(tree.children()[0].node.key.as_str(), "@root/children.0");
    }

    #[test]
    fn shared_reference_gets_distinct_keys() {
        let mut a = Adapter::new(lib());
        a.set_program("root = Col([t, t])\nt = Text(\"same\")");
        let tree = a.tree().0.unwrap();
        let keys: Vec<_> = tree.children().iter().map(|c| c.node.key.as_str().to_string()).collect();
        assert_eq!(keys, ["@root/children/@t", "@root/children/@t#1"]);
    }

    #[test]
    fn same_text_in_different_positions_is_not_merged() {
        let mut a = Adapter::new(lib());
        a.set_program("root = Col([Text(\"x\"), Text(\"x\")])");
        let tree = a.tree().0.unwrap();
        let keys: Vec<_> = tree.children().iter().map(|c| c.node.key.as_str().to_string()).collect();
        assert_eq!(keys, ["@root/children.0", "@root/children.1"]);
    }

    #[test]
    fn binding_carries_current_state() {
        let mut a = Adapter::new(lib());
        a.set_program("$q = \"hi\"\nroot = Col([field])\nfield = Input($q)");
        a.write("$q", serde_json::json!("typed"));
        let tree = a.tree().0.unwrap();
        let field = tree.children()[0].node;
        assert_eq!(
            field.prop("value"),
            Some(&PropValue::Binding { target: "$q".into(), value: serde_json::json!("typed") })
        );
    }

    #[test]
    fn library_functions_run_inside_the_runtime() {
        let lib = lib().with_function("Upper", |args| {
            Ok(serde_json::Value::String(args.values().next().and_then(|v| v.as_str()).unwrap_or("").to_uppercase()))
        });
        let mut a = Adapter::new(lib);
        a.set_program("root = Text(@Upper(\"abc\"))");
        let tree = a.tree().0.unwrap();
        assert_eq!(tree.str_prop("text"), Some("ABC"));
    }

    #[test]
    fn streaming_marks_incomplete_nodes_partial() {
        let mut a = Adapter::new(lib());
        a.push("root = Card([Text(\"Hel");
        a.sync();
        let tree = a.tree().0.expect("a tree while streaming");
        assert!(tree.children()[0].node.partial, "auto-closed text is partial");
        assert_eq!(tree.children()[0].node.str_prop("text"), Some("Hel"));
        a.push("lo\")])\n");
        a.finish();
        let tree = a.tree().0.unwrap();
        assert!(!tree.children()[0].node.partial);
        assert_eq!(tree.children()[0].node.str_prop("text"), Some("Hello"));
    }

    #[test]
    fn set_and_reset_follow_declared_defaults() {
        let mut a = Adapter::new(lib());
        a.set_program(
            "$n = 1\nroot = Col([inc, back])\ninc = Button(\"+\", @Set($n, $n + 1))\nback = Button(\"r\", @Reset($n))",
        );
        assert_eq!(a.state_snapshot()["$n"], serde_json::json!(1));
        let plan = |a: &Adapter, i: usize| match a.tree().0.unwrap().children()[i].node.prop("action") {
            Some(PropValue::Action(p)) => p.clone(),
            other => panic!("no plan: {other:?}"),
        };
        let p = plan(&a, 0);
        a.act("+", None, Some(&p));
        a.act("+", None, Some(&p));
        assert_eq!(a.state_snapshot()["$n"], serde_json::json!(3));
        let r = plan(&a, 1);
        a.act("r", None, Some(&r));
        assert_eq!(a.state_snapshot()["$n"], serde_json::json!(1));
    }

    #[test]
    fn query_result_delivery_and_tool_errors() {
        let mut a = Adapter::new(lib());
        let fx = a.set_program("root = Text(\"n=\" + @Count(q.rows))\nq = Query(\"t\", {}, {rows: []})");
        let id = fx
            .iter()
            .find_map(|e| match e {
                Effect::Fetch { id, tool, .. } if tool == "t" => Some(*id),
                _ => None,
            })
            .expect("a fetch for the query");
        assert_eq!(a.tree().0.unwrap().str_prop("text"), Some("n=0"));
        a.deliver(id, Ok(serde_json::json!({"rows": [1, 2]})), 0);
        assert_eq!(a.tree().0.unwrap().str_prop("text"), Some("n=2"));

        let mut b = Adapter::new(lib());
        let fx = b.set_program("root = Text(\"x\" + q.v)\nq = Query(\"missing\", {}, {v: 1})");
        let Some(Effect::Fetch { id, .. }) = fx.into_iter().find(|e| matches!(e, Effect::Fetch { .. })) else {
            panic!("no fetch")
        };
        b.deliver(id, Err(ToolFailure::NotFound { registered: vec![] }), 0);
        assert!(b.tree().1.iter().any(|d| d.code == "tool-not-found"));
    }

    #[test]
    fn unknown_components_and_errors_become_diagnostics() {
        let mut a = Adapter::new(lib());
        a.set_program("root = Col([Text(\"ok\"), Hologram(\"x\")])");
        let (tree, diags) = a.tree();
        assert_eq!(tree.unwrap().children().len(), 1, "unknown component dropped (spec 8.1)");
        assert!(diags.iter().any(|d| d.code == "unknown-component"), "{diags:?}");
    }
}
