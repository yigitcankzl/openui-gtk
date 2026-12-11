//! Issue triage host for openui-gtk: a seeded synthetic SQLite issue tracker and real
//! read/write tools registered through the public SDK API only.
//!
//! - Read tools (`list_issues`, `get_issue`, `triage_summary`) are `queries_only`, so a
//!   `Mutation` can never call them.
//! - Write tools (`update_issue`, `add_comment`) are `mutations_only` with an argument schema;
//!   each write is one SQLite transaction that also appends a history or comment row.
//! - `close_issue` is [`ToolOptions::destructive`]: the view asks the host's confirm handler
//!   ([`openui_gtk::OpenUiView::set_confirm_handler`]) before every call and refuses it when the
//!   host set none or the person declines.
//!
//! The authored programs in [`PROGRAMS`] are hand-written fixtures (not model output) that a
//! model could produce for the same request. Nothing here is shared with the inventory
//! example: same SDK, different data, tools and programs.

pub mod db;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openui_gtk::{OpenUiView, ToolCall, ToolError, ToolOptions, ToolResponder};
use serde_json::{Value, json};

pub use db::{DbError, Filter, Tracker};

/// The tracker shared by the tools of one or more views.
pub type SharedTracker = Rc<RefCell<Tracker>>;

/// Provenance of [`PROGRAMS`].
pub const PROVENANCE: &str = "authored fixture";

/// `(id, title, prompt, source)` of the authored triage programs.
pub const PROGRAMS: &[(&str, &str, &str, &str)] = &[
    (
        "triage-board",
        "Triage queue",
        "Show the open issues in a table I can search and filter by status, priority and assignee, and let me change an issue's status, assignee and priority or close it.",
        include_str!("../programs/board.oui"),
    ),
    (
        "triage-issue",
        "Issue detail",
        "Let me pick an issue, read its comment thread and change history, add a comment, start progress on it or close it as fixed.",
        include_str!("../programs/issue.oui"),
    ),
    (
        "triage-workload",
        "Team workload (Table + Chart)",
        "Chart open issues per person and by status and priority, and list unassigned issues by area so I can hand each one to someone.",
        include_str!("../programs/workload.oui"),
    ),
];

fn text<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}

fn opt<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// A tool body over the shared tracker; errors keep their code.
fn tool(
    db: &SharedTracker,
    f: impl Fn(&mut Tracker, &Value) -> Result<Value, DbError> + 'static,
) -> impl Fn(ToolCall, ToolResponder) + 'static {
    let db = db.clone();
    move |call: ToolCall, responder: ToolResponder| {
        let result = f(&mut db.borrow_mut(), &call.args);
        match result {
            Ok(v) => responder.resolve(Ok(v)),
            Err(e) => responder.reject(ToolError::new(e.code, e.message)),
        }
    }
}

/// Registers every triage tool on `view`. `close_issue` is destructive: set a confirm
/// handler on the view (see [`confirmation_text`]) or every close is refused.
pub fn register_tools(view: &OpenUiView, db: &SharedTracker) -> openui_gtk::Result<()> {
    let s = schemas();
    let read = |name: &str| {
        ToolOptions::default().queries_only().with_timeout(Duration::from_secs(5)).with_input_schema(s[name].clone())
    };
    let write = |name: &str| {
        ToolOptions::default()
            .mutations_only()
            .with_max_concurrent(1)
            .with_timeout(Duration::from_secs(5))
            .with_input_schema(s[name].clone())
    };
    view.register_tool_with(
        "list_issues",
        tool(db, |t, a| {
            let filter = Filter {
                search: text(a, "search").into(),
                status: text(a, "status").into(),
                priority: text(a, "priority").into(),
                assignee: text(a, "assignee").into(),
                area: text(a, "area").into(),
            };
            let limit = a.get("limit").and_then(Value::as_f64).unwrap_or(30.0).clamp(1.0, 100.0) as usize;
            let rows = t.list_issues(&filter, limit)?;
            Ok(json!({"count": rows.len(), "rows": rows}))
        }),
        read("list_issues"),
    )?;
    view.register_tool_with("get_issue", tool(db, |t, a| t.issue(text(a, "id"))), read("get_issue"))?;
    view.register_tool_with("triage_summary", tool(db, |t, _| t.summary()), read("triage_summary"))?;
    view.register_tool_with(
        "update_issue",
        tool(db, |t, a| t.update_issue(text(a, "id"), opt(a, "status"), opt(a, "assignee"), opt(a, "priority"))),
        write("update_issue"),
    )?;
    view.register_tool_with(
        "add_comment",
        tool(db, |t, a| t.add_comment(text(a, "id"), text(a, "body"))),
        write("add_comment"),
    )?;
    // Destructive: the view asks its confirm handler first. The timeout starts after approval.
    view.register_tool_with(
        "close_issue",
        tool(db, |t, a| t.close(text(a, "id"), text(a, "reason"))),
        write("close_issue").destructive(),
    )?;
    Ok(())
}

/// `(heading, body, approve label)` for a confirmation dialog about a destructive triage tool
/// call, or `None` when `tool` is not one of them.
pub fn confirmation_text(tool: &str, args: &Value) -> Option<(String, String, String)> {
    if tool != "close_issue" {
        return None;
    }
    let id = args.get("id").and_then(Value::as_str).unwrap_or("this issue");
    let reason = match text(args, "reason") {
        "duplicate" => "a duplicate",
        "wont_fix" => "won't fix",
        "cannot_reproduce" => "cannot reproduce",
        _ => "fixed",
    };
    Some((
        format!("Close {id}?"),
        format!("It is closed as {reason} and becomes read-only. This changes the demo tracker."),
        "Close issue".into(),
    ))
}

fn schemas() -> serde_json::Map<String, Value> {
    let id = json!({"type": "string", "minLength": 1, "maxLength": 16});
    let maybe = |values: &[&str]| {
        let mut all: Vec<Value> = values.iter().map(|v| json!(v)).collect();
        all.push(json!(""));
        all.push(Value::Null);
        json!({"type": ["string", "null"], "enum": all})
    };
    let v = json!({
        "list_issues": {"type": "object", "additionalProperties": false, "properties": {
            "search": {"type": "string", "maxLength": 80},
            "status": {"type": "string", "enum": ["", "active", "all", "new", "triaged", "in_progress", "blocked", "closed"]},
            "priority": {"type": "string", "enum": ["", "all", "urgent", "high", "normal", "low"]},
            "assignee": {"type": "string", "maxLength": 32},
            "area": {"type": "string", "maxLength": 32},
            "limit": {"type": "integer", "minimum": 1, "maximum": 100}}},
        "get_issue": {"type": "object", "required": ["id"], "additionalProperties": false, "properties": {
            "id": {"type": "string", "maxLength": 16}}},
        "triage_summary": {"type": "object", "additionalProperties": false, "properties": {}},
        "update_issue": {"type": "object", "required": ["id"], "additionalProperties": false, "properties": {
            "id": id,
            "status": maybe(db::OPEN_STATUSES),
            "assignee": {"type": ["string", "null"], "maxLength": 32},
            "priority": maybe(db::PRIORITIES)}},
        "add_comment": {"type": "object", "required": ["id", "body"], "additionalProperties": false, "properties": {
            "id": id, "body": {"type": "string", "minLength": 1, "maxLength": 500}}},
        "close_issue": {"type": "object", "required": ["id", "reason"], "additionalProperties": false, "properties": {
            "id": id, "reason": {"type": "string", "enum": db::CLOSE_REASONS}}},
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

/// `{name, description, inputSchema, outputSchema, annotations}` for every tool, for the
/// model prompt (`openui_gtk::prompt::ToolDescriptor::from_json`).
pub fn tool_descriptors() -> Vec<Value> {
    let s = schemas();
    let issue = json!({"type": "object", "properties": {
        "found": {"type": "boolean"}, "id": {"type": "string"}, "title": {"type": "string"}, "area": {"type": "string"},
        "priority": {"type": "string"}, "priority_label": {"type": "string"}, "priority_tone": {"type": "string"},
        "status": {"type": "string"}, "status_label": {"type": "string"}, "status_tone": {"type": "string"},
        "assignee_value": {"type": "string"}, "assignee_label": {"type": "string"}, "reporter": {"type": "string"},
        "opened_label": {"type": "string"}, "updated_label": {"type": "string"},
        "close_reason_label": {"type": "string"}, "comments": {"type": "integer"}}});
    let d = |name: &str, desc: &str, out: Value, read_only: bool, destructive: bool| {
        json!({"name": name, "description": desc, "inputSchema": s[name], "outputSchema": out,
               "annotations": {"readOnlyHint": read_only, "destructiveHint": destructive}})
    };
    let mut detail = issue.clone();
    detail["properties"]["comment_list"] = json!({"type": "array", "items": {"type": "object", "properties": {
        "author": {"type": "string"}, "body": {"type": "string"}, "at_label": {"type": "string"}}}});
    detail["properties"]["history"] = json!({"type": "array", "items": {"type": "object", "properties": {
        "text": {"type": "string"}, "at_label": {"type": "string"}}}});
    let mut updated = issue.clone();
    updated["properties"]["change_text"] = json!({"type": "string"});
    vec![
        d(
            "list_issues",
            "Issues matching a search (title or id), a status (active = not closed, all, new, triaged, in_progress, blocked, closed), a priority (urgent, high, normal, low or all), an assignee (a name, unassigned or all) and an area (Editor, Sync, Accounts, Search, Docs or all); most urgent first.",
            json!({"type": "object", "properties": {"rows": {"type": "array", "items": issue}, "count": {"type": "integer"}}}),
            true,
            false,
        ),
        d(
            "get_issue",
            "One issue by id with its comments and change history; an empty id gives {found: false}.",
            detail,
            true,
            false,
        ),
        d(
            "triage_summary",
            "Issue counts per status and per priority (active only), open issues per person (people: Select options {value, label}; workload adds Unassigned and splits open into \"Urgent or high\" and \"Normal or low\" for a stacked chart) and totals.",
            json!({"type": "object", "properties": {
                "statuses": {"type": "array"}, "priorities": {"type": "array"},
                "people": {"type": "array", "items": {"type": "object", "properties": {
                    "value": {"type": "string"}, "label": {"type": "string"}, "open": {"type": "integer"}}}},
                "workload": {"type": "array"},
                "totals": {"type": "object", "properties": {"active": {"type": "integer"}, "new": {"type": "integer"},
                    "blocked": {"type": "integer"}, "unassigned": {"type": "integer"}, "urgent": {"type": "integer"},
                    "closed": {"type": "integer"}}}}}),
            true,
            false,
        ),
        d(
            "update_issue",
            "Changes an open issue's status (new, triaged, in_progress, blocked), assignee (a name or unassigned) and/or priority (Mutation); empty keeps a field. Returns the issue and change_text.",
            updated,
            false,
            false,
        ),
        d(
            "add_comment",
            "Adds a comment (1-500 characters) to an issue (Mutation). Returns {id, comments}.",
            json!({"type": "object", "properties": {"id": {"type": "string"}, "comments": {"type": "integer"}}}),
            false,
            false,
        ),
        d(
            "close_issue",
            "Closes an issue as fixed, duplicate, wont_fix or cannot_reproduce (Mutation, destructive: the user is asked to confirm). Returns {id, title, reason_label, was}.",
            json!({"type": "object", "properties": {"id": {"type": "string"}, "title": {"type": "string"},
                   "reason_label": {"type": "string"}, "was": {"type": "string"}}}),
            false,
            true,
        ),
    ]
}

/// Names of the tools, for recordings.
pub fn tool_names() -> Vec<String> {
    tool_descriptors().iter().filter_map(|d| d["name"].as_str().map(String::from)).collect()
}
