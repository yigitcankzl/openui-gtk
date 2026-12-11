//! Host tools (the allowlist that `Query` and `Mutation` statements call) and host events.
//!
//! Only tools registered with [`crate::OpenUiView::register_tool`] ever run. A program that
//! names any other tool gets the upstream `tool-not-found` error, and a plan waiting on such a
//! mutation stops (spec section 6.4).

use std::rc::Weak;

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

/// Completes one [`ToolCall`]. Call [`ToolResponder::resolve`] exactly once, now or later, on
/// the GTK main thread (hosts doing blocking work on a thread should send the result back
/// with `glib::MainContext::spawn_local` or a channel). A reply after `reset`/`cancel`, or
/// after the view was dropped, is ignored and reported as a `tool-stale-reply` diagnostic.
pub struct ToolResponder {
    pub(crate) session: Weak<Session>,
    pub(crate) request_id: u64,
    pub(crate) generation: u64,
    pub(crate) tool: String,
}

impl ToolResponder {
    pub fn request_id(&self) -> u64 {
        self.request_id
    }

    /// Hands the tool's result (or an error message) back to the view.
    pub fn resolve(self, result: Result<serde_json::Value, String>) {
        if let Some(session) = self.session.upgrade() {
            session.tool_reply(self.request_id, self.generation, &self.tool, result);
        }
    }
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

/// What the reconciler did in one render pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    pub created: usize,
    pub updated: usize,
    pub reused: usize,
    pub replaced: usize,
    pub disposed: usize,
}

/// Everything a host can observe through [`crate::OpenUiView::on_event`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ViewEvent {
    /// An action reached the host.
    Host(HostEvent),
    /// A render pass finished.
    Rendered(RenderStats),
}
