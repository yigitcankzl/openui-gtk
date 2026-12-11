//! "Export as Rust app": a ready Cargo project from an OpenUI Lang program.
//!
//! The project is produced from fixed templates. Text that comes from the program (the program
//! itself, tool names, argument keys, the title, placeholder JSON) reaches the Rust sources only
//! as escaped string literals ([`rust_string_literal`]) or as identifiers rebuilt from
//! `[a-z0-9_]` ([`ident`]); it is never pasted into code. The generated app depends on
//! `openui-gtk` and `serde_json` only.
//!
//! Files: `Cargo.toml`, `src/main.rs` (window + embedded program + `--check`), `src/tools.rs`
//! (one typed stub per tool), `README.md`, `.gitignore`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use openui_gtk::{ProgramTool, ToolKind, program_tools};
use serde_json::Value;

use crate::oui::Header;

/// Where the generated `Cargo.toml` gets `openui-gtk` from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SdkDependency {
    /// A local checkout's `crates/openui-gtk` directory.
    Path(PathBuf),
    /// A git repository (and optional tag).
    Git { url: String, tag: Option<String> },
}

/// Placeholder used when no local checkout is known (documented in the generated README).
pub const GIT_PLACEHOLDER_URL: &str = "https://example.invalid/REPLACE-WITH/openui-gtk.git";

/// The SDK this binary was built from: `$OPENUI_GTK_SDK_PATH` if set, else the checkout this
/// crate was compiled in (when it still exists), else a git dependency to fill in.
pub fn default_sdk() -> SdkDependency {
    if let Some(p) = std::env::var_os("OPENUI_GTK_SDK_PATH") {
        return SdkDependency::Path(PathBuf::from(p));
    }
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../openui-gtk");
    match here.canonicalize() {
        Ok(p) if p.join("Cargo.toml").is_file() => SdkDependency::Path(p),
        _ => {
            SdkDependency::Git { url: GIT_PLACEHOLDER_URL.into(), tag: Some(format!("v{}", env!("CARGO_PKG_VERSION"))) }
        }
    }
}

/// Options for [`generate`].
#[derive(Clone, Debug)]
pub struct AppOptions {
    /// Cargo package name (sanitized with [`crate_name`]).
    pub name: String,
    /// Window title.
    pub title: String,
    pub sdk: SdkDependency,
    /// Provenance shown in the README.
    pub header: Option<Header>,
}

/// One generated file, relative to the project directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedFile {
    pub path: &'static str,
    pub contents: String,
}

const RUST_KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate", "do", "dyn", "else",
    "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro", "match", "mod",
    "move", "mut", "override", "priv", "pub", "ref", "return", "self", "static", "struct", "super", "trait", "true",
    "try", "type", "typeof", "union", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Names the templates use in `tools.rs`; stubs never take them.
const RESERVED_FNS: &[&str] =
    &["register", "set_confirm_dialog", "placeholder", "str_arg", "num_arg", "bool_arg", "any_arg", "main"];

/// Words that make a mutation look destructive (it then needs the user's confirmation).
pub const DESTRUCTIVE_WORDS: &[&str] = &[
    "archive",
    "ban",
    "cancel",
    "clear",
    "close",
    "deactivate",
    "delete",
    "destroy",
    "disable",
    "discard",
    "discontinue",
    "drop",
    "erase",
    "kill",
    "purge",
    "remove",
    "reset",
    "revoke",
    "terminate",
    "truncate",
    "uninstall",
    "unpublish",
    "unsubscribe",
    "void",
    "wipe",
    "write_off",
];

/// The lowercase words of a tool name (`discontinueItem`, `discontinue-item` → `discontinue`, `item`).
fn words(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        cur.extend(c.to_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Whether a mutation tool's name looks destructive (any word in [`DESTRUCTIVE_WORDS`]).
pub fn is_destructive_name(name: &str) -> bool {
    let w = words(name);
    let joined = w.join("_");
    DESTRUCTIVE_WORDS.iter().any(|d| w.iter().any(|x| x == d) || (d.contains('_') && joined.contains(d)))
}

/// A Rust identifier (snake case, `[a-z0-9_]`) for any text: never a keyword, never starting
/// with a digit, never empty.
pub fn ident(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('_') {
            s.push('_');
        }
    }
    let mut s = s.trim_matches('_').to_string();
    if s.is_empty() {
        s = "arg".into();
    }
    if s.as_bytes()[0].is_ascii_digit() {
        s = format!("n_{s}");
    }
    if RUST_KEYWORDS.contains(&s.as_str()) {
        s.push('_');
    }
    s
}

fn camel(snake: &str) -> String {
    snake
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect()
}

fn unique(base: String, taken: &mut Vec<String>) -> String {
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{base}_{n}");
        n += 1;
    }
    taken.push(name.clone());
    name
}

/// A Cargo package name for any text (`[a-z0-9-]`, starts with a letter).
pub fn crate_name(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') {
            s.push('-');
        }
    }
    let mut s = s.trim_matches('-').to_string();
    if s.is_empty() {
        s = "openui-app".into();
    }
    if !s.as_bytes()[0].is_ascii_alphabetic() {
        s = format!("app-{s}");
    }
    if matches!(s.as_str(), "openui-gtk" | "serde-json" | "serde" | "gtk" | "gtk4" | "test" | "std" | "core") {
        s.push_str("-app");
    }
    s.truncate(64);
    s.trim_end_matches('-').to_string()
}

/// `text` as a Rust string literal that evaluates to exactly `text`: a raw string with enough
/// `#`s when that is possible (readable, multi-line), else an escaped string. Carriage returns
/// and other control characters (which raw strings cannot carry faithfully) force the escaped form.
pub fn rust_string_literal(text: &str) -> String {
    if text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return format!("{text:?}");
    }
    if !text.contains(['"', '\\']) {
        return format!("\"{text}\"");
    }
    let mut longest = 0;
    let bytes = text.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'"' {
            let run = bytes[i + 1..].iter().take_while(|c| **c == b'#').count();
            longest = longest.max(run);
        }
    }
    let hashes = "#".repeat(longest + 1);
    format!("r{hashes}\"{text}\"{hashes}")
}

/// `text` as a TOML basic string.
fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A tool as the generated code sees it: kinds merged by name.
struct Stub {
    name: String,
    query: bool,
    mutation: bool,
    statements: Vec<String>,
    args: Vec<(String, Option<Value>)>,
    defaults: Option<Value>,
    fn_name: String,
    struct_name: String,
    const_name: String,
    fields: Vec<(String, String, ArgType)>, // (field, key, type)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArgType {
    Str,
    Num,
    Bool,
    Any,
}

impl ArgType {
    fn of(sample: Option<&Value>) -> ArgType {
        match sample {
            Some(Value::String(_)) => ArgType::Str,
            Some(Value::Number(_)) => ArgType::Num,
            Some(Value::Bool(_)) => ArgType::Bool,
            _ => ArgType::Any,
        }
    }
    fn rust(self) -> &'static str {
        match self {
            ArgType::Str => "String",
            ArgType::Num => "f64",
            ArgType::Bool => "bool",
            ArgType::Any => "Value",
        }
    }
    fn getter(self) -> &'static str {
        match self {
            ArgType::Str => "str_arg",
            ArgType::Num => "num_arg",
            ArgType::Bool => "bool_arg",
            ArgType::Any => "any_arg",
        }
    }
}

impl Stub {
    fn destructive(&self) -> bool {
        self.mutation && !self.query && is_destructive_name(&self.name)
    }
    fn kind_label(&self) -> &'static str {
        match (self.query, self.mutation) {
            (true, true) => "query and mutation",
            (true, false) => "query",
            _ => "mutation",
        }
    }
    fn placeholder(&self) -> Value {
        if self.query {
            self.defaults.clone().unwrap_or_else(|| Value::Object(Default::default()))
        } else {
            serde_json::json!({ "ok": true })
        }
    }
}

fn stubs(tools: &[ProgramTool]) -> Vec<Stub> {
    let mut out: Vec<Stub> = Vec::new();
    for t in tools {
        let stub = match out.iter_mut().position(|s| s.name == t.name) {
            Some(i) => &mut out[i],
            None => {
                out.push(Stub {
                    name: t.name.clone(),
                    query: false,
                    mutation: false,
                    statements: Vec::new(),
                    args: Vec::new(),
                    defaults: None,
                    fn_name: String::new(),
                    struct_name: String::new(),
                    const_name: String::new(),
                    fields: Vec::new(),
                });
                out.last_mut().unwrap()
            }
        };
        match t.kind {
            ToolKind::Query => stub.query = true,
            _ => stub.mutation = true,
        }
        stub.statements.extend(t.statements.iter().cloned());
        if stub.defaults.is_none() {
            stub.defaults = t.defaults.clone();
        }
        for a in &t.args {
            match stub.args.iter_mut().find(|(k, _)| *k == a.key) {
                Some((_, s)) if s.is_none() => *s = a.sample.clone(),
                Some(_) => {}
                None => stub.args.push((a.key.clone(), a.sample.clone())),
            }
        }
    }
    let mut fns: Vec<String> = RESERVED_FNS.iter().map(|s| s.to_string()).collect();
    for s in &mut out {
        s.fn_name = unique(ident(&s.name), &mut fns);
        s.struct_name = format!("{}Args", camel(&s.fn_name));
        s.const_name = format!("{}_PLACEHOLDER", s.fn_name.to_ascii_uppercase());
        let mut taken = Vec::new();
        s.fields = s
            .args
            .iter()
            .map(|(k, sample)| (unique(ident(k), &mut taken), k.clone(), ArgType::of(sample.as_ref())))
            .collect();
    }
    out
}

/// The generated project for `program`.
pub fn generate(program: &str, options: &AppOptions) -> Vec<GeneratedFile> {
    let name = crate_name(&options.name);
    let stubs = stubs(&program_tools(program));
    vec![
        GeneratedFile { path: "Cargo.toml", contents: cargo_toml(&name, &options.sdk) },
        GeneratedFile { path: "src/main.rs", contents: main_rs(&name, &options.title, program) },
        GeneratedFile { path: "src/tools.rs", contents: tools_rs(&stubs) },
        GeneratedFile { path: "README.md", contents: readme(&name, options, &stubs) },
        GeneratedFile { path: ".gitignore", contents: "/target\n".into() },
    ]
}

/// Writes [`generate`]'s files into `dir`, which must not exist or be empty (nothing is
/// overwritten). Returns the written paths.
pub fn write(dir: &Path, program: &str, options: &AppOptions) -> std::io::Result<Vec<PathBuf>> {
    if dir.exists() && std::fs::read_dir(dir)?.next().is_some() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} exists and is not empty; choose a new folder", dir.display()),
        ));
    }
    let mut written = Vec::new();
    for f in generate(program, options) {
        let path = dir.join(f.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, f.contents)?;
        written.push(path);
    }
    Ok(written)
}

fn cargo_toml(name: &str, sdk: &SdkDependency) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let dep = match sdk {
        SdkDependency::Path(p) => format!(
            "# A local openui-gtk checkout (set by the exporter). To use git instead, replace the line with:\n\
             # openui-gtk = {{ git = \"<repository URL>\", tag = \"v{version}\" }}\n\
             openui-gtk = {{ path = {} }}",
            toml_string(&p.to_string_lossy())
        ),
        SdkDependency::Git { url, tag } => format!(
            "# Replace the URL with the openui-gtk repository (or use `path = \"/path/to/openui-gtk/crates/openui-gtk\"`).\n\
             openui-gtk = {{ git = {}{} }}",
            toml_string(url),
            tag.as_ref().map(|t| format!(", tag = {}", toml_string(t))).unwrap_or_default()
        ),
    };
    format!(
        r#"[package]
name = "{name}"
version = "0.1.0"
edition = "2024"
rust-version = "1.92"
publish = false
description = "A native GTK4 app exported from an OpenUI Lang program (openui-gtk {version})."

[dependencies]
{dep}
serde_json = "1"

# Dependencies (GTK bindings, the OpenUI runtime) build with light optimisation, as in the
# openui-gtk repository; the app itself stays a fast debug build.
[profile.dev.package."*"]
opt-level = 1

# A standalone project, even when it is placed inside another Cargo workspace.
[workspace]
"#
    )
}

fn main_rs(name: &str, title: &str, program: &str) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let app_id = format!("dev.openui.gtk.export.{}", name.replace('-', "_"));
    let title = rust_string_literal(title);
    let program = rust_string_literal(program);
    format!(
        r#"//! A native GTK4 app showing one OpenUI Lang screen, exported with openui-gtk {version}.
//!
//! - `cargo run` opens the window.
//! - `cargo run -- --check` opens it, waits until it has rendered and the tool calls settled,
//!   prints a one-line JSON summary and exits (0 = rendered). Headless: `xvfb-run -a cargo run -- --check`.
//!
//! The screen is the `PROGRAM` string below; the host tools it calls are stubs in `src/tools.rs`.

mod tools;

use std::cell::Cell;
use std::rc::Rc;
use std::time::{{Duration, Instant}};

use openui_gtk::gtk::{{self, gio, glib, prelude::*}};
use openui_gtk::{{Library, OpenUiView, Severity, ViewOptions}};

/// The window title.
const TITLE: &str = {title};

/// The GApplication id.
const APP_ID: &str = "{app_id}";

/// The OpenUI Lang program, exported verbatim. It is data: openui-gtk parses and renders it
/// into native widgets at run time; nothing in it is compiled or executed as Rust.
const PROGRAM: &str = {program};

fn main() -> glib::ExitCode {{
    let check = std::env::args().skip(1).any(|a| a == "--check");
    let ok = Rc::new(Cell::new(!check));
    let app = gtk::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::NON_UNIQUE).build();
    let result = ok.clone();
    app.connect_activate(move |app| {{
        let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
        tools::register(&view);
        if let Err(e) = view.set_program(PROGRAM) {{
            eprintln!("the program was refused: {{e}}");
        }}
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&view.widget())
            .build();
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(TITLE)
            .default_width(1100)
            .default_height(800)
            .child(&scroller)
            .build();
        tools::set_confirm_dialog(&view, &window);
        window.present();
        if check {{
            run_check(app, &window, &view, result.clone());
        }}
        // The window keeps the view (and its tool handlers) alive until it closes.
        window.connect_close_request(move |_| {{
            let _ = &view;
            glib::Propagation::Proceed
        }});
    }});
    // GTK does not see this app's own flags.
    let status = app.run_with_args(&std::env::args().take(1).collect::<Vec<_>>());
    if ok.get() {{ status }} else {{ glib::ExitCode::FAILURE }}
}}

/// `--check`: wait (at most 10 s) for a rendered, mapped window with no tool call in flight,
/// print a JSON summary, quit.
fn run_check(app: &gtk::Application, window: &gtk::ApplicationWindow, view: &OpenUiView, ok: Rc<Cell<bool>>) {{
    let (app, window, view) = (app.clone(), window.clone(), view.clone());
    let start = Instant::now();
    glib::timeout_add_local(Duration::from_millis(50), move || {{
        let settled = view.render_tree().is_some() && !view.render_scheduled() && view.pending_tool_calls() == 0;
        if !(settled && window.is_mapped()) && start.elapsed() < Duration::from_secs(10) {{
            return glib::ControlFlow::Continue;
        }}
        let tree = view.render_tree();
        let diagnostics = view.diagnostics();
        let errors: Vec<String> = diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| format!("{{}}: {{}}", d.code, d.message))
            .collect();
        let rendered = tree.is_some() && window.is_mapped() && view.widget().has_css_class("openui-view");
        let summary = serde_json::json!({{
            "window": window.title().map(|t| t.to_string()),
            "mapped": window.is_mapped(),
            "root_widget": view.widget().css_name().to_string(),
            "root_widget_is_view": view.widget().has_css_class("openui-view"),
            "root_component": tree.as_ref().map(|t| t.component.clone()),
            "mounted_widgets": view.mounted_count(),
            "program_bytes": PROGRAM.len(),
            "errors": errors,
        }});
        println!("{{summary}}");
        ok.set(rendered);
        app.quit();
        glib::ControlFlow::Break
    }});
}}
"#
    )
}

fn tools_rs(stubs: &[Stub]) -> String {
    let mut regs = String::new();
    let mut body = String::new();
    let mut used = [false; 4];
    for s in stubs {
        let name_lit = rust_string_literal(&s.name);
        let options = if s.destructive() {
            "ToolOptions::default().destructive()"
        } else if s.query && !s.mutation {
            "ToolOptions::default().queries_only()"
        } else if s.mutation && !s.query {
            "ToolOptions::default().mutations_only()"
        } else {
            "ToolOptions::default()"
        };
        let _ = write!(
            regs,
            "    view.register_tool_with(\n        {name_lit},\n        sync_tool(|call| {f}({st}::from_json(&call.args))),\n        {options},\n    )\n    .expect(\"tool registration\");\n",
            f = s.fn_name,
            st = s.struct_name,
        );
        let name_doc = format!("{:?}", s.name);
        let statements: Vec<String> = s.statements.iter().map(|x| format!("{x:?}")).collect();
        let _ = writeln!(body, "/// Arguments of the {name_doc} {} as the program passes them.", s.kind_label());
        body.push_str("#[derive(Debug, Default)]\n");
        body.push_str("#[allow(dead_code)] // TODO: connect your data (read these fields in the handler below).\n");
        let _ = writeln!(body, "pub struct {} {{", s.struct_name);
        for (field, key, ty) in &s.fields {
            let _ = writeln!(body, "    /// Key {:?}.", key);
            let _ = writeln!(body, "    pub {field}: {},", ty.rust());
        }
        body.push_str("}\n\n");
        let _ = writeln!(body, "impl {} {{", s.struct_name);
        body.push_str("    fn from_json(args: &Value) -> Self {\n");
        if s.fields.is_empty() {
            body.push_str("        let _ = args;\n        Self::default()\n");
        } else {
            body.push_str("        Self {\n");
            for (field, key, ty) in &s.fields {
                used[*ty as usize] = true;
                let _ = writeln!(body, "            {field}: {}(args, {}),", ty.getter(), rust_string_literal(key));
            }
            body.push_str("        }\n");
        }
        body.push_str("    }\n}\n\n");
        let placeholder = serde_json::to_string(&s.placeholder()).unwrap_or_else(|_| "{}".into());
        let what = if s.query {
            "the defaults the program declared for it, so the screen renders as it does before data arrives"
        } else {
            "`{\"ok\": true}`"
        };
        let _ = writeln!(body, "/// Placeholder result of the {name_doc} tool: {what}.");
        let _ = writeln!(body, "const {}: &str = {};\n", s.const_name, rust_string_literal(&placeholder));
        let _ = writeln!(
            body,
            "/// The {name_doc} {} (called by statement{} {}).",
            s.kind_label(),
            if statements.len() == 1 { "" } else { "s" },
            statements.join(", ")
        );
        if s.destructive() {
            body.push_str(
                "/// Registered as destructive: every call first asks the user (see `set_confirm_dialog`).\n",
            );
        }
        let _ = writeln!(body, "fn {}(args: {}) -> Result<Value, String> {{", s.fn_name, s.struct_name);
        body.push_str("    // TODO: connect your data. Replace this placeholder with a call to your database or\n");
        body.push_str("    // service and return its JSON (or Err(message) to show an error in the screen).\n");
        body.push_str("    let _ = args;\n");
        let _ = writeln!(body, "    Ok(placeholder({}))", s.const_name);
        body.push_str("}\n\n");
    }
    if stubs.is_empty() {
        regs.push_str("    // The program calls no host tools.\n    let _ = view;\n");
    }
    let mut helpers = String::from(
        "/// Parses a placeholder constant (always valid JSON; `null` if edited into something else).\n\
         fn placeholder(json: &str) -> Value {\n    serde_json::from_str(json).unwrap_or(Value::Null)\n}\n",
    );
    let getters = [
        (
            ArgType::Str,
            "/// A string argument (numbers and booleans as text; empty when missing).\nfn str_arg(args: &Value, key: &str) -> String {\n    match args.get(key) {\n        Some(Value::String(s)) => s.clone(),\n        Some(Value::Null) | None => String::new(),\n        Some(other) => other.to_string(),\n    }\n}\n",
        ),
        (
            ArgType::Num,
            "/// A number argument (0 when missing or not a number).\nfn num_arg(args: &Value, key: &str) -> f64 {\n    args.get(key).and_then(Value::as_f64).unwrap_or_default()\n}\n",
        ),
        (
            ArgType::Bool,
            "/// A boolean argument (false when missing).\nfn bool_arg(args: &Value, key: &str) -> bool {\n    args.get(key).and_then(Value::as_bool).unwrap_or_default()\n}\n",
        ),
        (
            ArgType::Any,
            "/// An argument of any JSON type (null when missing).\nfn any_arg(args: &Value, key: &str) -> Value {\n    args.get(key).cloned().unwrap_or(Value::Null)\n}\n",
        ),
    ];
    for (ty, code) in getters {
        if used[ty as usize] {
            helpers.push('\n');
            helpers.push_str(code);
        }
    }
    let destructive: Vec<String> = stubs.iter().filter(|s| s.destructive()).map(|s| format!("{:?}", s.name)).collect();
    format!(
        r#"//! The host tools the program calls: one typed stub each, generated from the program's
//! `Query`/`Mutation` call sites. Every stub answers with a documented placeholder so the screen
//! works out of the box; replace the bodies with calls to your data.
//!
//! Destructive-looking mutations ({destructive}) are registered with
//! `ToolOptions::destructive()`: each call waits for the dialog in `set_confirm_dialog`.

use openui_gtk::gtk::{{self, gio, prelude::*}};
use openui_gtk::{{ConfirmRequest, ConfirmResponder, OpenUiView, ToolOptions, sync_tool}};
use serde_json::Value;

/// Registers every tool the program calls (unregistered tools never run).
pub fn register(view: &OpenUiView) {{
{regs}}}

/// Asks the user before a destructive tool runs (Cancel is the default; closing denies).
pub fn set_confirm_dialog(view: &OpenUiView, window: &gtk::ApplicationWindow) {{
    let window = window.downgrade();
    view.set_confirm_handler(move |request: ConfirmRequest, responder: ConfirmResponder| {{
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(format!("Run {{}}?", request.tool))
            .detail(format!("The screen asks to run {{}} with {{}}.", request.tool, request.args))
            .buttons(["Cancel", "Run"])
            .cancel_button(0)
            .default_button(0)
            .build();
        dialog.choose(window.upgrade().as_ref(), None::<&gio::Cancellable>, move |answer| {{
            if matches!(answer, Ok(1)) {{ responder.approve() }} else {{ responder.deny() }}
        }});
    }});
}}

{body}{helpers}"#,
        destructive = if destructive.is_empty() { "none in this program".to_string() } else { destructive.join(", ") },
    )
}

fn readme(name: &str, options: &AppOptions, stubs: &[Stub]) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let mut provenance = String::new();
    if let Some(h) = &options.header {
        for (k, v) in [("Source", &h.source), ("Generated by", &h.generated_by), ("Date", &h.date)] {
            if let Some(v) = v {
                let _ = writeln!(provenance, "- {k}: {}", md(v));
            }
        }
    }
    let mut table = String::new();
    if stubs.is_empty() {
        table.push_str("The program calls no host tools.\n");
    } else {
        table.push_str(
            "| Tool | Kind | Arguments | Placeholder answer | Confirmation |\n| --- | --- | --- | --- | --- |\n",
        );
        for s in stubs {
            let args: Vec<String> = s
                .fields
                .iter()
                .map(|(f, k, t)| {
                    format!(
                        "`{}` ({})",
                        md(k),
                        if f == k { t.rust().to_string() } else { format!("{}, field `{f}`", t.rust()) }
                    )
                })
                .collect();
            let _ = writeln!(
                table,
                "| `{}` (fn `{}`) | {} | {} | `{}` | {} |",
                md(&s.name),
                s.fn_name,
                s.kind_label(),
                if args.is_empty() { "none".into() } else { args.join(", ") },
                md(&serde_json::to_string(&s.placeholder()).unwrap_or_default()),
                if s.destructive() { "asks first (destructive)" } else { "no" }
            );
        }
    }
    let dep = match &options.sdk {
        SdkDependency::Path(p) => format!(
            "`Cargo.toml` points at the local openui-gtk checkout `{}`. To build elsewhere, change it to a\n\
             git dependency: `openui-gtk = {{ git = \"<repository URL>\", tag = \"v{version}\" }}`.",
            md(&p.to_string_lossy())
        ),
        SdkDependency::Git { .. } => "`Cargo.toml` uses a git dependency on openui-gtk: replace the placeholder URL with\n\
             the repository, or use a local checkout: `openui-gtk = { path = \"/path/to/openui-gtk/crates/openui-gtk\" }`."
            .to_string(),
    };
    format!(
        r#"# {title}

A native GTK4 app generated from an OpenUI Lang program by openui-gtk {version} ("Export as Rust app").
No browser, no WebView: the program is rendered into GTK widgets by the openui-gtk SDK.

{provenance}
## Run

Needs Rust 1.92+ and the GTK 4.14 / libadwaita 1.5 development packages (Ubuntu 24.04:
`sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev`).

```bash
cargo run                           # opens the window
xvfb-run -a cargo run -- --check    # headless smoke check: prints a JSON summary, exit 0 = rendered
```

## Connect your data

The screen calls these host tools. Each is a typed stub in `src/tools.rs` that answers with a
placeholder; replace the body (marked `TODO: connect your data`) with your database or service
call and return JSON in the shape the program reads.

{table}
Only registered tools ever run. Mutations whose names look destructive are registered with
`ToolOptions::destructive()` and ask the user first (`set_confirm_dialog` in `src/tools.rs`).

No code at all: if an MCP server already offers these tools, the runner can serve them
without this project. Save the program as a `.oui` file and run
`openui-gtk-run screen.oui --mcp "your-mcp-server --its-args"` (stdio; only the tools the
screen calls are exposed; destructive ones ask first).

## Change the screen

The program is the `PROGRAM` string in `src/main.rs` (OpenUI Lang, not Rust: it is parsed and
rendered at run time). Edit it, or replace it with another export. If you add a `Query` or
`Mutation` for a new tool, register it in `src/tools.rs`.

## Dependency

{dep}

Package name: `{name}`.
"#,
        title = md(&options.title),
    )
}

/// Text for Markdown: one line, no table or code breakers.
fn md(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '|' => '/',
            '`' => '\'',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_safe() {
        assert_eq!(ident("list_items"), "list_items");
        assert_eq!(ident("type"), "type_");
        assert_eq!(ident("self"), "self_");
        assert_eq!(ident("1st"), "n_1st");
        assert_eq!(ident("ünï-côde"), "n_c_de"); // non-ASCII collapses to '_'
        assert_eq!(ident("__"), "arg");
        assert_eq!(ident("a\nb\"c"), "a_b_c");
        assert_eq!(camel("list_items"), "ListItems");
        assert_eq!(crate_name("Inventory: Restock board!"), "inventory-restock-board");
        assert_eq!(crate_name("42"), "app-42");
        assert_eq!(crate_name("openui-gtk"), "openui-gtk-app");
    }

    #[test]
    fn destructive_names() {
        for n in ["discontinue_item", "close_issue", "deleteUser", "remove-tag", "wipe", "write_off_stock"] {
            assert!(is_destructive_name(n), "{n}");
        }
        for n in ["list_items", "update_item", "restock_item", "add_comment", "closet_inventory", "get_issue"] {
            assert!(!is_destructive_name(n), "{n}");
        }
    }

    #[test]
    fn literal_forms() {
        assert_eq!(rust_string_literal("a"), "\"a\"");
        assert_eq!(rust_string_literal("back\\slash"), "r#\"back\\slash\"#");
        assert_eq!(rust_string_literal("say \"#hi\"#"), "r##\"say \"#hi\"#\"##");
        assert_eq!(rust_string_literal("x\r\ny"), "\"x\\r\\ny\"");
    }
}
