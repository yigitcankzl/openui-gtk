//! Sales and operations host for openui-gtk: one seeded synthetic SQLite file with two
//! datasets (weekly retail sales; service health, latency and alerts) and real tools
//! registered under the SDK tool policy.
//!
//! - Read tools (`sales_overview`, `top_products`, `revenue_by_region`, `ops_overview`,
//!   `service_latency`, `list_alerts`) are `queries_only`, so a `Mutation` can never call them.
//! - `acknowledge_alert` is `mutations_only` with an argument schema; each call is one SQLite
//!   transaction (the alert row plus an `alert_events` row).
//!
//! The authored programs in [`PROGRAMS`] are hand-written fixtures (not model output) that a
//! model could produce for the same request. The same tool bodies back the `sales-mcp` stdio
//! server ([`call_tool`]).

pub mod db;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openui_gtk::{OpenUiView, ToolCall, ToolError, ToolOptions, ToolResponder};
use serde_json::{Value, json};

pub use db::{DbError, Store};

/// The store shared by the tools of one or more views.
pub type SharedStore = Rc<RefCell<Store>>;

/// Provenance of [`PROGRAMS`].
pub const PROVENANCE: &str = "authored fixture";

/// `(id, title, prompt, source)` of the authored programs.
pub const PROGRAMS: &[(&str, &str, &str, &str)] = &[
    (
        "sales-dashboard",
        "Sales dashboard",
        "Build me a sales dashboard: revenue, orders, average order and units with their change vs last year, a weekly revenue chart against last year, the top products and the revenue split by region. Let me switch between 13, 26 and 52 weeks.",
        include_str!("../programs/sales.oui"),
    ),
    (
        "ops-board",
        "Incident board",
        "Show me an incident board for our services: a status grid, p95 latency over the last 24 hours, and the active alerts with a button to acknowledge each one.",
        include_str!("../programs/ops.oui"),
    ),
];

fn text<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Runs tool `name` with `args` on `store` (the bodies shared by [`register_tools`] and the
/// `sales-mcp` server). Arguments are expected to match [`tool_descriptors`]' schemas; the
/// store checks them again.
pub fn call_tool(store: &mut Store, name: &str, a: &Value) -> Result<Value, DbError> {
    match name {
        "sales_overview" => store.sales_overview(text(a, "range")),
        "top_products" => {
            let limit = a.get("limit").and_then(Value::as_f64).unwrap_or(5.0).clamp(1.0, 10.0) as usize;
            let rows = store.top_products(text(a, "range"), limit)?;
            Ok(json!({"rows": rows, "count": rows.len()}))
        }
        "revenue_by_region" => store.revenue_by_region(text(a, "range")),
        "ops_overview" => store.ops_overview(),
        "service_latency" => {
            let names: Vec<String> = a
                .get("services")
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                .unwrap_or_default();
            store.service_latency(&names)
        }
        "list_alerts" => {
            let rows = store.list_alerts(text(a, "status"))?;
            let open = rows.iter().filter(|r| r["open"] == json!(true)).count();
            Ok(json!({"rows": rows, "count": rows.len(), "open": open}))
        }
        "acknowledge_alert" => store.acknowledge_alert(text(a, "id"), text(a, "note")),
        _ => Err(DbError { code: "not-found", message: format!("No sales or ops tool named {name}.") }),
    }
}

/// Registers every tool on `view`.
pub fn register_tools(view: &OpenUiView, store: &SharedStore) -> openui_gtk::Result<()> {
    let schemas = schemas();
    let body = |name: &'static str| {
        let store = store.clone();
        move |call: ToolCall, responder: ToolResponder| match call_tool(&mut store.borrow_mut(), name, &call.args) {
            Ok(v) => responder.resolve(Ok(v)),
            Err(e) => responder.reject(ToolError::new(e.code, e.message)),
        }
    };
    for name in
        ["sales_overview", "top_products", "revenue_by_region", "ops_overview", "service_latency", "list_alerts"]
    {
        let options = ToolOptions::default()
            .queries_only()
            .with_timeout(Duration::from_secs(5))
            .with_input_schema(schemas[name].clone());
        view.register_tool_with(name, body(name), options)?;
    }
    let write = ToolOptions::default()
        .mutations_only()
        .with_max_concurrent(1)
        .with_timeout(Duration::from_secs(5))
        .with_input_schema(schemas["acknowledge_alert"].clone());
    view.register_tool_with("acknowledge_alert", body("acknowledge_alert"), write)?;
    Ok(())
}

fn schemas() -> serde_json::Map<String, Value> {
    let range = json!({"type": "string", "enum": ["3m", "6m", "12m", ""]});
    let v = json!({
        "sales_overview": {"type": "object", "additionalProperties": false, "properties": {"range": range}},
        "top_products": {"type": "object", "additionalProperties": false, "properties": {
            "range": range, "limit": {"type": "integer", "minimum": 1, "maximum": 10}}},
        "revenue_by_region": {"type": "object", "additionalProperties": false, "properties": {"range": range}},
        "ops_overview": {"type": "object", "additionalProperties": false, "properties": {}},
        "service_latency": {"type": "object", "additionalProperties": false, "properties": {
            "services": {"type": "array", "maxItems": 6, "items": {"type": "string", "maxLength": 40}}}},
        "list_alerts": {"type": "object", "additionalProperties": false, "properties": {
            "status": {"type": "string", "enum": ["open", "active", "all", ""]}}},
        "acknowledge_alert": {"type": "object", "required": ["id"], "additionalProperties": false, "properties": {
            "id": {"type": "string", "minLength": 1, "maxLength": 16},
            "note": {"type": ["string", "null"], "maxLength": 200}}},
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

/// `{name, description, inputSchema, outputSchema, annotations}` for every tool, for the
/// model prompt (`openui_gtk::prompt::ToolDescriptor::from_json`) and the MCP server.
pub fn tool_descriptors() -> Vec<Value> {
    let s = schemas();
    let d = |name: &str, desc: &str, out: Value, read_only: bool| {
        json!({"name": name, "description": desc, "inputSchema": s[name], "outputSchema": out,
               "annotations": {"readOnlyHint": read_only, "destructiveHint": false}})
    };
    let str_ = json!({"type": "string"});
    let int = json!({"type": "integer"});
    let alert = json!({"type": "object", "properties": {
        "id": str_, "severity": str_, "severity_label": str_, "severity_tone": str_, "severity_icon": str_,
        "service": str_, "title": str_, "opened_label": str_, "status": str_, "status_label": str_,
        "status_tone": str_, "open": {"type": "boolean"}, "acked": {"type": "boolean"}, "ack_label": str_}});
    vec![
        d(
            "sales_overview",
            "Sales KPIs for the last 13, 26 or 52 weeks (range 3m, 6m, 12m) vs the same weeks a year earlier: kpis [{key, label, icon, value, delta_label, delta_tone, delta_icon}] (revenue, orders, average order, units), a weekly trend [{week, \"This year\", \"Last year\"}] in whole dollars, range_label, period_label, compare_label and totals.",
            json!({"type": "object", "properties": {
                "kpis": {"type": "array", "items": {"type": "object", "properties": {"key": str_, "label": str_, "icon": str_,
                    "value": str_, "delta_label": str_, "delta_tone": str_, "delta_icon": str_}}},
                "trend": {"type": "array"}, "range_label": str_, "period_label": str_, "compare_label": str_,
                "totals": {"type": "object"}}}),
            true,
        ),
        d(
            "top_products",
            "Best-selling products of the range by revenue: rows [{rank, name, category, units, units_label, revenue, revenue_label, share_label, delta_label, delta_tone, delta_icon}] (change vs a year earlier).",
            json!({"type": "object", "properties": {"rows": {"type": "array"}, "count": int}}),
            true,
        ),
        d(
            "revenue_by_region",
            "Revenue per region (North America, Europe, Asia Pacific, Latin America) for the range: rows [{region, Revenue, revenue_label, delta_label, delta_tone}], total_label, leader, leader_share_label.",
            json!({"type": "object", "properties": {"rows": {"type": "array"}, "total_label": str_, "leader": str_}}),
            true,
        ),
        d(
            "ops_overview",
            "Service health: services [{id, name, tier, status, status_label, status_tone, status_icon, uptime_label, p95_label, rps_label, open_alerts, alerts_label}] and totals {services, operational, degraded, outage, healthy_label, open_alerts, critical_open, acknowledged, uptime_label, worst_p95_label, headline, headline_tone}, as_of_label.",
            json!({"type": "object", "properties": {"services": {"type": "array"}, "totals": {"type": "object"}, "as_of_label": str_}}),
            true,
        ),
        d(
            "service_latency",
            "Hourly p95 latency (ms) of the last 24 hours: rows [{hour, <service name>: ms}] for the named services (default API gateway, Checkout, Search), series, slo_ms, slo_label.",
            json!({"type": "object", "properties": {"rows": {"type": "array"}, "series": {"type": "array"}, "slo_ms": int, "slo_label": str_}}),
            true,
        ),
        d(
            "list_alerts",
            "Alerts with status open, active (open or acknowledged, the default) or all; most severe and newest first. Returns {rows, count, open}.",
            json!({"type": "object", "properties": {"rows": {"type": "array", "items": alert}, "count": int, "open": int}}),
            true,
        ),
        d(
            "acknowledge_alert",
            "Acknowledges an open alert by id, with an optional note (Mutation). Returns the alert plus was and message; an alert that is not open is a conflict.",
            alert,
            false,
        ),
    ]
}

/// Names of the tools, for recordings.
pub fn tool_names() -> Vec<String> {
    tool_descriptors().iter().filter_map(|d| d["name"].as_str().map(String::from)).collect()
}
