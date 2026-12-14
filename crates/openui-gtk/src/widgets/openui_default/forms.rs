//! Form components of the default library that have no Intelligent UI equivalent: `Form`
//! (fields, then buttons), `FormControl`, `Slider` (value is a list), `CheckBoxGroup`,
//! `SwitchGroup`, `Chips`, `OptionCards` and `EditableTable`. `Input`, `TextArea`, `Select`,
//! `RadioGroup`, `DatePicker`, `Button`, `IconButton` and `Label` use the Intelligent UI
//! factories on normalized props.
//!
//! Values go through [`crate::NodeHandle::user_input`] like every other input, so they land in
//! the enclosing `Form` (or a bound `$state`) and are checked by its rules on send. Defaults
//! (`defaultValue`, `defaultChecked`) are written once after the widget is built, as upstream
//! seeds the form state, so a send carries them even if the user never touches the control.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use super::{items, text};
use crate::bindings::ERROR_PROP;
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome, sync_box_children};
use crate::session::NodeHandle;
use crate::widgets::style::{set_state, slot_widgets, state, toggle_class};

pub(super) fn register(r: &mut Registry) {
    r.insert("Form", Rc::new(FormFactory));
    r.insert("FormControl", Rc::new(FormControlFactory));
    r.insert("Slider", Rc::new(SliderFactory));
    r.insert("CheckBoxGroup", Rc::new(ToggleGroupFactory { switches: false }));
    r.insert("SwitchGroup", Rc::new(ToggleGroupFactory { switches: true }));
    r.insert("Chips", Rc::new(ChoiceFactory { cards: false }));
    r.insert("OptionCards", Rc::new(ChoiceFactory { cards: true }));
    r.insert("EditableTable", Rc::new(EditableTableFactory));
}

/// Writes a default value once the current render is applied (inputs are ignored during it).
fn seed(handle: &NodeHandle, field_type: &'static str, value: serde_json::Value) {
    let h = handle.clone();
    glib::idle_add_local_once(move || h.user_input("value", field_type, value));
}

/// An error line under a control, shown while the node carries a validation error.
fn error_label() -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.add_css_class("openui-field-error");
    l.set_visible(false);
    l
}

fn show_error(l: &gtk::Label, node: &RenderNode) {
    match node.str_prop(ERROR_PROP) {
        Some(e) => {
            l.set_text(e);
            l.set_visible(true);
        }
        None => l.set_visible(false),
    }
}

/// `Form(name, buttons, fields)`: the fields, then the buttons, in a box with the `form` role.
/// Its `name` groups the fields (see `bindings`), and a send inside it checks their rules.
struct FormFactory;

impl ComponentFactory for FormFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(16)
            .accessible_role(gtk::AccessibleRole::Form)
            .build();
        b.add_css_class("openui-form");
        b.add_css_class("openui-d-form");
        b.update_property(&[gtk::accessible::Property::Label(&crate::bindings::form_name(node))]);
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        widget.update_property(&[gtk::accessible::Property::Label(&crate::bindings::form_name(new))]);
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(b) = widget.downcast_ref::<gtk::Box>() else { return };
        let mut ordered: Vec<MountedChild<'_>> = children.iter().filter(|c| c.slot != "buttons").copied().collect();
        ordered.extend(children.iter().filter(|c| c.slot == "buttons").copied());
        sync_box_children(b, &ordered);
    }
}

/// `FormControl(label, input, hint)`: the label (with a required marker), the input, the hint.
struct FormControlFactory;

struct ControlParts {
    label: gtk::Label,
    required: gtk::Label,
    slot: gtk::Box,
    hint: gtk::Label,
}

impl FormControlFactory {
    fn apply(p: &ControlParts, node: &RenderNode) {
        p.label.set_text(&text(node, "label").unwrap_or_default());
        let required = match node.prop("input") {
            Some(PropValue::Node(n)) => crate::bindings::is_required(n),
            _ => false,
        };
        p.required.set_visible(required);
        match text(node, "hint") {
            Some(h) => {
                p.hint.set_text(&h);
                p.hint.set_visible(true);
            }
            None => p.hint.set_visible(false),
        }
    }
}

impl ComponentFactory for FormControlFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
        b.add_css_class("openui-d-formcontrol");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_wrap(true);
        label.add_css_class("openui-field-label");
        let required: gtk::Label = crate::widgets::decorative();
        required.set_text("*");
        required.add_css_class("openui-required");
        head.append(&label);
        head.append(&required);
        let slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let hint = gtk::Label::new(None);
        hint.set_xalign(0.0);
        hint.set_wrap(true);
        hint.add_css_class("openui-field-description");
        b.append(&head);
        b.append(&slot);
        b.append(&hint);
        let p = ControlParts { label, required, slot, hint };
        Self::apply(&p, node);
        set_state(&b, p);
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(p) = state::<ControlParts>(widget) else { return UpdateOutcome::Replace };
        Self::apply(&p.borrow(), new);
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(p) = state::<ControlParts>(widget) else { return };
        let p = p.borrow();
        sync_box_children(&p.slot, children);
        // The input's accessible label is the control's label.
        for c in children {
            c.widget.update_relation(&[gtk::accessible::Relation::LabelledBy(&[p.label.upcast_ref()])]);
            label_popup_buttons(&c.widget, &p.label);
        }
    }
}

/// A dropdown or menu button inside a form control takes focus on its inner toggle button;
/// both get the control's label, or a screen reader would announce an unnamed button.
fn label_popup_buttons(w: &gtk::Widget, label: &gtk::Label) {
    let popup = w.is::<gtk::DropDown>() || w.is::<gtk::MenuButton>();
    let mut c = w.first_child();
    while let Some(child) = c {
        if popup && child.is::<gtk::ToggleButton>() {
            child.update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
        }
        label_popup_buttons(&child, label);
        c = child.next_sibling();
    }
    if popup {
        w.update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
    }
}

// ---------------------------------------------------------------------------------------------
// Slider

/// `Slider(name, variant, min, max, step, defaultValue, label, rules, value)`: one native
/// `GtkScale` per value (a two-value range shows two scales, from and to); `discrete` puts a
/// mark on every step (up to 20). The value is a list of numbers, as upstream.
struct SliderFactory;

struct SliderParts {
    label: gtk::Label,
    readout: gtk::Label,
    scales: gtk::Box,
    error: gtk::Label,
    shape: (f64, f64, f64, bool, usize),
}

fn slider_values(node: &RenderNode, min: f64) -> Vec<f64> {
    let from = |v: Option<&PropValue>| -> Vec<f64> { items(v).into_iter().filter_map(super::number).collect() };
    let mut v = match node.prop("value") {
        Some(PropValue::Binding { value, .. }) => {
            value.as_array().map(|a| a.iter().filter_map(serde_json::Value::as_f64).collect()).unwrap_or_default()
        }
        Some(PropValue::Number(n)) => vec![*n],
        other => from(other),
    };
    if v.is_empty() {
        v = from(node.prop("defaultValue"));
    }
    if v.is_empty() {
        v = vec![min];
    }
    v.truncate(2);
    v
}

fn slider_shape(node: &RenderNode) -> (f64, f64, f64, bool, usize) {
    let (min, max, step) =
        crate::bindings::slider_range(node.f64_prop("min"), node.f64_prop("max"), node.f64_prop("step"));
    let discrete = node.str_prop("variant") == Some("discrete");
    (min, max, step, discrete, slider_values(node, min).len())
}

fn readout(values: &[f64]) -> String {
    values.iter().map(|v| crate::bindings::number_text(*v)).collect::<Vec<_>>().join(" – ")
}

impl SliderFactory {
    fn scales(p: &SliderParts) -> Vec<gtk::Scale> {
        let mut out = Vec::new();
        let mut c = p.scales.first_child();
        while let Some(w) = c {
            c = w.next_sibling();
            if let Ok(s) = w.downcast::<gtk::Scale>() {
                out.push(s);
            }
        }
        out
    }

    fn apply(p: &SliderParts, node: &RenderNode) {
        let label = text(node, "label");
        p.label.set_text(label.as_deref().unwrap_or(""));
        p.label.set_visible(label.is_some());
        let values = slider_values(node, p.shape.0);
        p.readout.set_text(&readout(&values));
        let scales = Self::scales(p);
        if let [one] = scales.as_slice() {
            // A lone scale is named by the slider's label (a range's two say From / To).
            let name = label.clone().unwrap_or_else(|| crate::bindings::form_name(node));
            one.update_property(&[gtk::accessible::Property::Label(&name)]);
        }
        for (s, v) in scales.iter().zip(&values) {
            if (s.value() - v).abs() > f64::EPSILON {
                s.set_value(*v);
            }
        }
        show_error(&p.error, node);
    }
}

impl ComponentFactory for SliderFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let shape = slider_shape(node);
        let (min, max, step, discrete, count) = shape;
        let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
        b.add_css_class("openui-d-slider");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.add_css_class("openui-field-label");
        let readout_l = gtk::Label::new(None);
        readout_l.add_css_class("openui-slider-readout");
        head.append(&label);
        head.append(&readout_l);
        let scales = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let values = Rc::new(RefCell::new(slider_values(node, min)));
        for i in 0..count {
            let s = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, max, step);
            s.set_draw_value(false);
            s.set_hexpand(true);
            s.set_value(values.borrow().get(i).copied().unwrap_or(min));
            if count == 2 {
                s.update_property(&[gtk::accessible::Property::Label(if i == 0 { "From" } else { "To" })]);
            }
            if discrete && ((max - min) / step) <= 20.0 {
                let mut v = min;
                while v <= max + step / 2.0 {
                    s.add_mark(v, gtk::PositionType::Bottom, None);
                    v += step;
                }
            }
            let h = ctx.handle().clone();
            let vals = values.clone();
            let rd = readout_l.clone();
            s.connect_value_changed(move |s| {
                if h.is_applying() {
                    return;
                }
                let v = crate::bindings::snap(s.value(), min, max, step);
                {
                    let mut vs = vals.borrow_mut();
                    if vs.len() <= i {
                        vs.resize(i + 1, min);
                    }
                    vs[i] = v;
                    if vs.len() == 2 && vs[0] > vs[1] {
                        vs.swap(0, 1);
                    }
                }
                rd.set_text(&readout(&vals.borrow()));
                let json = serde_json::Value::Array(vals.borrow().iter().map(|v| serde_json::json!(v)).collect());
                h.user_input("value", "slider", json);
            });
            scales.append(&s);
        }
        let error = error_label();
        b.append(&head);
        b.append(&scales);
        b.append(&error);
        let p = SliderParts { label, readout: readout_l, scales, error, shape };
        Self::apply(&p, node);
        set_state(&b, p);
        let bound = matches!(node.prop("value"), Some(PropValue::Binding { .. }));
        if !bound && node.prop("value").is_none() {
            let init = serde_json::Value::Array(values.borrow().iter().map(|v| serde_json::json!(v)).collect());
            seed(ctx.handle(), "slider", init);
        }
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(p) = state::<SliderParts>(widget) else { return UpdateOutcome::Replace };
        if p.borrow().shape != slider_shape(new) {
            return UpdateOutcome::Replace;
        }
        Self::apply(&p.borrow(), new);
        UpdateOutcome::Updated
    }
}

/// Test hook: the scales of a default-library `Slider`.
pub fn slider_scales(widget: &gtk::Widget) -> Vec<gtk::Scale> {
    state::<SliderParts>(widget).map(|p| SliderFactory::scales(&p.borrow())).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// CheckBoxGroup and SwitchGroup

/// The `{label, description, name, defaultChecked, value, title, subtitle, icon, disabled}`
/// maps normalization made from the items.
fn option_items(node: &RenderNode) -> Vec<indexmap::IndexMap<String, PropValue>> {
    items(node.prop("items"))
        .into_iter()
        .filter_map(|v| match v {
            PropValue::Map(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn get(m: &indexmap::IndexMap<String, PropValue>, k: &str) -> Option<String> {
    m.get(k).and_then(PropValue::to_display_text).filter(|s| !s.is_empty())
}

/// `CheckBoxGroup(name, items, rules, value)` and `SwitchGroup(name, items, variant, value)`:
/// one `GtkCheckButton` / `GtkSwitch` row per item; the value is a map item name → checked.
struct ToggleGroupFactory {
    switches: bool,
}

struct ToggleParts {
    rows: gtk::Box,
    error: gtk::Label,
    /// (item name, checked) per row, in order.
    toggles: Vec<(String, gtk::Widget)>,
    shape: Vec<String>,
    state: Rc<RefCell<serde_json::Map<String, serde_json::Value>>>,
}

fn toggle_value(node: &RenderNode) -> Option<serde_json::Map<String, serde_json::Value>> {
    match node.prop("value") {
        Some(PropValue::Binding { value: serde_json::Value::Object(m), .. }) => Some(m.clone()),
        Some(v @ PropValue::Map(_)) => crate::bindings::prop_json(v).as_object().cloned(),
        _ => None,
    }
}

fn set_toggle(w: &gtk::Widget, on: bool) {
    if let Some(c) = w.downcast_ref::<gtk::CheckButton>() {
        if c.is_active() != on {
            c.set_active(on);
        }
    } else if let Some(s) = w.downcast_ref::<gtk::Switch>()
        && s.is_active() != on
    {
        s.set_active(on);
    }
}

impl ToggleGroupFactory {
    fn shape(node: &RenderNode) -> Vec<String> {
        option_items(node).iter().map(|m| format!("{:?}", m)).collect()
    }
}

impl ComponentFactory for ToggleGroupFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
        b.add_css_class(if self.switches { "openui-d-switchgroup" } else { "openui-d-checkboxgroup" });
        let variant = node.str_prop("variant").filter(|v| ["clear", "card", "sunk"].contains(v)).unwrap_or("clear");
        b.add_css_class(&format!("openui-d-surface-{variant}"));
        let rows = gtk::Box::new(gtk::Orientation::Vertical, if self.switches { 2 } else { 8 });
        let items = option_items(node);
        let mut defaults = serde_json::Map::new();
        for (i, m) in items.iter().enumerate() {
            let name = get(m, "name").unwrap_or_else(|| i.to_string());
            defaults.insert(
                name,
                serde_json::Value::Bool(m.get("defaultChecked").and_then(PropValue::as_bool).unwrap_or(false)),
            );
        }
        let stored = toggle_value(node);
        let current = Rc::new(RefCell::new(stored.clone().unwrap_or_else(|| defaults.clone())));
        let mut toggles = Vec::new();
        for (i, m) in items.iter().enumerate() {
            let name = get(m, "name").unwrap_or_else(|| i.to_string());
            let title = get(m, "label").unwrap_or_else(|| name.clone());
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            row.add_css_class("openui-d-toggle-row");
            let text_col = gtk::Box::new(gtk::Orientation::Vertical, 1);
            text_col.set_hexpand(true);
            let t = gtk::Label::new(Some(&title));
            t.set_xalign(0.0);
            t.set_wrap(true);
            t.add_css_class("openui-d-toggle-title");
            text_col.append(&t);
            if let Some(d) = get(m, "description") {
                let l = gtk::Label::new(Some(&d));
                l.set_xalign(0.0);
                l.set_wrap(true);
                l.add_css_class("openui-field-description");
                text_col.append(&l);
            }
            let on = current.borrow().get(&name).and_then(serde_json::Value::as_bool).unwrap_or(false);
            let h = ctx.handle().clone();
            let cur = current.clone();
            let n2 = name.clone();
            let widget: gtk::Widget = if self.switches {
                let s = gtk::Switch::new();
                s.set_active(on);
                s.set_valign(gtk::Align::Center);
                s.update_property(&[gtk::accessible::Property::Label(&title)]);
                s.connect_active_notify(move |s| {
                    if h.is_applying() {
                        return;
                    }
                    cur.borrow_mut().insert(n2.clone(), serde_json::Value::Bool(s.is_active()));
                    h.user_input("value", "switch-group", serde_json::Value::Object(cur.borrow().clone()));
                });
                row.append(&text_col);
                row.append(&s);
                s.upcast()
            } else {
                let c = gtk::CheckButton::new();
                c.set_active(on);
                c.set_valign(gtk::Align::Start);
                c.update_property(&[gtk::accessible::Property::Label(&title)]);
                c.connect_toggled(move |c| {
                    if h.is_applying() {
                        return;
                    }
                    cur.borrow_mut().insert(n2.clone(), serde_json::Value::Bool(c.is_active()));
                    h.user_input("value", "checkbox-group", serde_json::Value::Object(cur.borrow().clone()));
                });
                row.append(&c);
                row.append(&text_col);
                c.upcast()
            };
            rows.append(&row);
            toggles.push((name, widget));
        }
        let error = error_label();
        b.append(&rows);
        b.append(&error);
        show_error(&error, node);
        if stored.is_none() && !matches!(node.prop("value"), Some(PropValue::Binding { .. })) {
            seed(
                ctx.handle(),
                if self.switches { "switch-group" } else { "checkbox-group" },
                serde_json::Value::Object(defaults),
            );
        }
        set_state(&b, ToggleParts { rows, error, toggles, shape: Self::shape(node), state: current });
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(p) = state::<ToggleParts>(widget) else { return UpdateOutcome::Replace };
        let p = p.borrow();
        if p.shape != Self::shape(new) {
            return UpdateOutcome::Replace;
        }
        if let Some(v) = toggle_value(new) {
            for (name, w) in &p.toggles {
                set_toggle(w, v.get(name).and_then(serde_json::Value::as_bool).unwrap_or(false));
            }
            *p.state.borrow_mut() = v;
        }
        show_error(&p.error, new);
        let _ = &p.rows;
        UpdateOutcome::Updated
    }
}

// ---------------------------------------------------------------------------------------------
// Chips and OptionCards

/// `Chips(name, type, items, rules, defaultValue)` and `OptionCards(...)`: toggle buttons, one
/// per item (pills with an optional icon, or cards with an icon or image, title and subtitle);
/// `single` keeps one selected, `multiple` any number. The value is the selected value (single)
/// or the list of selected values (multiple).
struct ChoiceFactory {
    cards: bool,
}

struct ChoiceParts {
    flow: gtk::FlowBox,
    buttons: Vec<(String, gtk::ToggleButton, gtk::Box)>,
    error: gtk::Label,
    shape: Vec<String>,
    /// The item index of each child in `images`, in order.
    image_index: Vec<usize>,
}

fn image_indexes(node: &RenderNode) -> Vec<usize> {
    items(node.prop("images"))
        .into_iter()
        .map(|v| match v {
            PropValue::Node(n) => n.f64_prop("__index").map_or(usize::MAX, |i| i as usize),
            _ => usize::MAX,
        })
        .collect()
}

fn choice_defaults(node: &RenderNode) -> Vec<String> {
    match node.prop("defaultValue") {
        Some(PropValue::List(v)) => v.iter().filter_map(PropValue::to_display_text).collect(),
        Some(v) => v.to_display_text().filter(|s| !s.is_empty()).into_iter().collect(),
        None => Vec::new(),
    }
}

impl ChoiceFactory {
    fn shape(node: &RenderNode) -> Vec<String> {
        let mut s: Vec<String> = option_items(node).iter().map(|m| format!("{:?}", m)).collect();
        s.push(node.str_prop("type").unwrap_or("single").to_string());
        s
    }

    fn value_of(buttons: &[(String, gtk::ToggleButton, gtk::Box)], multiple: bool) -> serde_json::Value {
        let on: Vec<serde_json::Value> = buttons
            .iter()
            .filter(|(_, b, _)| b.is_active())
            .map(|(v, _, _)| serde_json::Value::String(v.clone()))
            .collect();
        if multiple { serde_json::Value::Array(on) } else { on.into_iter().next().unwrap_or(serde_json::Value::Null) }
    }
}

impl ComponentFactory for ChoiceFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let multiple = node.str_prop("type") == Some("multiple");
        let field_type = if self.cards { "option-cards" } else { "chips" };
        let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
        b.add_css_class(if self.cards { "openui-d-optioncards" } else { "openui-d-chips" });
        let flow = gtk::FlowBox::new();
        flow.set_selection_mode(gtk::SelectionMode::None);
        flow.set_homogeneous(self.cards);
        flow.set_column_spacing(8);
        flow.set_row_spacing(8);
        flow.set_max_children_per_line(if self.cards { 3 } else { 32 });
        flow.set_min_children_per_line(1);
        let defaults = choice_defaults(node);
        let syncing = Rc::new(Cell::new(false));
        let mut buttons: Vec<(String, gtk::ToggleButton, gtk::Box)> = Vec::new();
        let all: Rc<RefCell<Vec<(String, gtk::ToggleButton, gtk::Box)>>> = Rc::new(RefCell::new(Vec::new()));
        for (i, m) in option_items(node).iter().enumerate() {
            let value = get(m, "value").unwrap_or_else(|| i.to_string());
            let title = get(m, "title").or_else(|| get(m, "label")).unwrap_or_else(|| value.clone());
            let tb = gtk::ToggleButton::new();
            tb.add_css_class(if self.cards { "openui-d-optioncard" } else { "openui-d-chip" });
            let inner =
                gtk::Box::new(if self.cards { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 6);
            let media = gtk::Box::new(gtk::Orientation::Vertical, 0);
            media.set_halign(gtk::Align::Start);
            if !self.cards {
                media.set_valign(gtk::Align::Center);
            }
            if let Some(icon) = get(m, "icon") {
                let img: gtk::Image = crate::widgets::decorative();
                img.set_pixel_size(if self.cards { 22 } else { 15 });
                crate::widgets::data::icon::set_image(&img, Some(&icon));
                media.append(&img);
            }
            inner.append(&media);
            let t = gtk::Label::new(Some(&title));
            t.set_xalign(0.0);
            t.set_wrap(true);
            t.add_css_class(if self.cards { "openui-d-optioncard-title" } else { "openui-d-chip-label" });
            inner.append(&t);
            if self.cards
                && let Some(sub) = get(m, "subtitle")
            {
                let l = gtk::Label::new(Some(&sub));
                l.set_xalign(0.0);
                l.set_wrap(true);
                l.add_css_class("openui-field-description");
                inner.append(&l);
            }
            tb.set_child(Some(&inner));
            // A button with a box child gets no name from its content in GTK 4.14.
            tb.update_property(&[gtk::accessible::Property::Label(&title)]);
            tb.set_active(defaults.contains(&value));
            tb.set_sensitive(m.get("disabled").and_then(PropValue::as_bool) != Some(true));
            let h = ctx.handle().clone();
            let all2 = all.clone();
            let sync = syncing.clone();
            let me = value.clone();
            tb.connect_toggled(move |t| {
                if sync.get() || h.is_applying() {
                    return;
                }
                if !multiple && t.is_active() {
                    sync.set(true);
                    for (v, other, _) in all2.borrow().iter() {
                        if *v != me && other.is_active() {
                            other.set_active(false);
                        }
                    }
                    sync.set(false);
                }
                let value = Self::value_of(&all2.borrow(), multiple);
                h.user_input("value", field_type, value);
            });
            flow.append(&tb);
            buttons.push((value, tb, media));
        }
        *all.borrow_mut() = buttons.clone();
        let error = error_label();
        b.append(&flow);
        b.append(&error);
        show_error(&error, node);
        if !defaults.is_empty() {
            seed(ctx.handle(), field_type, Self::value_of(&buttons, multiple));
        }
        set_state(&b, ChoiceParts { flow, buttons, error, shape: Self::shape(node), image_index: image_indexes(node) });
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(p) = state::<ChoiceParts>(widget) else { return UpdateOutcome::Replace };
        if p.borrow().shape != Self::shape(new) {
            return UpdateOutcome::Replace;
        }
        show_error(&p.borrow().error, new);
        p.borrow_mut().image_index = image_indexes(new);
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        // OptionCard images (normalized into `images`, each with its item index).
        let Some(p) = state::<ChoiceParts>(widget) else { return };
        let p = p.borrow();
        let images = slot_widgets(children, "images");
        let indexes = p.image_index.clone();
        for (k, (_, _, media)) in p.buttons.iter().enumerate() {
            let want: Vec<gtk::Widget> =
                images.iter().zip(&indexes).filter(|(_, i)| **i == k).map(|(w, _)| w.clone()).collect();
            let mut c = media.first_child();
            while let Some(w) = c {
                c = w.next_sibling();
                if w.is::<gtk::Image>() {
                    continue;
                }
                if !want.contains(&w) {
                    media.remove(&w);
                }
            }
            for w in want {
                if w.parent().is_none() {
                    w.set_size_request(120, -1);
                    media.append(&w);
                }
            }
        }
        let _ = &p.flow;
    }
}

/// Test hook: the toggle buttons of a `Chips` or `OptionCards` widget, by value.
pub fn choice_buttons(widget: &gtk::Widget) -> Vec<(String, gtk::ToggleButton)> {
    state::<ChoiceParts>(widget)
        .map(|p| p.borrow().buttons.iter().map(|(v, b, _)| (v.clone(), b.clone())).collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// EditableTable

/// `EditableTable(name, columns, data)`: a grid of native cells (`GtkEntry` for text, number,
/// URL and date columns, `GtkDropDown` for select columns). Edits count changed cells; **Reset**
/// restores the rows and **Save Changes** writes them (`{id, values}` rows) to the field named
/// after the table and sends "Save Changes", as upstream.
struct EditableTableFactory;

#[derive(Clone)]
struct Column {
    kind: String,
    header: String,
    options: Vec<(String, String)>,
}

struct TableState {
    columns: Vec<Column>,
    ids: Vec<String>,
    baseline: Vec<Vec<String>>,
    cells: Vec<Vec<gtk::Widget>>,
    bar: gtk::Box,
    count: gtk::Label,
    shape: String,
}

fn columns_of(node: &RenderNode) -> Vec<Column> {
    items(node.prop("columns"))
        .into_iter()
        .filter_map(|c| match c {
            PropValue::Map(m) => Some(Column {
                kind: get(m, "type").unwrap_or_else(|| "text".into()),
                header: get(m, "header").or_else(|| get(m, "key")).unwrap_or_default(),
                options: items(m.get("options"))
                    .into_iter()
                    .filter_map(|o| {
                        Some((super::field_text(o, "value")?, super::field_text(o, "label").unwrap_or_default()))
                    })
                    .collect(),
            }),
            _ => None,
        })
        .collect()
}

fn rows_of(node: &RenderNode, ncol: usize) -> (Vec<String>, Vec<Vec<String>>) {
    let mut ids = Vec::new();
    let mut rows = Vec::new();
    for (i, r) in items(node.prop("data")).into_iter().enumerate() {
        let PropValue::Map(m) = r else { continue };
        ids.push(get(m, "id").unwrap_or_else(|| (i + 1).to_string()));
        let mut vals: Vec<String> =
            items(m.get("values")).into_iter().map(|v| v.to_display_text().unwrap_or_default()).collect();
        vals.resize(ncol, String::new());
        rows.push(vals);
    }
    (ids, rows)
}

fn cell_text(w: &gtk::Widget, col: &Column) -> String {
    if let Some(e) = w.downcast_ref::<gtk::Entry>() {
        return e.text().to_string();
    }
    if let Some(d) = w.downcast_ref::<gtk::DropDown>() {
        return col.options.get(d.selected() as usize).map(|o| o.0.clone()).unwrap_or_default();
    }
    String::new()
}

fn set_cell(w: &gtk::Widget, col: &Column, v: &str) {
    if let Some(e) = w.downcast_ref::<gtk::Entry>() {
        e.set_text(v);
    } else if let Some(d) = w.downcast_ref::<gtk::DropDown>() {
        d.set_selected(col.options.iter().position(|o| o.0 == v).map_or(gtk::INVALID_LIST_POSITION, |p| p as u32));
    }
}

fn table_changes(st: &TableState) -> usize {
    st.cells
        .iter()
        .enumerate()
        .map(|(r, row)| {
            row.iter().enumerate().filter(|(c, w)| cell_text(w, &st.columns[*c]) != st.baseline[r][*c]).count()
        })
        .sum()
}

fn refresh_bar(st: &TableState) {
    let n = table_changes(st);
    st.count.set_text(&format!("{n} {} changed", if n == 1 { "cell" } else { "cells" }));
    st.bar.set_visible(n > 0);
}

fn table_json(st: &TableState) -> serde_json::Value {
    let rows = st
        .cells
        .iter()
        .enumerate()
        .map(|(r, row)| {
            let values: Vec<serde_json::Value> = row
                .iter()
                .enumerate()
                .map(|(c, w)| {
                    let t = cell_text(w, &st.columns[c]);
                    if st.columns[c].kind == "number"
                        && let Ok(n) = t.trim().parse::<f64>()
                    {
                        return serde_json::json!(n);
                    }
                    serde_json::Value::String(t)
                })
                .collect();
            serde_json::json!({ "id": st.ids[r], "values": values })
        })
        .collect();
    serde_json::Value::Array(rows)
}

impl ComponentFactory for EditableTableFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let columns = columns_of(node);
        let (ids, rows) = rows_of(node, columns.len());
        let outer = gtk::Box::new(gtk::Orientation::Vertical, 8);
        outer.add_css_class("openui-d-editabletable");
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_vscrollbar_policy(gtk::PolicyType::Never);
        scroll.set_propagate_natural_height(true);
        let grid = gtk::Grid::new();
        grid.add_css_class("openui-d-etable-grid");
        grid.set_column_spacing(0);
        grid.set_row_spacing(0);
        for (c, col) in columns.iter().enumerate() {
            let h = gtk::Label::new(Some(&col.header));
            h.set_xalign(0.0);
            h.add_css_class("openui-d-etable-head");
            h.set_hexpand(true);
            grid.attach(&h, c as i32, 0, 1, 1);
        }
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        bar.add_css_class("openui-d-etable-bar");
        let count = gtk::Label::new(None);
        count.set_hexpand(true);
        count.set_xalign(0.0);
        let reset = gtk::Button::with_label("Reset");
        reset.add_css_class("openui-button");
        reset.add_css_class("openui-btn-outline");
        let save = gtk::Button::with_label("Save Changes");
        save.add_css_class("openui-button");
        save.add_css_class("suggested-action");
        bar.append(&count);
        bar.append(&reset);
        bar.append(&save);
        bar.set_visible(false);
        let st = set_state(
            &outer,
            TableState {
                columns: columns.clone(),
                ids,
                baseline: rows.clone(),
                cells: Vec::new(),
                bar: bar.clone(),
                count,
                shape: format!("{:?}", node.prop("columns")),
            },
        );
        let mut cells = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let mut line = Vec::new();
            for (c, col) in columns.iter().enumerate() {
                let w: gtk::Widget = if col.kind == "select" {
                    let labels: Vec<&str> = col.options.iter().map(|o| o.1.as_str()).collect();
                    let d = gtk::DropDown::from_strings(&labels);
                    let weak = Rc::downgrade(&st);
                    d.connect_selected_notify(move |_| {
                        if let Some(st) = weak.upgrade() {
                            refresh_bar(&st.borrow());
                        }
                    });
                    d.upcast()
                } else {
                    let e = gtk::Entry::new();
                    e.set_input_purpose(match col.kind.as_str() {
                        "number" => gtk::InputPurpose::Number,
                        "url" => gtk::InputPurpose::Url,
                        _ => gtk::InputPurpose::FreeForm,
                    });
                    if col.kind == "date-single" {
                        e.set_placeholder_text(Some("YYYY-MM-DD"));
                    }
                    let weak = Rc::downgrade(&st);
                    e.connect_changed(move |_| {
                        if let Some(st) = weak.upgrade() {
                            refresh_bar(&st.borrow());
                        }
                    });
                    e.upcast()
                };
                w.add_css_class("openui-d-etable-cell");
                w.update_property(&[gtk::accessible::Property::Label(&format!("{} row {}", col.header, r + 1))]);
                set_cell(&w, col, &row[c]);
                grid.attach(&w, c as i32, r as i32 + 1, 1, 1);
                line.push(w);
            }
            cells.push(line);
        }
        st.borrow_mut().cells = cells;
        let weak = Rc::downgrade(&st);
        reset.connect_clicked(move |_| {
            if let Some(st) = weak.upgrade() {
                let st = st.borrow();
                for (r, row) in st.cells.iter().enumerate() {
                    for (c, w) in row.iter().enumerate() {
                        set_cell(w, &st.columns[c], &st.baseline[r][c]);
                    }
                }
                refresh_bar(&st);
            }
        });
        let weak = Rc::downgrade(&st);
        let h = ctx.handle().clone();
        save.connect_clicked(move |_| {
            let Some(st) = weak.upgrade() else { return };
            let json = table_json(&st.borrow());
            h.user_input("value", "editable-table", json);
            h.activate_with("action", Some("Save Changes"), true);
            let mut s = st.borrow_mut();
            let now: Vec<Vec<String>> = s
                .cells
                .iter()
                .map(|row| row.iter().enumerate().map(|(c, w)| cell_text(w, &s.columns[c])).collect())
                .collect();
            s.baseline = now;
            refresh_bar(&s);
        });
        scroll.set_child(Some(&grid));
        outer.append(&scroll);
        outer.append(&bar);
        toggle_class(&outer, "openui-d-etable-empty", rows.is_empty());
        outer.upcast()
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(st) = state::<TableState>(widget) else { return UpdateOutcome::Replace };
        // New columns or rows (streaming): build again. Edits in progress live in the widgets.
        if st.borrow().shape != format!("{:?}", new.prop("columns")) || old.prop("data") != new.prop("data") {
            return UpdateOutcome::Replace;
        }
        UpdateOutcome::Updated
    }
}

/// Test hook: the cell widgets of an `EditableTable`, row by row.
pub fn editable_cells(widget: &gtk::Widget) -> Vec<Vec<gtk::Widget>> {
    state::<TableState>(widget).map(|s| s.borrow().cells.clone()).unwrap_or_default()
}
