//! Warehouse inventory host for openui-gtk: a seeded synthetic SQLite database and real
//! read/write tools registered under the SDK tool policy.
//!
//! - Read tools (`list_items`, `get_item`, `stock_summary`, `recent_movements`) are
//!   `queries_only`, so a `Mutation` can never call them.
//! - Write tools (`restock_item`, `update_item`) are `mutations_only` with an argument schema;
//!   each write is one SQLite transaction.
//! - `discontinue_item` is [`ToolOptions::destructive`]: the view asks the host's confirm
//!   handler ([`openui_gtk::OpenUiView::set_confirm_handler`]) before every call; with no
//!   handler, or when the person declines, it never runs (`tool-confirmation-required` /
//!   `tool-confirmation-denied`).
//!
//! The authored programs in [`PROGRAMS`] are hand-written fixtures (not model output) that a
//! model could produce for the same request.

pub mod db;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openui_gtk::{OpenUiView, ToolCall, ToolError, ToolOptions, ToolResponder};
use serde_json::{Value, json};

pub use db::{DbError, Filter, Inventory};

/// The database shared by the tools of one or more views.
pub type SharedInventory = Rc<RefCell<Inventory>>;

/// Provenance of [`PROGRAMS`].
pub const PROVENANCE: &str = "authored fixture";

/// `(id, title, prompt, source)` of the authored inventory programs. `dashboard` uses
/// `Table` and `Chart` (native once milestone M3 is merged; a labelled placeholder before).
pub const PROGRAMS: &[(&str, &str, &str, &str)] = &[
    (
        "inventory-restock",
        "Restock board",
        "Show warehouse stock I can search and filter, flag low items, and let me restock one with a quantity and a note.",
        include_str!("../programs/restock.oui"),
    ),
    (
        "inventory-editor",
        "Item editor",
        "Let me pick an item, change its reorder level and bin location, see recent stock movements, and discontinue it if needed.",
        include_str!("../programs/editor.oui"),
    ),
    (
        "inventory-dashboard",
        "Stock dashboard (Table + Chart)",
        "Give me a stock table with status badges and a bar chart of units per category, filterable by category.",
        include_str!("../programs/dashboard.oui"),
    ),
];

fn int(args: &Value, key: &str) -> Option<i64> {
    args.get(key).and_then(Value::as_f64).map(|n| n as i64)
}

fn text<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("")
}

/// A tool body over the shared database; errors keep their code.
fn tool(
    db: &SharedInventory,
    f: impl Fn(&mut Inventory, &Value) -> Result<Value, DbError> + 'static,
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

fn read() -> ToolOptions {
    ToolOptions::default().queries_only().with_timeout(Duration::from_secs(5))
}

/// Runs the inventory tool `name` with `args` on `inv` (the tool bodies shared by
/// [`register_tools`] and the `inventory-mcp` server). Arguments are expected to match
/// [`tool_descriptors`]' schemas; the database checks ranges again.
pub fn call_tool(inv: &mut Inventory, name: &str, a: &Value) -> Result<Value, DbError> {
    match name {
        "list_items" => {
            let filter = Filter {
                search: text(a, "search").to_string(),
                category: text(a, "category").to_string(),
                status: text(a, "status").to_string(),
                include_discontinued: false,
            };
            let rows = inv.list_items(&filter, int(a, "limit").unwrap_or(50).clamp(1, 100) as usize)?;
            let low = rows.iter().filter(|r| r["status"] == "low" || r["status"] == "out").count();
            let units: i64 = rows.iter().filter_map(|r| r["on_hand"].as_i64()).sum();
            Ok(json!({"rows": rows, "count": rows.len(), "low_count": low, "total_units": units}))
        }
        "get_item" => inv.item(text(a, "sku")),
        "stock_summary" => inv.summary(),
        "recent_movements" => {
            let rows = inv.movements(int(a, "limit").unwrap_or(8).clamp(1, 50) as usize)?;
            Ok(json!({"rows": rows, "count": rows.len()}))
        }
        "restock_item" => inv.restock(text(a, "sku"), int(a, "quantity").unwrap_or(0), text(a, "note")),
        "update_item" => {
            let location = a.get("location").and_then(Value::as_str).filter(|s| !s.is_empty());
            inv.update_item(text(a, "sku"), int(a, "reorder_level"), location)
        }
        "discontinue_item" => inv.discontinue(text(a, "sku")),
        _ => Err(DbError { code: "not-found", message: format!("No inventory tool named {name}.") }),
    }
}

/// Registers every inventory tool on `view`. `discontinue_item` is destructive: set a
/// confirm handler on the view (see [`confirmation_text`]) or every call is refused.
pub fn register_tools(view: &OpenUiView, db: &SharedInventory) -> openui_gtk::Result<()> {
    let schemas = schemas();
    let body = |name: &'static str| tool(db, move |inv, a| call_tool(inv, name, a));
    for name in ["list_items", "get_item", "stock_summary", "recent_movements"] {
        view.register_tool_with(name, body(name), read().with_input_schema(schemas[name].clone()))?;
    }
    let write = || ToolOptions::default().mutations_only().with_max_concurrent(1).with_timeout(Duration::from_secs(5));
    for name in ["restock_item", "update_item"] {
        view.register_tool_with(name, body(name), write().with_input_schema(schemas[name].clone()))?;
    }
    // Destructive: the view asks its confirm handler first. The timeout starts after approval.
    view.register_tool_with(
        "discontinue_item",
        body("discontinue_item"),
        write().destructive().with_input_schema(schemas["discontinue_item"].clone()),
    )?;
    Ok(())
}

/// `(heading, body, approve label)` for a confirmation dialog about a destructive inventory
/// tool call, or `None` when `tool` is not one of them.
pub fn confirmation_text(tool: &str, args: &Value) -> Option<(String, String, String)> {
    if tool != "discontinue_item" {
        return None;
    }
    let sku = args.get("sku").and_then(Value::as_str).unwrap_or("this item");
    Some((
        format!("Discontinue {sku}?"),
        "Its remaining stock is written off. This changes the demo database.".into(),
        "Discontinue".into(),
    ))
}

fn schemas() -> serde_json::Map<String, Value> {
    let sku = json!({"type": "string", "minLength": 1, "maxLength": 16});
    let v = json!({
        "list_items": {"type": "object", "additionalProperties": false, "properties": {
            "search": {"type": "string", "maxLength": 80},
            "category": {"type": "string", "maxLength": 32},
            "status": {"type": "string", "enum": ["all", "low", "out", "ok", ""]},
            "limit": {"type": "integer", "minimum": 1, "maximum": 100}}},
        "get_item": {"type": "object", "required": ["sku"], "additionalProperties": false, "properties": {"sku": sku}},
        "stock_summary": {"type": "object", "additionalProperties": false, "properties": {}},
        "recent_movements": {"type": "object", "additionalProperties": false, "properties": {
            "limit": {"type": "integer", "minimum": 1, "maximum": 50}}},
        "restock_item": {"type": "object", "required": ["sku", "quantity"], "additionalProperties": false, "properties": {
            "sku": sku, "quantity": {"type": "integer", "minimum": 1, "maximum": 500},
            "note": {"type": ["string", "null"], "maxLength": 200}}},
        "update_item": {"type": "object", "required": ["sku"], "additionalProperties": false, "properties": {
            "sku": sku, "reorder_level": {"type": ["integer", "null"], "minimum": 0, "maximum": 1000},
            "location": {"type": ["string", "null"], "maxLength": 12}}},
        "discontinue_item": {"type": "object", "required": ["sku"], "additionalProperties": false, "properties": {"sku": sku}},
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
    let item = json!({"type": "object", "properties": {
        "sku": {"type": "string"}, "name": {"type": "string"}, "category": {"type": "string"},
        "location": {"type": "string"}, "on_hand": {"type": "integer"}, "reorder_level": {"type": "integer"},
        "status": {"type": "string"}, "status_label": {"type": "string"}, "status_tone": {"type": "string"},
        "stock_label": {"type": "string"}, "value_label": {"type": "string"}}});
    let d = |name: &str, desc: &str, out: Value, read_only: bool, destructive: bool| {
        json!({"name": name, "description": desc, "inputSchema": s[name], "outputSchema": out,
               "annotations": {"readOnlyHint": read_only, "destructiveHint": destructive}})
    };
    vec![
        d(
            "list_items",
            "Warehouse items matching a search (name or SKU), a category (Fasteners, Electrical, Plumbing, Safety, Tools or all) and a status (all, low, out, ok); lowest stock first.",
            json!({"type": "object", "properties": {"rows": {"type": "array", "items": item}, "count": {"type": "integer"},
                   "low_count": {"type": "integer"}, "total_units": {"type": "integer"}}}),
            true,
            false,
        ),
        d("get_item", "One item by SKU.", item.clone(), true, false),
        d(
            "stock_summary",
            "Units, item count, low-stock count and stock value per category, plus totals.",
            json!({"type": "object", "properties": {"categories": {"type": "array", "items": {"type": "object", "properties": {
                "category": {"type": "string"}, "units": {"type": "integer"}, "items": {"type": "integer"},
                "low": {"type": "integer"}, "value_label": {"type": "string"}}}},
                "totals": {"type": "object"}}}),
            true,
            false,
        ),
        d(
            "recent_movements",
            "The newest stock movements (restock, update, discontinue).",
            json!({"type": "object", "properties": {"rows": {"type": "array"}, "count": {"type": "integer"}}}),
            true,
            false,
        ),
        d(
            "restock_item",
            "Adds 1-500 units to an item (Mutation). Returns {name, before, after}.",
            json!({"type": "object", "properties": {"name": {"type": "string"}, "before": {"type": "integer"}, "after": {"type": "integer"}}}),
            false,
            false,
        ),
        d(
            "update_item",
            "Changes an item's reorder level and/or bin location (Mutation). Returns the item.",
            item,
            false,
            false,
        ),
        d(
            "discontinue_item",
            "Discontinues an item and writes off its stock (Mutation, destructive: the user is asked to confirm).",
            json!({"type": "object", "properties": {"name": {"type": "string"}, "written_off": {"type": "integer"}}}),
            false,
            true,
        ),
    ]
}

/// Names of the tools, for recordings.
pub fn tool_names() -> Vec<String> {
    tool_descriptors().iter().filter_map(|d| d["name"].as_str().map(String::from)).collect()
}
