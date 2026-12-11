//! M5 hardening kept apart from the session core: confirmation of destructive tools, the
//! view-wide limit on tool calls in flight, and the source scan behind [`crate::Limits`].
//! `session.rs` only calls in at a few marked hooks.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use super::{RegisteredTool, Session, tool_diag};
use crate::diagnostics::Severity;
use crate::effects::{ToolCall, ToolPhase};
use crate::limits::SourceScan;
use crate::runtime_adapter::ToolFailure;

/// A destructive tool call waiting for the user's approval (see
/// [`crate::ToolOptions::destructive`] and [`crate::OpenUiView::set_confirm_handler`]).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ConfirmRequest {
    /// The tool the program wants to run.
    pub tool: String,
    /// The evaluated arguments (already checked against the tool's schema).
    pub args: serde_json::Value,
    /// The `Mutation` statement that asked.
    pub statement: String,
    pub request_id: u64,
}

/// Answers one [`ConfirmRequest`] exactly once, now or later, on the GTK main thread.
/// Dropping it unanswered denies the call. An answer after `reset`/`cancel`/view drop is
/// ignored.
pub struct ConfirmResponder {
    session: Weak<Session>,
    request_id: u64,
    generation: u64,
    cancelled: Rc<Cell<bool>>,
    answered: bool,
}

impl std::fmt::Debug for ConfirmResponder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmResponder").field("request_id", &self.request_id).finish()
    }
}

impl ConfirmResponder {
    /// Whether the view no longer waits for this answer (reset, cancel, view dropped).
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.get() || self.session.strong_count() == 0
    }

    /// The user approved: the call runs (under the tool's other limits).
    pub fn approve(mut self) {
        self.answer(true);
    }

    /// The user declined: the call fails and the plan waiting on it stops.
    pub fn deny(mut self) {
        self.answer(false);
    }

    fn answer(&mut self, approved: bool) {
        if std::mem::replace(&mut self.answered, true) {
            return;
        }
        if let Some(s) = self.session.upgrade() {
            s.confirm_reply(self.request_id, self.generation, approved);
        }
    }
}

impl Drop for ConfirmResponder {
    fn drop(&mut self) {
        self.answer(false);
    }
}

/// Asks the user (through the host's UI) whether a destructive tool call may run.
pub trait ConfirmHandler: 'static {
    fn confirm(&self, request: ConfirmRequest, responder: ConfirmResponder);
}

impl<F: Fn(ConfirmRequest, ConfirmResponder) + 'static> ConfirmHandler for F {
    fn confirm(&self, request: ConfirmRequest, responder: ConfirmResponder) {
        self(request, responder)
    }
}

/// A destructive call waiting for the host's answer, with its responder's cancelled flag.
type Awaiting = (ToolCall, Rc<Cell<bool>>);

/// The session's hardening state (one field of [`Session`]).
#[derive(Default)]
pub(crate) struct Guard {
    pub(crate) confirm: RefCell<Option<Rc<dyn ConfirmHandler>>>,
    /// Destructive calls waiting for an answer, by request id.
    awaiting: RefCell<HashMap<u64, Awaiting>>,
    /// The scan of the program text received so far.
    pub(crate) scan: Cell<SourceScan>,
}

impl Guard {
    pub(crate) fn awaiting(&self) -> usize {
        self.awaiting.borrow().len()
    }

    /// Cancels every call waiting for confirmation (reset, cancel, drop).
    pub(crate) fn cancel_all(&self) {
        for (_, (_, cancelled)) in self.awaiting.borrow_mut().drain() {
            cancelled.set(true);
        }
    }
}

impl Session {
    /// Hook from `dispatch`: a destructive tool needs the user's approval first. Without a
    /// confirm handler it is refused (deny by default).
    pub(super) fn request_confirmation(&self, call: ToolCall) {
        let handler = self.guard.confirm.borrow().clone();
        let Some(handler) = handler else {
            let message =
                format!("`{}` is destructive and the host has no confirm handler; it was not run.", call.tool);
            self.add_diagnostic(tool_diag(
                Severity::Error,
                "tool-confirmation-required",
                message.clone(),
                Some(call.statement.clone()),
            ));
            self.replies.borrow_mut().push_back((call.request_id, Err(ToolFailure::Failed(message.clone()))));
            self.emit_tool(&call, ToolPhase::Refused { code: "tool-confirmation-required".into(), message });
            return;
        };
        let cancelled = Rc::new(Cell::new(false));
        let request = ConfirmRequest {
            tool: call.tool.clone(),
            args: call.args.clone(),
            statement: call.statement.clone(),
            request_id: call.request_id,
        };
        let responder = ConfirmResponder {
            session: self.weak_self.clone(),
            request_id: call.request_id,
            generation: self.generation.get(),
            cancelled: cancelled.clone(),
            answered: false,
        };
        self.guard.awaiting.borrow_mut().insert(call.request_id, (call, cancelled));
        handler.confirm(request, responder);
    }

    fn confirm_reply(&self, id: u64, generation: u64, approved: bool) {
        if generation != self.generation.get() {
            return;
        }
        let Some((call, _)) = self.guard.awaiting.borrow_mut().remove(&id) else { return };
        if !approved {
            let message = format!("The user did not confirm `{}`; it was not run.", call.tool);
            self.add_diagnostic(tool_diag(
                Severity::Warning,
                "tool-confirmation-denied",
                message.clone(),
                Some(call.statement.clone()),
            ));
            self.replies.borrow_mut().push_back((id, Err(ToolFailure::Failed(message.clone()))));
            self.emit_tool(&call, ToolPhase::Refused { code: "tool-confirmation-denied".into(), message });
            self.schedule_flush();
            return;
        }
        // The host may have unregistered the tool while the user decided.
        let registered = self.tools.borrow().get(&call.tool).cloned();
        match registered {
            Some(tool) => self.admit(call, &tool),
            None => {
                self.replies.borrow_mut().push_back((id, Err(ToolFailure::NotFound { registered: Vec::new() })));
            }
        }
        self.schedule_flush();
    }

    /// URI policy for host events: an `open_url` event (from `@OpenUrl`) passes only with an
    /// absolute http(s) URL, the rule `NodeHandle::open_url` applies to links. Anything else
    /// (`javascript:`, `file:`, `data:`, relative paths) is dropped with an `unsafe-url`
    /// diagnostic.
    pub(super) fn url_allowed(&self, ev: &crate::runtime_adapter::RuntimeEvent) -> bool {
        if ev.kind != "open_url" {
            return true;
        }
        let url = match ev.params.get("url") {
            Some(openui_lang::Value::Str(u)) => u.as_str(),
            _ => "",
        };
        if crate::widgets::style::web_url(url).is_some() {
            return true;
        }
        let shown: String = url.chars().take(80).collect();
        let mut d = crate::diagnostics::Diagnostic::renderer(
            "unsafe-url",
            format!("@OpenUrl with `{shown}` was not passed to the host: only absolute http(s) URLs are."),
        );
        d.severity = Severity::Warning;
        self.add_diagnostic(d);
        false
    }

    /// Starts `call` now, or queues it when its tool's limit or the view-wide limit
    /// ([`crate::Limits::max_tool_calls_in_flight`]) is reached.
    pub(super) fn admit(&self, call: ToolCall, tool: &RegisteredTool) {
        if !self.has_slot(&call.tool, tool) {
            self.emit_tool(&call, ToolPhase::Queued { args: call.args.clone() });
            self.waiting.borrow_mut().entry(call.tool.clone()).or_default().push_back(call);
            return;
        }
        self.start(call, tool);
    }

    fn has_slot(&self, name: &str, tool: &RegisteredTool) -> bool {
        let pending = self.pending.borrow();
        let limit = tool.options.max_concurrent;
        let mine = pending.values().filter(|p| p.tool == name).count();
        (limit == 0 || mine < limit) && pending.len() < self.options.limits.max_tool_calls_in_flight.max(1)
    }

    /// A slot freed up: starts waiting calls, `first` tool first, then the others.
    pub(super) fn start_waiting(&self, first: &str) {
        loop {
            let mut names: Vec<String> =
                self.waiting.borrow().iter().filter(|(_, q)| !q.is_empty()).map(|(n, _)| n.clone()).collect();
            names.sort_by_key(|n| n != first);
            let mut started = false;
            for name in names {
                let Some(tool) = self.tools.borrow().get(&name).cloned() else { continue };
                if !self.has_slot(&name, &tool) {
                    continue;
                }
                let next = self.waiting.borrow_mut().get_mut(&name).and_then(std::collections::VecDeque::pop_front);
                if let Some(call) = next {
                    self.start(call, &tool);
                    started = true;
                    break;
                }
            }
            if !started {
                return;
            }
        }
    }
}
