//! Host tools (the allowlist that `Query` and `Mutation` statements call) and host events.
//!
//! Only tools registered with [`crate::OpenUiView::register_tool`] (or
//! [`crate::OpenUiView::register_tool_with`]) ever run. A program that names any other tool
//! gets the upstream `tool-not-found` error, and a plan waiting on such a mutation stops
//! (spec section 6.4).
//!
//! # Tool policy ([`ToolOptions`])
//!
//! Each registered tool has a policy the view enforces before and after the handler runs:
//!
//! - **Kinds**: which statement kinds may call it ([`ToolOptions::queries_only`] refuses a
//!   `Mutation`, so a read-only tool can never be used to write). A refused call never reaches
//!   the handler; the runtime gets a failure and a `tool-not-allowed` diagnostic is recorded.
//! - **Typed input**: an optional JSON Schema subset ([`ToolOptions::with_input_schema`]) the
//!   evaluated arguments must match (`type`, `properties`, `required`, `enum`, `items`,
//!   `additionalProperties: false`, `minimum`/`maximum`, `minLength`/`maxLength`). A mismatch
//!   never reaches the handler (`tool-invalid-arguments`).
//! - **Timeout**: a call not answered in time fails with `tool-timeout`; its late reply is
//!   ignored (`tool-late-reply`) and the responder reports [`ToolResponder::is_cancelled`].
//! - **Concurrency limit**: at most N calls of the tool in flight per view; further calls
//!   wait in order.
//! - **Cancellation**: `reset`, `cancel`, view drop, a timeout, or a newer fetch of the same
//!   query (its arguments changed) cancel a call: [`ToolResponder::is_cancelled`] turns true
//!   and its reply is ignored. A query fetch superseded before it was dispatched is never sent.
//! - **Confirmation** (M5): a [`ToolOptions::destructive`] tool runs only after the host's
//!   confirm handler approves the call ([`crate::OpenUiView::set_confirm_handler`]); with no
//!   handler, or when the user declines, it never runs (`tool-confirmation-required`,
//!   `tool-confirmation-denied`) and the plan waiting on it stops.
//! - **Structured errors**: [`ToolResponder::reject`] with a [`ToolError`] (code, message,
//!   retryable); the runtime sees the message, the diagnostic keeps the code.
//!
//! Handlers always run with no SDK `RefCell` borrowed and never while widgets are being
//! updated, so a handler may call back into the view.

use std::cell::Cell;
use std::rc::{Rc, Weak};
use std::time::Duration;

use crate::session::Session;

/// Whether a tool call comes from a `Query` or a `Mutation` statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolKind {
    Query,
    Mutation,
}

/// One tool invocation requested by the program.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    pub tool: String,
    /// The evaluated arguments object.
    pub args: serde_json::Value,
    pub kind: ToolKind,
    /// The `Query`/`Mutation` statement that asked.
    pub statement: String,
    /// Unique per view; used to reject stale replies.
    pub request_id: u64,
}

/// Completes one [`ToolCall`]. Call [`ToolResponder::resolve`] (or [`ToolResponder::reject`])
/// exactly once, now or later, on the GTK main thread (hosts doing blocking work on a thread
/// should send the result back with `glib::MainContext::spawn_local` or a channel). A reply
/// after `reset`/`cancel`, after a timeout, or after the view was dropped is ignored and
/// reported as a `tool-stale-reply` / `tool-late-reply` diagnostic.
pub struct ToolResponder {
    pub(crate) session: Weak<Session>,
    pub(crate) request_id: u64,
    pub(crate) generation: u64,
    pub(crate) tool: String,
    pub(crate) cancelled: Rc<Cell<bool>>,
}

impl std::fmt::Debug for ToolResponder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolResponder")
            .field("tool", &self.tool)
            .field("request_id", &self.request_id)
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

impl ToolResponder {
    pub fn request_id(&self) -> u64 {
        self.request_id
    }

    /// Whether the view no longer wants this reply (reset, cancel, view dropped, timeout, or a
    /// newer fetch of the same query). Long-running handlers may poll it to stop early.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.get() || self.session.strong_count() == 0
    }

    /// Hands the tool's result (or an error message) back to the view.
    pub fn resolve(self, result: Result<serde_json::Value, String>) {
        let result = result.map_err(|m| ToolError::new("tool-error", m));
        self.finish(result)
    }

    /// Fails the call with a structured error.
    pub fn reject(self, error: ToolError) {
        self.finish(Err(error))
    }

    fn finish(self, result: Result<serde_json::Value, ToolError>) {
        if let Some(session) = self.session.upgrade() {
            session.tool_reply(self.request_id, self.generation, &self.tool, result);
        }
    }
}

/// A structured tool failure. The runtime (and so the program, through a mutation's `error`)
/// sees [`ToolError::message`]; diagnostics keep [`ToolError::code`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ToolError {
    /// A short machine-readable code, such as `not-found`, `forbidden` or `tool-timeout`.
    pub code: String,
    pub message: String,
    /// Whether trying again may succeed.
    pub retryable: bool,
}

impl ToolError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into(), retryable: false }
    }

    pub fn retryable(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

/// How a view runs one registered tool. See the module docs.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ToolOptions {
    /// Fail the call when no reply came within this time. Default: none.
    pub timeout: Option<Duration>,
    /// At most this many calls in flight at once (0 = no limit). Default: 0.
    pub max_concurrent: usize,
    /// A JSON Schema subset the arguments must match. Default: none.
    pub input_schema: Option<serde_json::Value>,
    /// `Query` statements may call it. Default: true.
    pub allow_query: bool,
    /// `Mutation` statements may call it. Default: true.
    pub allow_mutation: bool,
    /// Each call needs the user's approval through the view's confirm handler first
    /// ([`crate::OpenUiView::set_confirm_handler`]); without a handler it is refused
    /// (`tool-confirmation-required`). Default: false. Set by [`ToolOptions::destructive`].
    pub destructive: bool,
}

impl Default for ToolOptions {
    fn default() -> Self {
        Self {
            timeout: None,
            max_concurrent: 0,
            input_schema: None,
            allow_query: true,
            allow_mutation: true,
            destructive: false,
        }
    }
}

impl ToolOptions {
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn with_max_concurrent(mut self, n: usize) -> Self {
        self.max_concurrent = n;
        self
    }

    pub fn with_input_schema(mut self, schema: serde_json::Value) -> Self {
        self.input_schema = Some(schema);
        self
    }

    /// Only `Query` statements may call the tool (a read-only tool).
    pub fn queries_only(mut self) -> Self {
        self.allow_query = true;
        self.allow_mutation = false;
        self
    }

    /// Only `Mutation` statements may call the tool.
    pub fn mutations_only(mut self) -> Self {
        self.allow_query = false;
        self.allow_mutation = true;
        self
    }

    /// The tool deletes or changes something the user cares about: only `Mutation`
    /// statements may call it, and every call waits for the user's approval through the
    /// view's confirm handler. With no handler set, calls are refused (deny by default).
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self.mutations_only()
    }
}

/// A query's fetch state, for hosts (spec 6.1's `__openui_loading` / `__openui_errors`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct QueryStatus {
    /// A fetch is in flight.
    pub loading: bool,
    /// The last fetch failed with this message (the previous result, or the defaults, stay).
    pub error: Option<String>,
    /// A result arrived (the program no longer shows the query's defaults).
    pub has_result: bool,
}

/// Checks `value` against a JSON Schema subset; returns the first mismatch as `path: reason`.
pub(crate) fn check_schema(schema: &serde_json::Value, value: &serde_json::Value, path: &str) -> Option<String> {
    use serde_json::Value as J;
    let here = if path.is_empty() { "args".to_string() } else { path.to_string() };
    if let Some(t) = schema.get("type") {
        let types: Vec<&str> = match t {
            J::String(s) => vec![s.as_str()],
            J::Array(a) => a.iter().filter_map(J::as_str).collect(),
            _ => vec![],
        };
        let ok = types.is_empty()
            || types.iter().any(|t| match *t {
                "object" => value.is_object(),
                "array" => value.is_array(),
                "string" => value.is_string(),
                "number" => value.is_number(),
                "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
                "boolean" => value.is_boolean(),
                "null" => value.is_null(),
                _ => true,
            });
        if !ok {
            return Some(format!("{here}: expected {}", types.join(" or ")));
        }
    }
    if let Some(options) = schema.get("enum").and_then(J::as_array)
        && !options.contains(value)
    {
        return Some(format!("{here}: not one of {}", J::Array(options.clone())));
    }
    if let Some(n) = value.as_f64() {
        if let Some(min) = schema.get("minimum").and_then(J::as_f64)
            && n < min
        {
            return Some(format!("{here}: below {min}"));
        }
        if let Some(max) = schema.get("maximum").and_then(J::as_f64)
            && n > max
        {
            return Some(format!("{here}: above {max}"));
        }
    }
    if let Some(s) = value.as_str() {
        let len = s.chars().count() as u64;
        if let Some(min) = schema.get("minLength").and_then(J::as_u64)
            && len < min
        {
            return Some(format!("{here}: shorter than {min}"));
        }
        if let Some(max) = schema.get("maxLength").and_then(J::as_u64)
            && len > max
        {
            return Some(format!("{here}: longer than {max}"));
        }
    }
    if let Some(obj) = value.as_object() {
        for r in schema.get("required").and_then(J::as_array).into_iter().flatten().filter_map(J::as_str) {
            if !obj.contains_key(r) {
                return Some(format!("{here}.{r}: required"));
            }
        }
        let props = schema.get("properties").and_then(J::as_object);
        for (k, v) in obj {
            match props.and_then(|p| p.get(k)) {
                Some(s) => {
                    if let Some(e) = check_schema(s, v, &format!("{here}.{k}")) {
                        return Some(e);
                    }
                }
                None if schema.get("additionalProperties") == Some(&J::Bool(false)) => {
                    return Some(format!("{here}.{k}: not allowed"));
                }
                None => {}
            }
        }
    }
    if let (Some(items), Some(list)) = (schema.get("items"), value.as_array()) {
        for (i, v) in list.iter().enumerate() {
            if let Some(e) = check_schema(items, v, &format!("{here}[{i}]")) {
                return Some(e);
            }
        }
    }
    None
}

/// A host tool. Implemented for every `Fn(ToolCall, ToolResponder)`.
pub trait ToolHandler: 'static {
    fn call(&self, call: ToolCall, responder: ToolResponder);
}

impl<F: Fn(ToolCall, ToolResponder) + 'static> ToolHandler for F {
    fn call(&self, call: ToolCall, responder: ToolResponder) {
        self(call, responder)
    }
}

/// Wraps a synchronous function as a [`ToolHandler`]: it gets the call and returns the result.
pub fn sync_tool(f: impl Fn(&ToolCall) -> Result<serde_json::Value, String> + 'static) -> impl ToolHandler {
    move |call: ToolCall, responder: ToolResponder| {
        let result = f(&call);
        responder.resolve(result)
    }
}

/// An action reached the host (spec section 6.3): `continue_conversation` (`@ToAssistant`, or
/// a button without an action), `open_url` (`@OpenUrl`) or a library action's name.
#[derive(Clone, Debug, PartialEq)]
pub struct HostEvent {
    pub kind: String,
    pub params: serde_json::Value,
    /// The human-friendly message (`@ToAssistant`'s text or the button label).
    pub message: String,
    pub form_state: serde_json::Value,
    pub form_name: Option<String>,
}

/// What one render pass did and what it cost.
///
/// Counts: `created` (factory `create`), `updated` (factory `update`), `reused` (kept without
/// an `update`), `replaced` (disposed and created again under the same key), `disposed`
/// (left the tree), `skipped` (nodes inside unchanged subtrees that were not visited at all;
/// also counted in `reused`). Child moves inside containers are counted in
/// [`crate::instrumentation::counters`].
///
/// Timings (microseconds, main thread, added in M4): `parse_us` is the runtime work done for
/// this pass (the vendored parser on the text received since the last pass, the runtime's
/// program update and, on `finish`, the final parse), `build_us` the evaluated tree turned
/// into the keyed render tree, `apply_us` the reconcile with all GTK calls. `sequence` is the
/// stream sequence number (chunks received) the pass shows; it never decreases within one
/// stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RenderStats {
    pub created: usize,
    pub updated: usize,
    pub reused: usize,
    pub replaced: usize,
    pub disposed: usize,
    pub skipped: usize,
    pub parse_us: u64,
    pub build_us: u64,
    pub apply_us: u64,
    pub sequence: u64,
}

/// Everything a host can observe through [`crate::OpenUiView::on_event`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ViewEvent {
    /// An action reached the host.
    Host(HostEvent),
    /// A render pass finished.
    Rendered(RenderStats),
    /// A tool call changed state (started, refused, answered, failed or ignored). For
    /// inspectors and logs; arguments and results are raw, so redact before showing them
    /// (see [`crate::inspect::redact`]).
    Tool(ToolActivity),
}

/// One step in the life of a tool call, reported as [`ViewEvent::Tool`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ToolActivity {
    pub request_id: u64,
    pub tool: String,
    /// `None` when the view no longer knows the call (a stale or late reply).
    pub kind: Option<ToolKind>,
    /// The `Query`/`Mutation` statement, when known.
    pub statement: Option<String>,
    pub phase: ToolPhase,
}

/// See [`ToolActivity`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ToolPhase {
    /// The policy accepted the call and the handler was called with these arguments.
    Started { args: serde_json::Value },
    /// The concurrency limit was reached; the call waits for a slot.
    Queued { args: serde_json::Value },
    /// The policy refused the call before any handler ran (`tool-not-registered`,
    /// `tool-not-allowed`, `tool-invalid-arguments`).
    Refused { code: String, message: String },
    /// The handler answered with a result the runtime now receives.
    Succeeded { result: serde_json::Value },
    /// The call failed (handler error, `tool-timeout`, a host [`ToolError`] code).
    Failed { code: String, message: String },
    /// A reply that arrived but was dropped: `tool-stale-reply`, `tool-late-reply`, or
    /// `superseded` (a newer fetch of the same query replaced it).
    Ignored { code: String },
}

/// Wraps `handler` so every call first asks the host for confirmation: `confirm` gets the
/// call and a [`Confirmation`]; [`Confirmation::approve`] runs the handler,
/// [`Confirmation::deny`] (or dropping it) fails the call with code `tool-denied`, which the
/// view records as a diagnostic and a failed mutation (the rest of its action plan stops).
///
/// Use it for destructive mutations. Give such a tool no timeout, or one longer than a
/// person needs to answer, since the timeout runs while the question is open.
pub fn with_confirmation<H, C>(handler: H, confirm: C) -> impl ToolHandler
where
    H: ToolHandler,
    C: Fn(&ToolCall, Confirmation) + 'static,
{
    let handler = Rc::new(handler);
    move |call: ToolCall, responder: ToolResponder| {
        let pending = Confirmation { inner: Some((call.clone(), responder, handler.clone() as Rc<dyn ToolHandler>)) };
        confirm(&call, pending);
    }
}

/// A question to the host about one tool call; see [`with_confirmation`]. Answer once.
pub struct Confirmation {
    inner: Option<(ToolCall, ToolResponder, Rc<dyn ToolHandler>)>,
}

impl std::fmt::Debug for Confirmation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Confirmation").field("call", &self.inner.as_ref().map(|i| &i.0)).finish()
    }
}

impl Confirmation {
    /// Whether the view no longer wants an answer (reset, cancel, timeout, view dropped).
    pub fn is_cancelled(&self) -> bool {
        self.inner.as_ref().is_none_or(|(_, r, _)| r.is_cancelled())
    }

    /// Runs the wrapped handler for this call.
    pub fn approve(mut self) {
        if let Some((call, responder, handler)) = self.inner.take() {
            handler.call(call, responder);
        }
    }

    /// Fails the call with code `tool-denied` and `reason`.
    pub fn deny(mut self, reason: &str) {
        if let Some((call, responder, _)) = self.inner.take() {
            responder.reject(ToolError::new("tool-denied", format!("`{}` was not confirmed: {reason}", call.tool)));
        }
    }
}

impl Drop for Confirmation {
    fn drop(&mut self) {
        if let Some((call, responder, _)) = self.inner.take() {
            responder.reject(ToolError::new("tool-denied", format!("`{}` was not confirmed", call.tool)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn schema_subset_checks_arguments() {
        let schema = json!({
            "type": "object",
            "required": ["name"],
            "additionalProperties": false,
            "properties": {
                "name": {"type": "string", "minLength": 1, "maxLength": 5},
                "qty": {"type": "integer", "minimum": 1, "maximum": 9},
                "tags": {"type": "array", "items": {"enum": ["a", "b"]}},
                "note": {"type": ["string", "null"]}
            }
        });
        assert_eq!(check_schema(&schema, &json!({"name": "bolt", "qty": 3, "tags": ["a"], "note": null}), ""), None);
        let bad = |v: serde_json::Value| check_schema(&schema, &v, "").unwrap();
        assert_eq!(bad(json!({"qty": 1})), "args.name: required");
        assert_eq!(bad(json!({"name": ""})), "args.name: shorter than 1");
        assert_eq!(bad(json!({"name": "toolong"})), "args.name: longer than 5");
        assert_eq!(bad(json!({"name": "x", "qty": 1.5})), "args.qty: expected integer");
        assert_eq!(bad(json!({"name": "x", "qty": 10})), "args.qty: above 9");
        assert_eq!(bad(json!({"name": "x", "tags": ["c"]})), "args.tags[0]: not one of [\"a\",\"b\"]");
        assert_eq!(bad(json!({"name": "x", "rm": true})), "args.rm: not allowed");
        assert_eq!(bad(json!([1])), "args: expected object");
    }
}
