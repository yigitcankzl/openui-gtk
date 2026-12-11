//! `inventory-mcp`: the warehouse demo database as a Model Context Protocol server (stdio).
//!
//! ```text
//! inventory-mcp                 # $XDG_DATA_HOME/openui-gtk/inventory-demo.sqlite (seeded when new)
//! inventory-mcp --db FILE       # another demo database file
//! ```
//!
//! It offers the inventory tools (`list_items`, `get_item`, `stock_summary`,
//! `recent_movements`, `restock_item`, `update_item`, `discontinue_item`) with their input and
//! output schemas and `readOnlyHint` / `destructiveHint` annotations (`discontinue_item` is
//! destructive). Results carry `structuredContent` plus the same JSON as text. A failed tool
//! (unknown SKU, quantity out of range, ...) answers `isError: true` with the message.
//!
//! Newline-delimited JSON-RPC 2.0 on stdin/stdout, one request at a time; logs go to stderr.
//! It is a demo for `openui-gtk-run --mcp`, not a general-purpose server.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use inventory::Inventory;
use serde_json::{Value, json};

const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("usage: inventory-mcp [--db FILE]   (an MCP server on stdin/stdout)");
        return;
    }
    if args.iter().any(|a| a == "--version") {
        println!("inventory-mcp {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let path = match args.iter().position(|a| a == "--db") {
        Some(i) => match args.get(i + 1) {
            Some(p) => PathBuf::from(p),
            None => {
                eprintln!("inventory-mcp: --db needs a file");
                std::process::exit(2);
            }
        },
        None => inventory::db::default_path(),
    };
    let mut inv = match Inventory::open(&path) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("inventory-mcp: cannot open {}: {e}", path.display());
            std::process::exit(1);
        }
    };
    eprintln!("inventory-mcp: serving {}", path.display());
    let tools: Vec<Value> = inventory::tool_descriptors();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(&mut inv, &tools, &msg),
            Err(e) => Some(error(&Value::Null, -32700, &format!("Parse error: {e}"))),
        };
        if let Some(reply) = reply
            && writeln!(out, "{reply}").and_then(|_| out.flush()).is_err()
        {
            break;
        }
    }
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// The answer to one message (`None` for notifications).
fn handle(inv: &mut Inventory, tools: &[Value], msg: &Value) -> Option<Value> {
    let method = msg.get("method").and_then(Value::as_str)?;
    let id = msg.get("id").filter(|i| !i.is_null())?.clone();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let version = if VERSIONS.contains(&asked) { asked } else { "2025-06-18" };
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "inventory-mcp", "title": "Warehouse inventory (demo)", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "A synthetic warehouse demo database. Read tools are read-only; discontinue_item writes off stock.",
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools.iter().map(describe).collect::<Vec<_>>()}),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            if !tools.iter().any(|t| t["name"] == name) {
                return Some(error(&id, -32602, &format!("Unknown tool: {name}")));
            }
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if !args.is_object() {
                return Some(error(&id, -32602, "arguments must be an object"));
            }
            match inventory::call_tool(inv, name, &args) {
                Ok(v) => {
                    json!({"content": [{"type": "text", "text": v.to_string()}], "structuredContent": v, "isError": false})
                }
                Err(e) => json!({"content": [{"type": "text", "text": e.message}], "isError": true}),
            }
        }
        _ => return Some(error(&id, -32601, &format!("Method not found: {method}"))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// A tool descriptor in MCP form (titles added, annotations kept).
fn describe(d: &Value) -> Value {
    let name = d["name"].as_str().unwrap_or("");
    let title: String = name
        .split('_')
        .enumerate()
        .map(|(i, w)| {
            let mut c = w.chars();
            match (i, c.next()) {
                (0, Some(f)) => f.to_uppercase().chain(c).collect(),
                (_, Some(f)) => std::iter::once(f).chain(c).collect(),
                _ => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut annotations = d["annotations"].clone();
    annotations["title"] = json!(title);
    if annotations["readOnlyHint"] == json!(true) {
        annotations["idempotentHint"] = json!(true);
    }
    annotations["openWorldHint"] = json!(false);
    json!({
        "name": name,
        "title": title,
        "description": d["description"],
        "inputSchema": d["inputSchema"],
        "outputSchema": d["outputSchema"],
        "annotations": annotations,
    })
}
