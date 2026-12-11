//! Parse, evaluation, effect and render problems, as structured records.

use crate::node::WidgetKey;

/// Who reported a diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DiagnosticSource {
    /// The OpenUI Lang parser (spec section 8).
    Parser,
    /// The evaluator / runtime.
    Runtime,
    /// A query's tool call.
    Query,
    /// A mutation's tool call.
    Mutation,
    /// The native renderer (unknown component, factory replacement, ...).
    Renderer,
    /// The host tool dispatcher (stale reply, unregistered tool, ...).
    Tool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

/// One problem. `code` uses the upstream error codes (`unknown-component`, `tool-not-found`,
/// ...) where the problem comes from the language runtime, and `renderer-*` / `tool-*` codes
/// for problems found by this SDK.
#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub source: DiagnosticSource,
    pub code: String,
    pub message: String,
    /// The statement it concerns, when known.
    pub statement: Option<String>,
    /// The component type it concerns, when known.
    pub component: Option<String>,
    /// The rendered node it concerns, when known.
    pub key: Option<WidgetKey>,
}

impl Diagnostic {
    pub(crate) fn renderer(code: &str, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            source: DiagnosticSource::Renderer,
            code: code.into(),
            message: message.into(),
            statement: None,
            component: None,
            key: None,
        }
    }

    pub(crate) fn from_problem(p: &openui_lang::Problem) -> Self {
        use openui_lang::problem::Source;
        Self {
            severity: if p.warning { Severity::Warning } else { Severity::Error },
            source: match p.source {
                Source::Parser => DiagnosticSource::Parser,
                Source::Runtime => DiagnosticSource::Runtime,
                Source::Query => DiagnosticSource::Query,
                Source::Mutation => DiagnosticSource::Mutation,
            },
            code: p.code.to_string(),
            message: p.message.clone(),
            statement: p.statement_id.clone(),
            component: p.component.clone(),
            key: None,
        }
    }
}
