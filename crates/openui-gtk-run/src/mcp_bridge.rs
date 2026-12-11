//! `openui-gtk-run --mcp`: serves a program's tools from MCP servers the host (the person
//! running the command) chose.
//!
//! - Only tools the program references (`openui_gtk::program_tools`) are registered, and with
//!   `--mcp-allow` only those listed; everything else keeps the runner's "not provided" error.
//! - Each tool is registered with `register_tool_with`: the server's `inputSchema` is the
//!   SDK's argument schema (its JSON Schema subset; other keywords are ignored), the call
//!   site decides the kind (`queries_only` / `mutations_only`, both when the program uses
//!   both), a timeout applies, and destructive tools ([`is_destructive`]) are
//!   `ToolOptions::destructive()`: each call waits for the confirmation dialog
//!   ([`set_confirm_dialog`]), denied unless the person picks "Run".
//! - Calls run on the client's threads; answers come back to the GTK main loop through a
//!   one-shot channel. A call the view gives up on (timeout, a newer fetch, reset) is
//!   cancelled on the server with `notifications/cancelled`.
//! - Two servers offering the same referenced tool is an error (no silent pick).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{
    ConfirmRequest, ConfirmResponder, OpenUiView, ToolCall, ToolError, ToolKind, ToolOptions, ToolResponder,
    program_tools,
};
use serde_json::Value;

use crate::app::is_destructive_name;
use crate::mcp::{self, ClientOptions, McpClient, McpError, McpTool};

/// One `--mcp` server.
#[derive(Clone, Debug, Default)]
pub struct ServerConfig {
    /// Program and arguments (see [`mcp::split_command`]); never run through a shell.
    pub command: Vec<String>,
}

/// Everything `--mcp*` sets.
#[derive(Clone, Debug)]
pub struct BridgeOptions {
    pub servers: Vec<ServerConfig>,
    /// `--mcp-allow a,b`: only these tools (still only when the program references them).
    pub allow: Option<Vec<String>>,
    /// `--mcp-env KEY`: environment variables passed to every server (values never logged).
    pub env: Vec<String>,
    /// `--mcp-timeout SECS`: per call. Default 30 s.
    pub call_timeout: Duration,
    /// Template for every client (connect timeout, message size limit, stderr echo).
    pub client: ClientOptions,
}

impl Default for BridgeOptions {
    fn default() -> Self {
        Self {
            servers: Vec::new(),
            allow: None,
            env: Vec::new(),
            call_timeout: Duration::from_secs(30),
            client: ClientOptions::default(),
        }
    }
}

/// A connected server and the tools it lists.
#[derive(Debug)]
pub struct Server {
    pub client: McpClient,
    pub tools: Vec<McpTool>,
}

/// How one program tool is served.
#[derive(Clone, Debug)]
pub struct Binding {
    pub name: String,
    /// Index into [`McpBridge::servers`].
    pub server: usize,
    pub destructive: bool,
    pub options: ToolOptions,
}

/// The connected servers.
#[derive(Debug)]
pub struct McpBridge {
    servers: Vec<Server>,
    allow: Option<Vec<String>>,
    call_timeout: Duration,
}

/// Whether calls to `tool` need the person's confirmation: `destructiveHint: true` (unless
/// `readOnlyHint: true`), or a name that looks destructive (the exporter's word list,
/// [`crate::app::DESTRUCTIVE_WORDS`]) on a tool not marked read-only.
pub fn is_destructive(tool: &McpTool) -> bool {
    if tool.read_only_hint == Some(true) {
        return false;
    }
    tool.destructive_hint == Some(true) || is_destructive_name(&tool.name)
}

impl McpBridge {
    /// Starts every server, runs the handshake and lists its tools.
    pub fn connect(options: &BridgeOptions) -> Result<Self, McpError> {
        let mut servers = Vec::new();
        for (i, s) in options.servers.iter().enumerate() {
            let mut client_options = options.client.clone();
            client_options.env = options.env.clone();
            // Labels name servers in messages; the same program twice gets `#2`, `#3`, ...
            let base = s
                .command
                .first()
                .map(|p| std::path::Path::new(p).file_name().and_then(|f| f.to_str()).unwrap_or(p).to_string());
            if let Some(base) = base.filter(|_| client_options.label.is_empty()) {
                let taken = |l: &str| servers.iter().any(|x: &Server| x.client.label() == l);
                client_options.label = if taken(&base) { format!("{base}#{}", i + 1) } else { base };
            }
            let client = McpClient::spawn(&s.command, &client_options)?;
            let tools = client.list_tools(client_options.connect_timeout)?;
            servers.push(Server { client, tools });
        }
        Ok(Self { servers, allow: options.allow.clone(), call_timeout: options.call_timeout })
    }

    pub fn servers(&self) -> &[Server] {
        &self.servers
    }

    /// Which program tools are served by which server, with their options. Errors when two
    /// servers offer the same tool the program references.
    pub fn plan(&self, program: &str) -> Result<Vec<Binding>, String> {
        let mut names: Vec<(String, BTreeSet<bool>)> = Vec::new();
        for t in program_tools(program) {
            let is_query = t.kind == ToolKind::Query;
            match names.iter_mut().find(|(n, _)| *n == t.name) {
                Some((_, kinds)) => {
                    kinds.insert(is_query);
                }
                None => names.push((t.name, BTreeSet::from([is_query]))),
            }
        }
        let mut out = Vec::new();
        for (name, kinds) in names {
            if self.allow.as_ref().is_some_and(|a| !a.contains(&name)) {
                continue;
            }
            let offering: Vec<usize> =
                (0..self.servers.len()).filter(|i| self.servers[*i].tools.iter().any(|t| t.name == name)).collect();
            let server = match offering.as_slice() {
                [] => continue,
                [one] => *one,
                many => {
                    let labels: Vec<&str> = many.iter().map(|i| self.servers[*i].client.label()).collect();
                    return Err(format!(
                        "tool \"{name}\" is offered by more than one MCP server ({}); the runner does not pick one. \
                         Remove one --mcp, or use --mcp-allow to leave the tool out",
                        labels.join(", ")
                    ));
                }
            };
            let tool = self.servers[server].tools.iter().find(|t| t.name == name).expect("offered");
            let destructive = is_destructive(tool);
            let mut options = ToolOptions::default().with_timeout(self.call_timeout);
            if let Some(schema) = &tool.input_schema {
                options = options.with_input_schema(schema.clone());
            }
            options = match (kinds.contains(&true), kinds.contains(&false)) {
                (true, false) => options.queries_only(),
                (false, true) => options.mutations_only(),
                _ => options,
            };
            if destructive {
                options = options.destructive();
            }
            out.push(Binding { name, server, destructive, options });
        }
        Ok(out)
    }

    /// Registers `bindings` on `view` and returns the names registered.
    pub fn register(&self, view: &OpenUiView, bindings: &[Binding]) -> Vec<String> {
        let mut done = Vec::new();
        for b in bindings {
            let client = self.servers[b.server].client.clone();
            let name = b.name.clone();
            let handler = move |call: ToolCall, responder: ToolResponder| run_call(&client, &name, call, responder);
            if view.register_tool_with(&b.name, handler, b.options.clone()).is_ok() {
                done.push(b.name.clone());
            }
        }
        done
    }

    /// Shuts every server down (also happens when the last handle is dropped).
    pub fn shutdown(&self) {
        for s in &self.servers {
            s.client.shutdown();
        }
    }
}

fn tool_error(e: McpError) -> ToolError {
    let retryable = matches!(e.code.as_str(), mcp::TIMEOUT | mcp::BUSY);
    ToolError::new(e.code, openui_gtk::redact_secrets(&e.message).into_owned()).retryable(retryable)
}

/// One call: sent from the main thread (never blocks), answered back on the main loop.
fn run_call(client: &McpClient, name: &str, call: ToolCall, responder: ToolResponder) {
    let (tx, rx) = futures_channel::oneshot::channel::<Result<Value, McpError>>();
    let slot = Rc::new(RefCell::new(Some(responder)));
    let id = match client.start_call_tool(name, call.args, move |r| {
        let _ = tx.send(r);
    }) {
        Ok(id) => id,
        Err(e) => {
            if let Some(r) = slot.borrow_mut().take() {
                r.reject(tool_error(e));
            }
            return;
        }
    };
    // The view may give up on the call (timeout, a newer fetch of the same query, reset):
    // tell the server and drop the answer.
    let (watch, c) = (slot.clone(), client.clone());
    glib::timeout_add_local(Duration::from_millis(50), move || {
        let cancelled = match watch.borrow().as_ref() {
            None => return glib::ControlFlow::Break,
            Some(r) => r.is_cancelled(),
        };
        if cancelled {
            watch.borrow_mut().take();
            c.cancel(id, "the screen no longer needs this result");
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    glib::MainContext::default().spawn_local(async move {
        let result = rx.await.unwrap_or_else(|_| Err(McpError::new(mcp::CANCELLED, "the call was cancelled")));
        let Some(r) = slot.borrow_mut().take() else { return };
        match result {
            Ok(v) => r.resolve(Ok(v)),
            Err(e) => r.reject(tool_error(e)),
        }
    });
}

/// Text for a confirmation of `request` (heading, body).
pub fn confirmation_text(request: &ConfirmRequest, server: &str) -> (String, String) {
    let mut args = openui_gtk::redact_secrets(&request.args.to_string()).into_owned();
    if args.chars().count() > 240 {
        args = args.chars().take(240).collect::<String>() + "…";
    }
    (
        format!("Run {}?", request.tool),
        format!(
            "The screen asks the MCP server {server} to run \"{}\", a tool marked destructive, with {args}.",
            request.tool
        ),
    )
}

/// Asks the person before every destructive call with a modal dialog over the view's window.
/// "Cancel" is the default button; closing the dialog or pressing Escape denies.
pub fn set_confirm_dialog(view: &OpenUiView, bridge: &McpBridge, bindings: &[Binding]) {
    let labels: Vec<(String, String)> =
        bindings.iter().map(|b| (b.name.clone(), bridge.servers[b.server].client.label().to_string())).collect();
    let widget = view.widget().downgrade();
    view.set_confirm_handler(move |request: ConfirmRequest, responder: ConfirmResponder| {
        let server = labels.iter().find(|(n, _)| *n == request.tool).map(|(_, l)| l.as_str()).unwrap_or("?");
        let (heading, body) = confirmation_text(&request, server);
        let parent = widget.upgrade().and_then(|w| w.root()).and_then(|r| r.downcast::<gtk::Window>().ok());
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(heading)
            .detail(body)
            .buttons(["Cancel", "Run"])
            .cancel_button(0)
            .default_button(0)
            .build();
        let responder = RefCell::new(Some(responder));
        dialog.choose(parent.as_ref(), gtk::gio::Cancellable::NONE, move |answer| {
            if let Some(r) = responder.borrow_mut().take() {
                if answer == Ok(1) { r.approve() } else { r.deny() }
            }
        });
    });
}
