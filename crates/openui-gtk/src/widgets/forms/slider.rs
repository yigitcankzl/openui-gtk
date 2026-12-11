//! `Slider(value, min, max, step?, label?, unit?, marks?)`: a `gtk::Scale` with a label and a
//! readout above it and optional marks under the track.
//!
//! Only GTK's `change-value` signal (keyboard, pointer and scroll input) writes the state, so
//! programmatic updates never echo back. Every written value is snapped to `min + k * step`
//! inside the range, without float noise.

use gtk::glib;
use gtk::prelude::*;

use super::css;
use crate::bindings::{decimals_of, slider_range, slider_readout, snap};
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};

pub(super) struct SliderFactory;

struct Parts {
    header: gtk::Box,
    label: gtk::Label,
    readout: gtk::Label,
    scale: gtk::Scale,
}

fn range_of(node: &RenderNode) -> (f64, f64, f64) {
    slider_range(node.f64_prop("min"), node.f64_prop("max"), node.f64_prop("step"))
}

fn value_of(node: &RenderNode, min: f64, max: f64) -> f64 {
    let v = match node.prop("value") {
        Some(PropValue::Binding { value, .. }) => match value {
            serde_json::Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
            serde_json::Value::String(s) => openui_lang::js::string_to_number(s),
            _ => f64::NAN,
        },
        Some(PropValue::Number(n)) => *n,
        Some(PropValue::String(s)) => openui_lang::js::string_to_number(s),
        _ => f64::NAN,
    };
    if v.is_finite() { v.clamp(min, max) } else { min }
}

/// The marks inside the range, as (value, label).
fn marks_of(node: &RenderNode, min: f64, max: f64) -> Vec<(f64, String)> {
    let Some(PropValue::List(items)) = node.prop("marks") else { return Vec::new() };
    items
        .iter()
        .filter_map(|m| match m {
            PropValue::Map(m) => {
                let v = m.get("value").and_then(PropValue::as_f64)?;
                let l = m.get("label").and_then(PropValue::to_display_text).unwrap_or_default();
                (v.is_finite() && v >= min && v <= max).then_some((v, l))
            }
            _ => None,
        })
        .collect()
}

impl SliderFactory {
    fn parts(root: &gtk::Widget) -> Option<Parts> {
        let header = root.first_child()?.downcast::<gtk::Box>().ok()?;
        let label = header.first_child()?.downcast::<gtk::Label>().ok()?;
        let readout = label.next_sibling()?.downcast::<gtk::Label>().ok()?;
        let scale = header.next_sibling()?.downcast::<gtk::Scale>().ok()?;
        Some(Parts { header, label, readout, scale })
    }

    fn apply(root: &gtk::Widget, old: Option<&RenderNode>, node: &RenderNode) {
        let Some(p) = Self::parts(root) else { return };
        let (min, max, step) = range_of(node);
        let adj = p.scale.adjustment();
        if adj.lower() != min || adj.upper() != max || adj.step_increment() != step {
            let v = value_of(node, min, max);
            adj.configure(v, min, max, step, (step * 10.0).min(max - min), 0.0);
        }
        p.scale.set_digits(decimals_of(step) as i32);
        p.scale.set_round_digits(decimals_of(step) as i32);
        let v = value_of(node, min, max);
        if p.scale.value() != v {
            p.scale.set_value(v);
        }
        let marks = marks_of(node, min, max);
        if old.is_none_or(|o| {
            let (omin, omax, _) = range_of(o);
            marks_of(o, omin, omax) != marks
        }) {
            p.scale.clear_marks();
            for (value, text) in &marks {
                // Mark text is markup in GTK: escape the model's text.
                p.scale.add_mark(*value, gtk::PositionType::Bottom, Some(glib::markup_escape_text(text).as_str()));
            }
        }
        let label = node.prop("label").and_then(PropValue::to_display_text).unwrap_or_default();
        let unit = node.str_prop("unit");
        let readout = slider_readout(v, unit);
        if p.label.text() != label {
            p.label.set_text(&label);
        }
        if p.readout.text() != readout {
            p.readout.set_text(&readout);
        }
        p.header.set_visible(!label.is_empty() || unit.is_some());
        if label.is_empty() {
            p.scale.update_property(&[gtk::accessible::Property::Label("Value")]);
        } else {
            p.scale.update_relation(&[gtk::accessible::Relation::LabelledBy(&[p.label.upcast_ref()])]);
        }
        p.scale.update_property(&[gtk::accessible::Property::ValueText(&readout)]);
    }
}

impl ComponentFactory for SliderFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        css::ensure();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
        root.add_css_class("openui-slider");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = gtk::Label::new(None);
        label.set_use_markup(false);
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.add_css_class("openui-field-label");
        let readout = gtk::Label::new(None);
        readout.set_xalign(1.0);
        readout.add_css_class("openui-slider-readout");
        header.append(&label);
        header.append(&readout);
        let (min, max, step) = range_of(node);
        let adj = gtk::Adjustment::new(value_of(node, min, max), min, max, step, step * 10.0, 0.0);
        let scale = gtk::Scale::new(gtk::Orientation::Horizontal, Some(&adj));
        scale.set_draw_value(false);
        scale.set_hexpand(true);
        root.append(&header);
        root.append(&scale);
        let root: gtk::Widget = root.upcast();
        Self::apply(&root, None, node);

        let handle = ctx.handle().clone();
        let readout_weak = readout.downgrade();
        scale.connect_change_value(move |scale, _scroll, value| {
            if handle.is_applying() {
                return glib::Propagation::Proceed;
            }
            let adj = scale.adjustment();
            let (min, max, step) = (adj.lower(), adj.upper(), adj.step_increment().max(f64::MIN_POSITIVE));
            let v = snap(value, min, max, step);
            if scale.value() != v {
                scale.set_value(v);
            }
            if let Some(r) = readout_weak.upgrade() {
                let unit = handle.node(|n| n.str_prop("unit").map(str::to_string)).flatten();
                r.set_text(&slider_readout(v, unit.as_deref()));
            }
            let current = handle.value("value").and_then(|j| j.as_f64());
            if current != Some(v) {
                let n = serde_json::Number::from_f64(v).map_or(serde_json::Value::Null, Into::into);
                handle.user_input("value", "slider", n);
            }
            glib::Propagation::Stop
        });
        root
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        if Self::parts(widget).is_none() {
            return UpdateOutcome::Replace;
        }
        Self::apply(widget, Some(old), new);
        UpdateOutcome::Updated
    }
}
