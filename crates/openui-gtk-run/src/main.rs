//! `openui-gtk-run`: open an exported OpenUI Lang program (`.oui`) as its own native window.
//!
//! ```text
//! openui-gtk-run screen.oui                     open it in a window
//! openui-gtk-run --title "Stock" screen.oui     with another window title
//! openui-gtk-run --export-app DIR screen.oui    write a ready Cargo project to DIR and exit
//! openui-gtk-run --desktop screen.oui           add a launcher to ~/.local/share/applications and exit
//! openui-gtk-run --dump-tree OUT screen.oui     render once, write the render tree to OUT, print
//!                                               a JSON summary, exit (tests, CI)
//! openui-gtk-run --screenshot OUT.png screen.oui  render once, save the window as PNG, exit
//!
//! openui-gtk-run screen.oui --mcp "inventory-mcp --db stock.sqlite"
//!     serve the program's tools from an MCP server (stdio; repeatable for several servers)
//!     --mcp-allow a,b     only these tools (default: every tool the program references)
//!     --mcp-env KEY       pass this environment variable to the servers (repeatable)
//!     --mcp-timeout SECS  per tool call (default 30)
//! ```
//!
//! Tools no MCP server provides are not provided by this host: the screen renders with the
//! program's declared defaults and calling such a tool shows a "not provided" error and banner.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use openui_gtk_run::mcp_bridge::{self, BridgeOptions, McpBridge, ServerConfig};
use openui_gtk_run::{app, desktop, mcp, oui, runner};

const USAGE: &str =
    "usage: openui-gtk-run [--title TITLE] [--export-app DIR | --desktop | --dump-tree OUT | --screenshot OUT.png]
       [--mcp \"COMMAND [ARGS]\" ... [--mcp-allow TOOL,TOOL] [--mcp-env KEY ...] [--mcp-timeout SECS]] FILE.oui";

struct Args {
    file: PathBuf,
    title: Option<String>,
    export_app: Option<PathBuf>,
    desktop: bool,
    dump_tree: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    mcp: BridgeOptions,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let (mut file, mut title, mut export_app, mut desktop, mut dump_tree, mut screenshot) =
        (None, None, None, false, None, None);
    let mut mcp = BridgeOptions::default();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => return Err(String::new()),
            "--version" => {
                println!("openui-gtk-run {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--title" => title = Some(it.next().ok_or("--title needs a value")?),
            "--export-app" => export_app = Some(PathBuf::from(it.next().ok_or("--export-app needs a directory")?)),
            "--dump-tree" => dump_tree = Some(PathBuf::from(it.next().ok_or("--dump-tree needs a file")?)),
            "--screenshot" => screenshot = Some(PathBuf::from(it.next().ok_or("--screenshot needs a file")?)),
            "--desktop" => desktop = true,
            "--mcp" => {
                let line = it.next().ok_or("--mcp needs a command, e.g. --mcp \"inventory-mcp --db stock.sqlite\"")?;
                let command = mcp::split_command(&line).map_err(|e| format!("--mcp: {e}"))?;
                mcp.servers.push(ServerConfig { command });
            }
            "--mcp-allow" => {
                let list = it.next().ok_or("--mcp-allow needs tool names, e.g. --mcp-allow list_items,restock_item")?;
                let names: Vec<String> =
                    list.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
                mcp.allow.get_or_insert_with(Vec::new).extend(names);
            }
            "--mcp-env" => {
                let key = it.next().ok_or("--mcp-env needs a variable name")?;
                if key.is_empty() || key.contains('=') {
                    return Err("--mcp-env takes a variable name only (its value is read from this environment)".into());
                }
                mcp.env.push(key);
            }
            "--mcp-timeout" => {
                let secs: f64 = it
                    .next()
                    .ok_or("--mcp-timeout needs seconds")?
                    .parse()
                    .map_err(|_| "--mcp-timeout needs a number of seconds")?;
                if !(0.1..=3600.0).contains(&secs) {
                    return Err("--mcp-timeout must be between 0.1 and 3600 seconds".into());
                }
                mcp.call_timeout = Duration::from_secs_f64(secs);
            }
            s if s.starts_with('-') && s.len() > 1 => return Err(format!("unknown option {s}")),
            _ if file.is_none() => file = Some(PathBuf::from(a)),
            _ => return Err("only one program file".into()),
        }
    }
    if mcp.servers.is_empty() && (mcp.allow.is_some() || !mcp.env.is_empty()) {
        return Err("--mcp-allow and --mcp-env need at least one --mcp server".into());
    }
    if !mcp.servers.is_empty() && (export_app.is_some() || desktop) {
        return Err("--mcp only applies when the screen is shown (not with --export-app or --desktop)".into());
    }
    Ok(Args { file: file.ok_or("no program file given")?, title, export_app, desktop, dump_tree, screenshot, mcp })
}

/// The connected `--mcp` servers and how they serve the program's tools.
struct Mcp {
    bridge: McpBridge,
    bindings: Vec<mcp_bridge::Binding>,
}

impl Mcp {
    /// Registers the served tools and the confirmation dialog on `view`.
    fn provide(&self, view: &openui_gtk::OpenUiView) -> Vec<String> {
        mcp_bridge::set_confirm_dialog(view, &self.bridge, &self.bindings);
        self.bridge.register(view, &self.bindings)
    }

    fn info(&self, provided: &[String]) -> String {
        let labels: Vec<&str> = self.bridge.servers().iter().map(|s| s.client.label()).collect();
        if provided.is_empty() {
            format!("Connected to MCP server {}, but it offers none of the tools this screen calls.", labels.join(", "))
        } else {
            format!("Live data from MCP server {}: {}", labels.join(", "), provided.join(", "))
        }
    }

    fn summary(&self) -> serde_json::Value {
        serde_json::json!({
            "servers": self.bridge.servers().iter().map(|s| serde_json::json!({
                "label": s.client.label(),
                "protocol": s.client.protocol_version(),
                "server_name": s.client.server_info().get("name"),
                "tools": s.tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "bindings": self.bindings.iter().map(|b| serde_json::json!({
                "tool": b.name, "destructive": b.destructive,
                "query": b.options.allow_query, "mutation": b.options.allow_mutation,
            })).collect::<Vec<_>>(),
        })
    }
}

/// Starts the `--mcp` servers (before GTK starts) and plans the program's tools.
fn connect_mcp(options: &BridgeOptions, program: &str) -> Result<Option<Mcp>, String> {
    if options.servers.is_empty() {
        return Ok(None);
    }
    let bridge = McpBridge::connect(options).map_err(|e| e.message)?;
    let bindings = bridge.plan(program)?;
    if let Some(allow) = &options.allow {
        let referenced: Vec<String> = openui_gtk::program_tools(program).into_iter().map(|t| t.name).collect();
        for name in allow.iter().filter(|n| !referenced.contains(n)) {
            eprintln!("openui-gtk-run: --mcp-allow {name}: the program does not call this tool");
        }
    }
    Ok(Some(Mcp { bridge, bindings }))
}

fn main() -> gtk::glib::ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("openui-gtk-run: {e}");
            }
            eprintln!("{USAGE}");
            return gtk::glib::ExitCode::from(if e.is_empty() { 0 } else { 2 });
        }
    };
    let text = match std::fs::read_to_string(&args.file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("openui-gtk-run: cannot read {}: {e}", args.file.display());
            return gtk::glib::ExitCode::from(2);
        }
    };
    let file = oui::parse(&text);
    let stem = args.file.file_stem().and_then(|s| s.to_str()).unwrap_or("screen").to_string();
    let title = args
        .title
        .clone()
        .or_else(|| file.header.as_ref().and_then(|h| h.title.clone()))
        .unwrap_or_else(|| stem.clone());

    if let Some(dir) = &args.export_app {
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or(&stem).to_string();
        let options = app::AppOptions { name, title, sdk: app::default_sdk(), header: file.header.clone() };
        return match app::write(dir, &file.program, &options) {
            Ok(paths) => {
                for p in paths {
                    println!("wrote {}", p.display());
                }
                gtk::glib::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("openui-gtk-run: {e}");
                gtk::glib::ExitCode::FAILURE
            }
        };
    }
    if args.desktop {
        let absolute = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        let exe = std::env::current_exe().map(|p| absolute(&p)).unwrap_or_else(|_| PathBuf::from("openui-gtk-run"));
        let Some(home) = desktop::data_home() else {
            eprintln!("openui-gtk-run: neither XDG_DATA_HOME nor HOME is set");
            return gtk::glib::ExitCode::FAILURE;
        };
        return match desktop::install(&home, &title, &exe, &absolute(&args.file)) {
            Ok(p) => {
                println!("wrote {}", p.display());
                gtk::glib::ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("openui-gtk-run: {e}");
                gtk::glib::ExitCode::FAILURE
            }
        };
    }
    let mcp = match connect_mcp(&args.mcp, &file.program) {
        Ok(m) => m.map(Rc::new),
        Err(e) => {
            eprintln!("openui-gtk-run: {e}");
            return gtk::glib::ExitCode::FAILURE;
        }
    };
    if args.dump_tree.is_some() || args.screenshot.is_some() {
        let code = dump(&file.program, &title, args.dump_tree.as_deref(), args.screenshot.as_deref(), mcp.as_deref());
        if let Some(m) = &mcp {
            m.bridge.shutdown();
        }
        return code;
    }

    let app = gtk::Application::builder()
        .application_id("dev.openui.gtk.Run")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let program = file.program;
    let served = mcp.clone();
    app.connect_activate(move |app| {
        let r = build(&program, served.as_deref());
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(&title)
            .default_width(1100)
            .default_height(800)
            .child(&r.root)
            .build();
        window.present();
        // The window keeps the runner (view and tool handlers) alive until it closes.
        window.connect_close_request(move |_| {
            let _ = &r;
            gtk::glib::Propagation::Proceed
        });
    });
    let code = app.run_with_args(&std::env::args().take(1).collect::<Vec<_>>());
    if let Some(m) = &mcp {
        m.bridge.shutdown();
    }
    code
}

/// The runner surface, with the `--mcp` tools served when given.
fn build(program: &str, mcp: Option<&Mcp>) -> runner::Runner {
    match mcp {
        None => runner::build(program),
        Some(m) => {
            let r = runner::build_with(program, |view| m.provide(view));
            r.set_info(&m.info(&r.provided_tools()));
            r
        }
    }
}

/// `--dump-tree` / `--screenshot`: render in a window, wait until settled, write the tree
/// and/or a PNG of the window, print a summary.
fn dump(program: &str, title: &str, out: Option<&Path>, png: Option<&Path>, mcp: Option<&Mcp>) -> gtk::glib::ExitCode {
    if let Err(e) = gtk::init() {
        eprintln!("openui-gtk-run: GTK init failed (no display?): {e}");
        return gtk::glib::ExitCode::FAILURE;
    }
    let r = build(program, mcp);
    let window = gtk::Window::builder().title(title).default_width(1100).default_height(800).child(&r.root).build();
    window.present();
    let settled = runner::settle(&r.view, Duration::from_secs(10));
    if let Some(out) = out
        && let Err(e) = std::fs::write(out, runner::tree_dump(&r.view))
    {
        eprintln!("openui-gtk-run: cannot write {}: {e}", out.display());
        return gtk::glib::ExitCode::FAILURE;
    }
    if let Some(png) = png
        && let Err(e) = save_png(window.upcast_ref(), png)
    {
        eprintln!("openui-gtk-run: cannot write {}: {e}", png.display());
        return gtk::glib::ExitCode::FAILURE;
    }
    let diagnostics: Vec<serde_json::Value> =
        r.view.diagnostics().iter().map(|d| serde_json::json!({"code": d.code, "message": d.message})).collect();
    let summary = serde_json::json!({
        "settled": settled,
        "mapped": window.is_mapped(),
        "title": title,
        "root_component": r.view.render_tree().map(|t| t.component),
        "mounted_widgets": r.view.mounted_count(),
        "missing_tools": r.missing_tools(),
        "banner_visible": r.banner_visible(),
        "banner": r.banner.text().to_string(),
        "provided_tools": r.provided_tools(),
        "info": r.info.text().to_string(),
        "mcp": mcp.map(Mcp::summary),
        "labels": labels(r.view.widget().upcast_ref()),
        "diagnostics": diagnostics,
    });
    println!("{summary}");
    window.destroy();
    if settled { gtk::glib::ExitCode::SUCCESS } else { gtk::glib::ExitCode::FAILURE }
}

/// The texts of the mapped labels under `w`, in widget order (for tests: what the screen shows).
fn labels(w: &gtk::Widget) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(l) = w.downcast_ref::<gtk::Label>()
        && l.is_mapped()
        && !l.text().is_empty()
    {
        out.push(l.text().to_string());
    }
    let mut c = w.first_child();
    while let Some(k) = c {
        out.extend(labels(&k));
        c = k.next_sibling();
    }
    out
}

/// Renders `widget` (shown in a window) to a PNG with the window's renderer.
fn save_png(widget: &gtk::Widget, path: &Path) -> Result<(), String> {
    let (w, h) = (widget.width(), widget.height());
    if w <= 0 || h <= 0 {
        return Err(format!("widget has no size ({w}x{h})"));
    }
    let snapshot = gtk::Snapshot::new();
    gtk::WidgetPaintable::new(Some(widget)).snapshot(&snapshot, w as f64, h as f64);
    let node = snapshot.to_node().ok_or("empty snapshot")?;
    let renderer = widget.native().and_then(|n| n.renderer()).ok_or("no renderer")?;
    let texture = renderer.render_texture(node, Some(&gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
    texture.save_to_png(path).map_err(|e| e.to_string())
}
