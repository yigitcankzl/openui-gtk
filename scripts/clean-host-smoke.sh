#!/usr/bin/env bash
# Clean-host smoke test: a throwaway host crate outside the workspace that depends on the SDK
# by path only (no demo crate, no test helpers), with its own LibrarySpec, a custom widget, a
# host tool, a destructive tool behind a confirmation handler, and push/finish streaming. It
# is built, run (needs an X server: run under `xvfb-run -a`), checked and deleted.
#
#   xvfb-run -a ./scripts/clean-host-smoke.sh
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=/dev/null
source "$root/scripts/env.sh"
export GSK_RENDERER="${GSK_RENDERER:-cairo}"
dir="$(mktemp -d /tmp/openui-clean-host.XXXXXX)"
trap 'rm -rf "$dir"' EXIT
mkdir -p "$dir/src"
cat >"$dir/Cargo.toml" <<EOF
[package]
name = "clean-host"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
openui-gtk = { path = "$root/crates/openui-gtk" }
serde_json = "1"

[workspace]
EOF
# A host-owned library: its own root and components, none from Intelligent UI.
cat >"$dir/src/library.json" <<'EOF'
{
  "root": "Page",
  "schema": {
    "properties": {
      "Page": { "$ref": "#/$defs/Page" },
      "Gauge": { "$ref": "#/$defs/Gauge" },
      "Note": { "$ref": "#/$defs/Note" },
      "Act": { "$ref": "#/$defs/Act" }
    },
    "$defs": {
      "Page": { "type": "object", "properties": { "title": { "type": "string" }, "children": { "type": "array" } }, "required": ["title", "children"] },
      "Gauge": { "type": "object", "properties": { "label": { "type": "string" }, "value": { "type": "number" } }, "required": ["label", "value"] },
      "Note": { "type": "object", "properties": { "text": { "type": "string" } }, "required": ["text"] },
      "Act": { "type": "object", "properties": { "label": { "type": "string" }, "action": {} }, "required": ["label"] }
    }
  },
  "components": {
    "Page": { "signature": "Page(title: string, children: Node[])", "description": "A titled page" },
    "Gauge": { "signature": "Gauge(label: string, value: number)", "description": "A host-drawn gauge" },
    "Note": { "signature": "Note(text: string)", "description": "A line of text" },
    "Act": { "signature": "Act(label: string, action?: ActionExpression)", "description": "A button" }
  }
}
EOF
cat >"$dir/src/main.rs" <<'EOF'
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openui_gtk::gtk::{self, prelude::*};
use openui_gtk::{
    ComponentFactory, Library, MountedChild, NodeContext, OpenUiView, PropValue, RenderNode, ToolOptions,
    UpdateOutcome, ViewOptions, sync_box_children, sync_tool,
};

struct Page;
impl ComponentFactory for Page {
    fn create(&self, node: &RenderNode, _: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
        b.set_widget_name(node.str_prop("title").unwrap_or(""));
        b.upcast()
    }
    fn update(&self, w: &gtk::Widget, _: &RenderNode, new: &RenderNode, _: &NodeContext) -> UpdateOutcome {
        w.set_widget_name(new.str_prop("title").unwrap_or(""));
        UpdateOutcome::Updated
    }
    fn mount_children(&self, w: &gtk::Widget, children: &[MountedChild<'_>], _: &NodeContext) {
        sync_box_children(w.downcast_ref().unwrap(), children);
    }
}

/// The custom widget: a level bar named by its label.
struct Gauge;
impl Gauge {
    fn apply(bar: &gtk::LevelBar, node: &RenderNode) {
        let v = match node.prop("value") {
            Some(PropValue::Number(n)) => *n,
            _ => 0.0,
        };
        bar.set_value(v.clamp(0.0, 1.0));
        let label = node.str_prop("label").unwrap_or("");
        bar.update_property(&[gtk::accessible::Property::Label(label)]);
    }
}
impl ComponentFactory for Gauge {
    fn create(&self, node: &RenderNode, _: &NodeContext) -> gtk::Widget {
        let bar = gtk::LevelBar::new();
        bar.add_css_class("clean-host-gauge");
        Self::apply(&bar, node);
        bar.upcast()
    }
    fn update(&self, w: &gtk::Widget, _: &RenderNode, new: &RenderNode, _: &NodeContext) -> UpdateOutcome {
        Self::apply(w.downcast_ref().unwrap(), new);
        UpdateOutcome::Updated
    }
}

struct Note;
impl ComponentFactory for Note {
    fn create(&self, node: &RenderNode, _: &NodeContext) -> gtk::Widget {
        gtk::Label::new(node.str_prop("text")).upcast()
    }
    fn update(&self, w: &gtk::Widget, _: &RenderNode, new: &RenderNode, _: &NodeContext) -> UpdateOutcome {
        w.downcast_ref::<gtk::Label>().unwrap().set_text(new.str_prop("text").unwrap_or(""));
        UpdateOutcome::Updated
    }
}

struct Act;
impl ComponentFactory for Act {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Button::with_label(node.str_prop("label").unwrap_or(""));
        let h = ctx.handle().clone();
        b.connect_clicked(move |_| h.activate("action"));
        b.upcast()
    }
    fn update(&self, w: &gtk::Widget, _: &RenderNode, new: &RenderNode, _: &NodeContext) -> UpdateOutcome {
        w.downcast_ref::<gtk::Button>().unwrap().set_label(new.str_prop("label").unwrap_or(""));
        UpdateOutcome::Updated
    }
}

const CHUNKS: &[&str] = &[
    "root = Page(\"Status\", [g, n, a, w])\ng = Gauge(\"Disk\", q.used)\n",
    "q = Query(\"disk_usage\", {}, {used: 0})\nn = Note(\"Used: \" + q.used)\n",
    "a = Act(\"Clear\", Action([@Run(wipe), @Set($done, \"yes\")]))\nwipe = Mutation(\"wipe\", {})\n",
    "$done = \"no\"\nw = Note(\"Done: \" + $done)\n",
];

fn pump_until(mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        while gtk::glib::MainContext::default().iteration(false) {}
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn texts(w: &gtk::Widget, out: &mut Vec<String>) {
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        out.push(l.text().to_string());
    }
    let mut c = w.first_child();
    while let Some(k) = c {
        texts(&k, out);
        c = k.next_sibling();
    }
}

fn main() {
    gtk::init().expect("an X server (run under xvfb-run)");
    let library = Library::from_json_str(include_str!("library.json")).expect("host library");
    let view = OpenUiView::new(library, ViewOptions::default());
    view.register_component("Page", Page).unwrap();
    view.register_component("Gauge", Gauge).unwrap();
    view.register_component("Note", Note).unwrap();
    view.register_component("Act", Act).unwrap();
    view.register_tool("disk_usage", sync_tool(|_| Ok(serde_json::json!({ "used": 0.42 })))).unwrap();
    let wiped = Rc::new(RefCell::new(0));
    let w = wiped.clone();
    view.register_tool_with(
        "wipe",
        sync_tool(move |_| {
            *w.borrow_mut() += 1;
            Ok(serde_json::json!({ "ok": true }))
        }),
        ToolOptions::default().destructive(),
    )
    .unwrap();
    let asked = Rc::new(RefCell::new(Vec::new()));
    let a = asked.clone();
    view.set_confirm_handler(move |req: openui_gtk::ConfirmRequest, resp: openui_gtk::ConfirmResponder| {
        a.borrow_mut().push(req.tool.clone());
        resp.approve();
    });
    let window = gtk::Window::builder().title("clean-host").default_width(480).default_height(320).build();
    window.set_child(Some(&view.widget()));
    window.present();
    for chunk in CHUNKS {
        view.push(chunk).unwrap();
    }
    view.finish().unwrap();
    let root = view.widget();
    let seen = |want: &str| {
        let mut t = Vec::new();
        texts(&root, &mut t);
        t.iter().any(|s| s == want)
    };
    let dump = || {
        let mut t = Vec::new();
        texts(&root, &mut t);
        format!("texts={t:?} diagnostics={:?}", view.diagnostics())
    };
    assert!(pump_until(|| seen("Used: 0.42")), "query result rendered: {}", dump());
    let gauge = {
        let mut stack = vec![root.clone()];
        let mut found = None;
        while let Some(w) = stack.pop() {
            if w.has_css_class("clean-host-gauge") {
                found = w.downcast::<gtk::LevelBar>().ok();
                break;
            }
            let mut c = w.first_child();
            while let Some(k) = c {
                c = k.next_sibling();
                stack.push(k);
            }
        }
        found.expect("custom Gauge widget mounted")
    };
    assert!(pump_until(|| (gauge.value() - 0.42).abs() < 1e-9), "custom widget updated");
    let mut buttons = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Ok(b) = w.clone().downcast::<gtk::Button>() {
            buttons.push(b);
        }
        let mut c = w.first_child();
        while let Some(k) = c {
            c = k.next_sibling();
            stack.push(k);
        }
    }
    buttons[0].emit_clicked();
    assert!(pump_until(|| seen("Done: yes")), "action plan finished: {}", dump());
    assert_eq!(*wiped.borrow(), 1, "destructive tool ran once after approval");
    assert_eq!(*asked.borrow(), vec!["wipe".to_string()], "host was asked to confirm");
    let errors: Vec<_> =
        view.diagnostics().into_iter().filter(|d| d.severity == openui_gtk::Severity::Error).collect();
    assert!(errors.is_empty(), "no error diagnostics: {errors:?}");
    window.close();
    println!("clean host: OK (custom library + widget, query tool, confirmed mutation, push/finish)");
}
EOF
# The repo's lockfile pins the same dependency versions (cargo drops the absent members).
cp "$root/Cargo.lock" "$dir/Cargo.lock"
cd "$dir"
nice -n 10 cargo run --quiet --offline
echo "clean host smoke passed; deleting $dir"
