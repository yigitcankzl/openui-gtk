//! Two host components added to the Intelligent UI library and rendered by native factories:
//!
//! - `StatusPill(label, status?, action?)`: a pill `gtk::Button` with a colored status dot;
//!   a click runs its action plan (or sends the label to the host).
//! - `ResourceMeter(label, value, max?, unit?)`: labels over a `gtk::LevelBar` whose fill turns
//!   amber above 70 % and red above 90 % of `max`.
//!
//! Both update their widgets in place when props change; neither ever asks for `Replace`.

use std::cell::Cell;

use gtk::prelude::*;
use openui_gtk::{ComponentFactory, Library, NodeContext, OpenUiView, RenderNode, UpdateOutcome};
use serde_json::json;

/// A small program using both host components next to built-in ones, in streaming chunks.
pub const PROGRAM_CHUNKS: &[&str] = &[
    "root = Card([Title(\"Service health\", \"lg\"), pills, Divider(), meters, Caption(\"Click a pill: the host",
    " receives the action outside the view.\")], \"outline\", 3, 4)\n",
    "pills = Row([api, db, queue], 2, \"center\", \"start\", true)\n",
    "api = StatusPill(\"API\", \"ok\", Action([@ToAssistant(\"Why is the API healthy?\")]))\n",
    "db = StatusPill(\"Database\", \"degraded\", Action([@ToAssistant(\"Investigate database latency\")]))\n",
    "queue = StatusPill(\"Queue\", \"down\")\n",
    "meters = Grid([cpu, mem, disk], 3, 180, 3)\n",
    "cpu = ResourceMeter(\"CPU\", 42, 100, \"%\")\n",
    "mem = ResourceMeter(\"Memory\", 11.6, 16, \"GiB\")\n",
    "disk = ResourceMeter(\"Disk\", 438, 456, \"GiB\")\n",
];

/// The pinned Intelligent UI library plus `StatusPill` and `ResourceMeter`.
pub fn library() -> openui_gtk::Result<Library> {
    let mut spec = Library::intelligent_ui().spec().clone();
    let add = |spec: &mut serde_json::Value, name: &str, signature: &str, description: &str, def: serde_json::Value| {
        spec["components"][name] = json!({"signature": signature, "description": description});
        spec["schema"]["properties"][name] = json!({"$ref": format!("#/$defs/{name}")});
        spec["schema"]["$defs"][name] = def;
    };
    add(
        &mut spec,
        "StatusPill",
        "StatusPill(label: string, status?: \"ok\" | \"degraded\" | \"down\", action?: ActionExpression)",
        "Service status pill; a click runs action (default: sends the label).",
        json!({"type": "object", "properties": {
            "label": {"type": "string"},
            "status": {"type": "string", "enum": ["ok", "degraded", "down"]},
            "action": {"$ref": "#/$defs/ActionExpression"}
        }, "required": ["label"], "additionalProperties": false}),
    );
    add(
        &mut spec,
        "ResourceMeter",
        "ResourceMeter(label: string, value: number, max?: number, unit?: string)",
        "Labelled level bar for a resource; max defaults to 100.",
        json!({"type": "object", "properties": {
            "label": {"type": "string"},
            "value": {"type": "number"},
            "max": {"type": "number"},
            "unit": {"type": "string"}
        }, "required": ["label", "value"], "additionalProperties": false}),
    );
    if let Some(groups) = spec["componentGroups"].as_array_mut() {
        groups.push(json!({"name": "Host", "components": ["StatusPill", "ResourceMeter"]}));
    }
    Library::from_json_str(&spec.to_string())
}

/// Registers both factories on `view` (its library must come from [`library`]).
pub fn register_components(view: &OpenUiView) -> openui_gtk::Result<()> {
    view.register_component("StatusPill", StatusPill)?;
    view.register_component("ResourceMeter", ResourceMeter)
}

const CSS: &str = "
.status-pill { border-radius: 999px; padding: 4px 14px; font-weight: 600; }
.status-pill .status-dot { font-size: 0.75em; }
.status-pill.status-ok .status-dot { color: #26a269; }
.status-pill.status-degraded .status-dot { color: #e5a50a; }
.status-pill.status-down .status-dot { color: #e01b24; }
.status-pill.status-unknown .status-dot { color: #77767b; }
.resource-meter .meter-label { font-weight: 600; }
.resource-meter .meter-value { font-feature-settings: \"tnum\"; opacity: 0.75; }
.resource-meter levelbar trough { min-height: 8px; border-radius: 999px; }
.resource-meter levelbar block { border-radius: 999px; border: none; }
.resource-meter levelbar block.meter-ok { background-color: #26a269; }
.resource-meter levelbar block.meter-warn { background-color: #e5a50a; }
.resource-meter levelbar block.meter-crit { background-color: #e01b24; }
";

thread_local! {
    static CSS_INSTALLED: Cell<bool> = const { Cell::new(false) };
}

fn install_css() {
    if CSS_INSTALLED.get() {
        return;
    }
    if let Some(display) = gtk::gdk::Display::default() {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(CSS);
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        CSS_INSTALLED.set(true);
    }
}

/// The status as a CSS suffix; anything unexpected is shown as `unknown`, never a crash.
fn status_of(node: &RenderNode) -> &'static str {
    match node.str_prop("status") {
        None | Some("ok") => "ok",
        Some("degraded") => "degraded",
        Some("down") => "down",
        Some(_) => "unknown",
    }
}

/// Native `StatusPill`: `gtk::Button` > `gtk::Box` > [dot `gtk::Label`, text `gtk::Label`].
pub struct StatusPill;

impl StatusPill {
    fn apply(button: &gtk::Button, node: &RenderNode) -> Option<()> {
        let text = button.child()?.last_child()?.downcast::<gtk::Label>().ok()?;
        let label = node.str_prop("label").unwrap_or("");
        text.set_text(label);
        for s in ["ok", "degraded", "down", "unknown"] {
            button.remove_css_class(&format!("status-{s}"));
        }
        let status = status_of(node);
        button.add_css_class(&format!("status-{status}"));
        button.set_tooltip_text(Some(&format!("{label}: {status}")));
        Some(())
    }
}

impl ComponentFactory for StatusPill {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        install_css();
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let dot = gtk::Label::new(Some("●"));
        dot.add_css_class("status-dot");
        content.append(&dot);
        content.append(&gtk::Label::new(None));
        let button = gtk::Button::builder().child(&content).css_classes(["status-pill"]).build();
        Self::apply(&button, node);
        let handle = ctx.handle().clone();
        button.connect_clicked(move |_| handle.activate("action"));
        button.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        // The click handler reads the node's current action through the handle, so only the
        // label and status change here.
        match widget.downcast_ref::<gtk::Button>().and_then(|b| Self::apply(b, new)) {
            Some(()) => UpdateOutcome::Updated,
            None => UpdateOutcome::Replace,
        }
    }
}

/// Native `ResourceMeter`: `gtk::Box` > [`gtk::Box` > [label, value], `gtk::LevelBar`].
pub struct ResourceMeter;

fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{n:.0}") } else { format!("{n:.1}") }
}

impl ResourceMeter {
    fn apply(root: &gtk::Box, node: &RenderNode) -> Option<()> {
        let header = root.first_child()?;
        let label = header.first_child()?.downcast::<gtk::Label>().ok()?;
        let value_label = header.last_child()?.downcast::<gtk::Label>().ok()?;
        let bar = root.last_child()?.downcast::<gtk::LevelBar>().ok()?;
        let max = node.f64_prop("max").filter(|m| m.is_finite() && *m > 0.0).unwrap_or(100.0);
        let value = node.f64_prop("value").filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, max);
        let unit = node.str_prop("unit").unwrap_or("");
        let text = match unit {
            "%" => format!("{}%", number(value / max * 100.0)),
            "" => format!("{} / {}", number(value), number(max)),
            _ => format!("{} / {} {unit}", number(value), number(max)),
        };
        label.set_text(node.str_prop("label").unwrap_or(""));
        value_label.set_text(&text);
        bar.set_max_value(max);
        // The filled block takes the class of the first offset at or above the value.
        bar.add_offset_value("meter-ok", max * 0.7);
        bar.add_offset_value("meter-warn", max * 0.9);
        bar.add_offset_value("meter-crit", max);
        bar.set_value(value);
        bar.update_property(&[gtk::accessible::Property::Label(&format!("{}: {}", label.text(), value_label.text()))]);
        Some(())
    }
}

impl ComponentFactory for ResourceMeter {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        install_css();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        root.add_css_class("resource-meter");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["meter-label"]).build();
        header.append(&label);
        header.append(&gtk::Label::builder().xalign(1.0).css_classes(["meter-value"]).build());
        let bar = gtk::LevelBar::new();
        for name in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
            bar.remove_offset_value(Some(name));
        }
        root.append(&header);
        root.append(&bar);
        Self::apply(&root, node);
        root.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Box>().and_then(|b| Self::apply(b, new)) {
            Some(()) => UpdateOutcome::Updated,
            None => UpdateOutcome::Replace,
        }
    }
}
