//! Export and use: run an OpenUI Lang program as its own native window, or turn it into a
//! ready Cargo project.
//!
//! - [`oui`]: the `.oui` program file (program text + optional provenance header).
//! - [`runner`]: the `openui-gtk-run` window content (public SDK only; tools the program calls
//!   but this host does not provide fail with a clear `tool-not-provided` diagnostic).
//! - [`app`]: "Export as Rust app", a template-based project generator.
//! - [`desktop`]: an optional `.desktop` launcher for a `.oui` file.
//! - [`mcp`]: a minimal MCP client (stdio, JSON-RPC 2.0; no GTK).
//! - [`mcp_bridge`]: `--mcp`, serving the program's tools from MCP servers through the SDK's
//!   tool policy (schemas, kinds, timeouts, destructive confirmation).
//!
//! The binary `openui-gtk-run` (see `src/main.rs`) drives these from the command line; the
//! Workbench's Export menu uses the same functions.

pub mod app;
pub mod desktop;
pub mod mcp;
pub mod mcp_bridge;
pub mod oui;
pub mod runner;

/// The `generated-by` value for files this crate writes from `tool` (e.g. `openui-gtk-demo`).
pub fn generated_by(tool: &str, what: &str) -> String {
    format!("{tool} {} ({what})", env!("CARGO_PKG_VERSION"))
}

/// The `tools` header entries for `program`: `name (query)` / `name (mutation)`.
pub fn tool_list(program: &str) -> Vec<String> {
    openui_gtk::program_tools(program)
        .into_iter()
        .map(|t| format!("{} ({})", t.name, if t.kind == openui_gtk::ToolKind::Query { "query" } else { "mutation" }))
        .collect()
}

/// Today's date (UTC) as `YYYY-MM-DD`.
pub fn today() -> String {
    gtk::glib::DateTime::now_utc()
        .ok()
        .and_then(|d| d.format("%Y-%m-%d").ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}
