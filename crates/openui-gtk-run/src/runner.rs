//! The runner window's content: an `OpenUiView` showing the program. Tools a provider (such as
//! the MCP bridge, [`crate::mcp_bridge`]) registers are served; every other tool the program
//! calls is answered by a clear "not provided by this host" error, and a banner names them.
//! Built on the public openui-gtk API only.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use openui_gtk::{
    Library, OpenUiView, ToolActivity, ToolError, ToolPhase, ToolResponder, ViewEvent, ViewOptions, program_tools,
};

/// The error code of a call to a tool the runner has no implementation for.
pub const NOT_PROVIDED: &str = "tool-not-provided";

/// The message of that error (shown where the program displays a mutation's `.error`, and in
/// the view's diagnostics).
pub fn not_provided_message(tool: &str) -> String {
    format!(
        "Tool \"{tool}\" is not provided by this host. Connect an MCP server that offers it \
         (openui-gtk-run --mcp \"COMMAND\" FILE.oui) or export the screen as a Rust app \
         (openui-gtk-run --export-app DIR FILE.oui) to connect data."
    )
}

/// A runner surface: the view, the banner and the root widget to put in a window.
pub struct Runner {
    pub view: OpenUiView,
    /// Banner + scrolled view.
    pub root: gtk::Widget,
    /// The banner's label (hidden until a missing tool is called).
    pub banner: gtk::Label,
    banner_box: gtk::Box,
    /// A one-line note above the screen (hidden until [`Runner::set_info`]).
    pub info: gtk::Label,
    missing: Rc<RefCell<Vec<String>>>,
    provided: Vec<String>,
}

impl Runner {
    /// Tools the program called that this host does not provide, in first-call order.
    pub fn missing_tools(&self) -> Vec<String> {
        self.missing.borrow().clone()
    }

    /// Whether the banner is shown.
    pub fn banner_visible(&self) -> bool {
        self.banner_box.is_visible()
    }

    /// Tools the provider registered (served for real), in program order.
    pub fn provided_tools(&self) -> Vec<String> {
        self.provided.clone()
    }

    /// Shows `text` in the info line above the screen (empty hides it).
    pub fn set_info(&self, text: &str) {
        self.info.set_text(text);
        self.info.set_visible(!text.is_empty());
    }
}

const CSS: &str = ".oui-runner-banner { background-color: #fbefc6; color: #4d3a00; padding: 8px 12px; }\n\
                   .oui-runner-banner label { color: #4d3a00; }\n\
                   .oui-runner-info { padding: 6px 20px 0 20px; font-size: 0.9em; opacity: 0.75; }";

fn install_css() {
    thread_local!(static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if DONE.with(|d| d.replace(true)) {
        return;
    }
    if let Some(display) = gtk::gdk::Display::default() {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(CSS);
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

/// Builds the surface for `program` (requires `gtk::init`). The program's tools are registered
/// with handlers that fail with [`NOT_PROVIDED`]; tools with computed names, which cannot be
/// listed in advance, are refused by the SDK (`tool-not-registered`) and named in the banner too.
pub fn build(program: &str) -> Runner {
    build_with(program, |_| Vec::new())
}

/// [`build`], but `provide` first registers the tools it serves on the new view (before the
/// program is set) and returns their names; the rest get the [`NOT_PROVIDED`] handler.
pub fn build_with(program: &str, provide: impl FnOnce(&OpenUiView) -> Vec<String>) -> Runner {
    install_css();
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    let provided = provide(&view);
    let mut registered: Vec<String> = provided.clone();
    for tool in program_tools(program) {
        if registered.contains(&tool.name) {
            continue;
        }
        let name = tool.name.clone();
        let handler = move |_call: openui_gtk::ToolCall, responder: ToolResponder| {
            responder.reject(ToolError::new(NOT_PROVIDED, not_provided_message(&name)).retryable(false));
        };
        if view.register_tool(&tool.name, handler).is_ok() {
            registered.push(tool.name);
        }
    }

    let banner_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    banner_box.add_css_class("oui-runner-banner");
    banner_box.append(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    let banner = gtk::Label::new(None);
    banner.set_wrap(true);
    banner.set_xalign(0.0);
    banner.set_hexpand(true);
    banner_box.append(&banner);
    banner_box.set_visible(false);

    let missing: Rc<RefCell<Vec<String>>> = Rc::default();
    let (m, label, bx) = (missing.clone(), banner.clone(), banner_box.clone());
    view.on_event(move |event| {
        let ViewEvent::Tool(ToolActivity { tool, phase, .. }) = event else { return };
        let code = match phase {
            ToolPhase::Failed { code, .. } | ToolPhase::Refused { code, .. } => code.as_str(),
            _ => return,
        };
        if code != NOT_PROVIDED && code != "tool-not-registered" {
            return;
        }
        let mut list = m.borrow_mut();
        if list.contains(tool) {
            return;
        }
        list.push(tool.clone());
        label.set_text(&format!(
            "Not provided by this host: {}. The screen shows the program's declared defaults; actions \
             that call these tools report an error. Connect an MCP server (--mcp) or export as a Rust \
             app to connect data.",
            list.join(", ")
        ));
        bx.set_visible(true);
    });

    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.set_margin_top(16);
    page.set_margin_bottom(16);
    page.set_margin_start(20);
    page.set_margin_end(20);
    page.append(&view.widget());
    let scroller =
        gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&page).build();
    let info = gtk::Label::new(None);
    info.add_css_class("oui-runner-info");
    info.set_xalign(0.0);
    info.set_wrap(true);
    info.set_visible(false);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.append(&banner_box);
    root.append(&info);
    root.append(&scroller);
    if let Err(e) = view.set_program(program) {
        banner.set_text(&format!("The program was refused: {e}"));
        banner_box.set_visible(true);
    }
    Runner { view, root: root.upcast(), banner, banner_box, info, missing, provided }
}

/// Runs the main loop until the view rendered and no tool call or render is pending (or the
/// timeout). Returns whether it settled.
pub fn settle(view: &OpenUiView, timeout: Duration) -> bool {
    let ctx = gtk::glib::MainContext::default();
    let start = Instant::now();
    let mut quiet_since: Option<Instant> = None;
    while start.elapsed() < timeout {
        while ctx.iteration(false) {}
        let quiet = view.render_tree().is_some() && !view.render_scheduled() && view.pending_tool_calls() == 0;
        match (quiet, quiet_since) {
            (true, None) => quiet_since = Some(Instant::now()),
            (true, Some(t)) if t.elapsed() >= Duration::from_millis(150) => return true,
            (false, _) => quiet_since = None,
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

/// A canonical text form of the view's render tree (keys, components, statements, props,
/// action plans), for comparing two renders of the same program.
pub fn tree_dump(view: &OpenUiView) -> String {
    format!("{:#?}\n", view.render_tree())
}
