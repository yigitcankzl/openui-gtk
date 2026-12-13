//! Two-way binding, form fields and validation, as pure functions (no GTK types).
//!
//! The upstream Intelligent UI library decides these rules in its React bindings
//! (`packages/libraries/intelligent-ui/src/lib/controls.ts` and `@openuidev/react-lang`'s
//! `useStateField` / `useFormValidation`, pinned in `UPSTREAM.md`). This module ports them:
//!
//! - **Value props.** An input's value prop (`value`, `checked`, `seconds`) bound to a `$name`
//!   reads and writes that state. Otherwise the input is a *form field*: it shows the field's
//!   stored value (or the literal prop until the person edits it) and writes into the nearest
//!   `Form` (spec section 5.3), or into page-level state outside any form.
//! - **Field names.** A field is stored under its `name` prop (libraries such as the
//!   conformance library have one), else its statement name, else its label, else its widget
//!   key (upstream `useFieldName`).
//! - **Form names.** A `Form` names its subtree by its `name` prop, else its statement name,
//!   else its widget key (upstream uses `statementId ?? useId()`).
//! - **Rules** (spec section 5.4) apply only inside a `Form`. A field is checked when it loses
//!   focus, its error clears when it is edited, and a *send* inside the form (no plan, or a
//!   plan with `@ToAssistant`, a library action or `@Run` of a mutation) checks every field
//!   first and does nothing while one fails. A plan of only `@Set`/`@Reset`/query `@Run` never
//!   validates (upstream `useRunAction`).
//!
//! Before each render the session *annotates* the evaluated tree: unbound value props get the
//! stored field value, and inputs get reserved props (see [`ERROR_PROP`], [`FORM_PROP`],
//! [`STREAMING_PROP`]) so factories redraw errors and streaming state through the normal
//! `update` path.

use std::collections::HashMap;

use crate::node::{ActionPlan, PropValue, RenderNode, format_number};

/// Reserved prop: the field's current validation error (a string), present only when failing.
pub const ERROR_PROP: &str = "__openui_error";
/// Reserved prop: the name of the `Form` around an input or action control, when there is one.
pub const FORM_PROP: &str = "__openui_form";
/// Reserved prop: `true` on action controls (and `Timer`) while the program is still streaming;
/// they are disabled then, like upstream (`useIsStreaming`), so no action runs on a partial
/// program.
pub const STREAMING_PROP: &str = "__openui_streaming";

/// Built-in input components: the prop holding their value and the `componentType` stored with
/// their form field. Libraries may mark more value props with `$binding<...>` signatures; those
/// are found through [`value_prop`] too.
pub(crate) const INPUTS: &[(&str, &str, &str)] = &[
    ("Input", "value", "input"),
    ("TextArea", "value", "textarea"),
    ("Select", "value", "select"),
    ("SegmentedControl", "value", "segmented-control"),
    ("Slider", "value", "slider"),
    ("Checkbox", "checked", "checkbox"),
    ("RadioGroup", "value", "radio-group"),
    ("DatePicker", "value", "date-picker"),
    ("Timer", "seconds", "timer"),
    // Default library choice controls without a `$binding` param (their rules still apply).
    ("Chips", "value", "chips"),
    ("OptionCards", "value", "option-cards"),
];

/// Components whose activation runs an action plan.
pub(crate) const ACTION_COMPONENTS: &[&str] = &["Button", "IconButton", "Pressable", "Timer"];

/// The value prop of `component`: the built-in table, else the first bindable param.
pub(crate) fn value_prop<'a>(lib: &'a openui_lang::Library, component: &'a str) -> Option<&'a str> {
    if let Some((_, prop, _)) = INPUTS.iter().find(|(c, ..)| *c == component) {
        return Some(prop);
    }
    lib.components.get(component)?.params.iter().find(|p| p.bindable).map(|p| p.name.as_str())
}

/// The name a `Form` gives its subtree.
pub(crate) fn form_name(form: &RenderNode) -> String {
    form.prop("name")
        .and_then(PropValue::to_display_text)
        .filter(|s| !s.is_empty())
        .or_else(|| form.statement.clone())
        .unwrap_or_else(|| form.key.to_string())
}

/// The name an input's form field is stored under.
pub(crate) fn field_name(node: &RenderNode) -> String {
    let text = |p: &str| node.prop(p).and_then(PropValue::to_display_text).filter(|s| !s.is_empty());
    text("name").or_else(|| node.statement.clone()).or_else(|| text("label")).unwrap_or_else(|| node.key.to_string())
}

/// A prop value as JSON (bindings give their current value; nodes and plans give null).
pub(crate) fn prop_json(v: &PropValue) -> serde_json::Value {
    use serde_json::Value as J;
    match v {
        PropValue::Null | PropValue::Node(_) | PropValue::Action(_) => J::Null,
        PropValue::Bool(b) => J::Bool(*b),
        PropValue::Number(n) => serde_json::Number::from_f64(*n).map_or(J::Null, J::Number),
        PropValue::String(s) => J::String(s.clone()),
        PropValue::List(items) => J::Array(items.iter().map(prop_json).collect()),
        PropValue::Map(m) => J::Object(m.iter().map(|(k, v)| (k.clone(), prop_json(v))).collect()),
        PropValue::Binding { value, .. } => value.clone(),
    }
}

/// JSON as a prop value (the inverse of [`prop_json`] for plain data).
pub(crate) fn json_prop(v: &serde_json::Value) -> PropValue {
    use serde_json::Value as J;
    match v {
        J::Null => PropValue::Null,
        J::Bool(b) => PropValue::Bool(*b),
        J::Number(n) => PropValue::Number(n.as_f64().unwrap_or(f64::NAN)),
        J::String(s) => PropValue::String(s.clone()),
        J::Array(items) => PropValue::List(items.iter().map(json_prop).collect()),
        J::Object(m) => PropValue::Map(m.iter().map(|(k, v)| (k.clone(), json_prop(v))).collect()),
    }
}

/// The parsed `rules` prop of an input (spec section 5.4).
pub(crate) fn rules_of(node: &RenderNode) -> Vec<openui_lang::rules::Rule> {
    match node.prop("rules") {
        Some(v @ PropValue::Map(_)) => openui_lang::rules::parse(&openui_lang::Value::from_json(&prop_json(v))),
        _ => Vec::new(),
    }
}

/// Whether `rules` include `required`.
pub(crate) fn is_required(node: &RenderNode) -> bool {
    rules_of(node).iter().any(|r| r.kind == "required")
}

/// The value the rules check for an input: its current value, with upstream's adjustments
/// (a checkbox counts as empty unless ticked; choice controls count null as `""`).
pub(crate) fn validation_value(node: &RenderNode, value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value as J;
    match node.component.as_str() {
        "Checkbox" => {
            if value == &J::Bool(true) {
                J::Bool(true)
            } else {
                J::String(String::new())
            }
        }
        "Select" | "RadioGroup" | "SegmentedControl" => match value {
            J::Null => J::String(String::new()),
            J::String(_) => value.clone(),
            other => J::String(json_display(other)),
        },
        _ => value.clone(),
    }
}

/// The first failing rule's message for `value`, or `None` when it passes.
pub(crate) fn check(node: &RenderNode, value: &serde_json::Value) -> Option<String> {
    let rules = rules_of(node);
    if rules.is_empty() {
        return None;
    }
    let v = openui_lang::Value::from_json(&validation_value(node, value));
    openui_lang::rules::check(&v, &rules)
}

/// Whether running `plan` (or a control without a plan) sends something on, so a form checks
/// its fields first: a `@ToAssistant`, a library action or a mutation `@Run` (upstream `sends`).
pub(crate) fn plan_sends(plan: Option<&ActionPlan>) -> bool {
    use openui_lang::Step;
    match plan {
        None => true,
        Some(p) => {
            p.0.steps
                .iter()
                .any(|s| matches!(s, Step::ToAssistant { .. } | Step::Custom { .. } | Step::Run { mutation: true, .. }))
        }
    }
}

/// How the session annotates a tree before rendering it.
pub(crate) struct Annotation<'a> {
    pub lib: &'a openui_lang::Library,
    /// A form field's stored value (`form`, `name`), unwrapped; `Null` when never written.
    pub field: &'a dyn Fn(Option<&str>, &str) -> serde_json::Value,
    /// Current validation errors by (form, field).
    pub errors: &'a HashMap<(String, String), String>,
    pub streaming: bool,
}

/// Fills unbound value props with stored field values and adds the reserved props.
pub(crate) fn annotate(node: &mut RenderNode, form: Option<&str>, a: &Annotation<'_>) {
    let inner_form = (node.component == "Form").then(|| form_name(node));
    if let Some(prop) = value_prop(a.lib, &node.component).map(str::to_string) {
        let bound = matches!(node.prop(&prop), Some(PropValue::Binding { .. }));
        let name = field_name(node);
        if !bound {
            let stored = (a.field)(form, &name);
            if !stored.is_null() {
                node.props.insert(prop.clone(), json_prop(&stored));
            }
        }
        if let Some(f) = form {
            node.props.insert(FORM_PROP.into(), PropValue::String(f.to_string()));
            if let Some(e) = a.errors.get(&(f.to_string(), name)) {
                node.props.insert(ERROR_PROP.into(), PropValue::String(e.clone()));
            }
        }
    } else if let Some(f) = form
        && ACTION_COMPONENTS.contains(&node.component.as_str())
    {
        node.props.insert(FORM_PROP.into(), PropValue::String(f.to_string()));
    }
    if a.streaming && ACTION_COMPONENTS.contains(&node.component.as_str()) {
        node.props.insert(STREAMING_PROP.into(), PropValue::Bool(true));
    }
    let child_form = inner_form.as_deref().or(form);
    for v in node.props.values_mut() {
        annotate_value(v, child_form, a);
    }
}

fn annotate_value(v: &mut PropValue, form: Option<&str>, a: &Annotation<'_>) {
    match v {
        PropValue::Node(n) => annotate(n, form, a),
        PropValue::List(items) => items.iter_mut().for_each(|i| annotate_value(i, form, a)),
        PropValue::Map(m) => m.values_mut().for_each(|i| annotate_value(i, form, a)),
        _ => {}
    }
}

/// Every input node with rules inside `form_root` (a `Form`), stopping at nested forms.
pub(crate) fn form_fields(form_root: &RenderNode) -> Vec<&RenderNode> {
    fn walk<'a>(n: &'a RenderNode, out: &mut Vec<&'a RenderNode>, top: bool) {
        if !top && n.component == "Form" {
            return;
        }
        if INPUTS.iter().any(|(c, ..)| *c == n.component) || n.prop("rules").is_some() {
            out.push(n);
        }
        for c in n.children() {
            walk(c.node, out, false);
        }
    }
    let mut out = Vec::new();
    walk(form_root, &mut out, true);
    out
}

/// The first control in `form_root` (tree order, not inside a nested form) whose activation
/// sends: the form's default action for keyboard submit (Enter in a single-line input).
pub(crate) fn default_send(form_root: &RenderNode) -> Option<&RenderNode> {
    fn walk(n: &RenderNode, top: bool) -> Option<&RenderNode> {
        if !top && n.component == "Form" {
            return None;
        }
        if n.component == "Button" {
            let plan = plan_of(n.prop("action"));
            if plan_sends(plan.as_ref()) {
                return Some(n);
            }
        }
        n.children().into_iter().find_map(|c| walk(c.node, false))
    }
    walk(form_root, true)
}

/// An action prop as one plan: a single plan, or a list of plans run in order (spec 6.3: a
/// plain list of actions is data, a list of one-action plans).
pub(crate) fn plan_of(v: Option<&PropValue>) -> Option<ActionPlan> {
    match v? {
        PropValue::Action(p) => Some(p.clone()),
        PropValue::List(items) => {
            let mut steps = Vec::new();
            for i in items {
                if let PropValue::Action(p) = i {
                    steps.extend(p.0.steps.iter().cloned());
                }
            }
            (!steps.is_empty()).then(|| ActionPlan(std::rc::Rc::new(openui_lang::Plan { steps })))
        }
        _ => None,
    }
}

/// One option of a `Select`, `SegmentedControl` or `RadioGroup`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
}

fn json_display(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.as_f64().map(format_number).unwrap_or_default(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The options of a choice control, the way upstream's `toOption` reads them: a scalar is
/// its own value and label; an object needs a label or a value; anything else is dropped.
/// Nested lists (from `@Each`) are flattened.
pub(crate) fn choices(v: Option<&PropValue>) -> Vec<Choice> {
    fn one(v: &PropValue, out: &mut Vec<Choice>) {
        match v {
            PropValue::Null | PropValue::Node(_) | PropValue::Action(_) => {}
            PropValue::List(items) => items.iter().for_each(|i| one(i, out)),
            PropValue::Map(m) => {
                let text = |k: &str| m.get(k).filter(|v| !matches!(v, PropValue::Null)).map(prop_json);
                let (value, label) = (text("value"), text("label"));
                let Some(shown) = label.clone().or_else(|| value.clone()) else { return };
                out.push(Choice {
                    value: json_display(&value.or(label).unwrap_or_default()),
                    label: json_display(&shown),
                    description: m.get("description").and_then(PropValue::as_str).map(str::to_string),
                });
            }
            other => {
                let s = other.to_display_text().unwrap_or_default();
                out.push(Choice { value: s.clone(), label: s, description: None });
            }
        }
    }
    let mut out = Vec::new();
    if let Some(v @ PropValue::List(_)) = v {
        one(v, &mut out);
    }
    out
}

/// A choice control's current value as text (`""` when unset).
pub(crate) fn choice_value(v: Option<&PropValue>) -> String {
    match v {
        Some(PropValue::Binding { value, .. }) => json_display(value),
        Some(v) => v.to_display_text().unwrap_or_default(),
        None => String::new(),
    }
}

/// An input's current value as JSON (a binding's state value, or the plain prop).
pub(crate) fn current_value(node: &RenderNode, prop: &str) -> serde_json::Value {
    node.prop(prop).map_or(serde_json::Value::Null, prop_json)
}

/// Parses number-field text the way upstream's `Input` does: commas are dropped; blank is
/// `None` (stored as null); text that is not a finite number yet (`"-"`) gives `Err`.
pub(crate) fn parse_number_text(text: &str) -> Result<Option<f64>, ()> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let n = openui_lang::js::string_to_number(&text.replace(',', ""));
    if n.is_finite() { Ok(Some(n)) } else { Err(()) }
}

/// A number for display: en-US grouping, at most two decimals (upstream `numberText`).
pub(crate) fn number_text(v: f64) -> String {
    if !v.is_finite() {
        return String::new();
    }
    let rounded = (v * 100.0).round() / 100.0;
    let neg = rounded < 0.0;
    let abs = rounded.abs();
    let int = abs.trunc() as u64;
    let frac = ((abs - abs.trunc()) * 100.0).round() as u64;
    let digits = int.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let frac_text = if frac == 0 {
        String::new()
    } else if frac.is_multiple_of(10) {
        format!(".{}", frac / 10)
    } else {
        format!(".{frac:02}")
    };
    format!("{}{grouped}{frac_text}", if neg && (int > 0 || frac > 0) { "-" } else { "" })
}

/// The slider readout: a currency sign goes before the number, any other unit after it.
pub(crate) fn slider_readout(v: f64, unit: Option<&str>) -> String {
    let unit = unit.unwrap_or("");
    if unit.starts_with(['$', '€', '£', '¥', '₹']) {
        format!("{unit}{}", number_text(v))
    } else {
        format!("{}{unit}", number_text(v))
    }
}

/// The slider's effective range and step (upstream `Slider`): a missing or non-finite min is
/// 0, a max not above min is min + 100, a step that is not positive is 1.
pub(crate) fn slider_range(min: Option<f64>, max: Option<f64>, step: Option<f64>) -> (f64, f64, f64) {
    let min = min.filter(|m| m.is_finite()).unwrap_or(0.0);
    let max = max.filter(|m| m.is_finite() && *m > min).unwrap_or(min + 100.0);
    let step = step.filter(|s| s.is_finite() && *s > 0.0).unwrap_or(1.0);
    (min, max, step)
}

/// Snaps `v` to `min + k * step` inside `[min, max]`, without float noise (`0.1 + 0.2`).
pub(crate) fn snap(v: f64, min: f64, max: f64, step: f64) -> f64 {
    if !v.is_finite() {
        return min;
    }
    let k = ((v - min) / step).round();
    let decimals = decimals_of(step).max(decimals_of(min));
    let scale = 10f64.powi(decimals as i32);
    let snapped = ((min + k * step) * scale).round() / scale;
    snapped.clamp(min, max)
}

/// Decimal places of a step such as 0.25 (at most 10).
pub(crate) fn decimals_of(x: f64) -> u32 {
    let mut d = 0;
    let mut v = x.abs();
    while d < 10 && (v - v.round()).abs() > 1e-9 {
        v *= 10.0;
        d += 1;
    }
    d
}

/// A valid `YYYY-MM-DD` date (rejects `2026-02-30`, accepts `2028-02-29`).
pub(crate) fn parse_date(text: &str) -> Option<(i32, u32, u32)> {
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    if !text.chars().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()) {
        return None;
    }
    let y: i32 = text[0..4].parse().ok()?;
    let m: u32 = text[5..7].parse().ok()?;
    let d: u32 = text[8..10].parse().ok()?;
    ((1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m)).then_some((y, m, d))
}

pub(crate) fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

pub(crate) fn format_date(y: i32, m: u32, d: u32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

/// `2028-02-29` as `Feb 29, 2028` (upstream's `en-US` short form).
pub(crate) fn spoken_date(text: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    match parse_date(text) {
        Some((y, m, d)) => format!("{} {d}, {y}", MONTHS[(m - 1) as usize]),
        None => text.to_string(),
    }
}

/// Why a picked date falls outside `min..max` (both `YYYY-MM-DD`; invalid bounds are ignored).
pub(crate) fn date_out_of_range(text: &str, min: Option<&str>, max: Option<&str>) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    if let Some(min) = min.filter(|m| parse_date(m).is_some())
        && text < min
    {
        return Some(format!("Choose {} or later", spoken_date(min)));
    }
    if let Some(max) = max.filter(|m| parse_date(m).is_some())
        && text > max
    {
        return Some(format!("Choose {} or earlier", spoken_date(max)));
    }
    None
}

/// A countdown as `m:ss` or `h:mm:ss` (upstream `Timer`'s `clock`).
pub(crate) fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// The seconds a timer shows: a finite value floored at 0, else 0.
pub(crate) fn timer_seconds(v: &serde_json::Value) -> u64 {
    let n = match v {
        serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0),
        serde_json::Value::String(s) => openui_lang::js::string_to_number(s),
        _ => 0.0,
    };
    if n.is_finite() && n > 0.0 { n.floor() as u64 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::WidgetKey;
    use indexmap::IndexMap;
    use serde_json::json;

    fn node(component: &str, props: &[(&str, PropValue)]) -> RenderNode {
        RenderNode {
            key: WidgetKey::new("@root"),
            component: component.into(),
            statement: None,
            props: props.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<IndexMap<_, _>>(),
            partial: false,
        }
    }

    fn rules(v: serde_json::Value) -> PropValue {
        json_prop(&v)
    }

    #[test]
    fn field_and_form_names_follow_upstream_order() {
        let mut n = node("Input", &[("label", PropValue::String("Email".into()))]);
        assert_eq!(field_name(&n), "Email");
        n.statement = Some("email".into());
        assert_eq!(field_name(&n), "email", "statement before label");
        n.props.insert("name".into(), PropValue::String("mail".into()));
        assert_eq!(field_name(&n), "mail", "a library's name prop wins");
        let mut f = node("Form", &[]);
        assert_eq!(form_name(&f), "@root");
        f.statement = Some("contact".into());
        assert_eq!(form_name(&f), "contact");
    }

    #[test]
    fn rules_follow_spec_5_4() {
        let n = node("Input", &[("rules", rules(json!({"required": true, "email": true, "maxLength": 8})))]);
        assert_eq!(check(&n, &json!("")).as_deref(), Some("This field is required"));
        assert_eq!(check(&n, &json!("nope")).as_deref(), Some("Please enter a valid email"));
        assert_eq!(check(&n, &json!("a@b.co")), None);
        assert_eq!(check(&n, &json!("abc@de.fgh")).as_deref(), Some("Must be no more than 8 characters"));
        let num = node("Input", &[("rules", rules(json!({"min": 1, "max": 5, "numeric": true})))]);
        assert_eq!(check(&num, &json!(0)).as_deref(), Some("Must be at least 1"));
        assert_eq!(check(&num, &json!(6)).as_deref(), Some("Must be no more than 5"));
        assert_eq!(check(&num, &json!(null)), None, "only required checks empty values");
        assert_eq!(check(&num, &json!("12abc")).as_deref(), Some("Must be no more than 5"));
        let pat = node("Input", &[("rules", rules(json!({"pattern": "^[A-Z]{3}$", "url": false})))]);
        assert_eq!(check(&pat, &json!("abc")).as_deref(), Some("Invalid format"));
        assert_eq!(check(&pat, &json!("ABC")), None);
        let url = node("Input", &[("rules", rules(json!({"url": true})))]);
        assert_eq!(check(&url, &json!("openui.com")).as_deref(), Some("Please enter a valid URL"));
        assert_eq!(check(&url, &json!("https://openui.com")), None);
        // A UTF-16 length, like JavaScript: one emoji counts 2.
        let len = node("Input", &[("rules", rules(json!({"minLength": 2})))]);
        assert_eq!(check(&len, &json!("😀")), None);
        assert!(check(&len, &json!("é")).is_some());
    }

    #[test]
    fn checkbox_and_choice_values_match_upstream() {
        let cb = node("Checkbox", &[("rules", rules(json!({"required": true})))]);
        assert!(check(&cb, &json!(false)).is_some(), "unticked is empty");
        assert!(check(&cb, &json!(null)).is_some());
        assert_eq!(check(&cb, &json!(true)), None);
        let sel = node("Select", &[("rules", rules(json!({"required": true})))]);
        assert!(check(&sel, &json!(null)).is_some());
        assert_eq!(check(&sel, &json!("b")), None);
    }

    #[test]
    fn choices_read_loose_options() {
        let opts = json_prop(&json!([
            "a",
            3,
            {"value": "v", "label": "Vee"},
            {"label": "only label"},
            {"value": "only value"},
            {"value": null, "label": null},
            null,
            [{"value": "n", "label": "Nested", "description": "from @Each"}]
        ]));
        let got = choices(Some(&opts));
        let pairs: Vec<(&str, &str)> = got.iter().map(|c| (c.value.as_str(), c.label.as_str())).collect();
        assert_eq!(
            pairs,
            [
                ("a", "a"),
                ("3", "3"),
                ("v", "Vee"),
                ("only label", "only label"),
                ("only value", "only value"),
                ("n", "Nested")
            ]
        );
        assert_eq!(got[5].description.as_deref(), Some("from @Each"));
        assert!(choices(Some(&PropValue::String("x".into()))).is_empty());
    }

    #[test]
    fn plans_that_send_validate_forms() {
        assert!(plan_sends(None), "a button without a plan sends its label");
        let lib = crate::Library::intelligent_ui();
        let mut a = crate::runtime_adapter::Adapter::new(lib);
        a.set_program(
            "$n = 0\nroot = Col([set, send, run])\nset = Button(\"+\", @Set($n, $n + 1))\nsend = Button(\"s\", Action([@Set($n, 1), @ToAssistant(\"x\")]))\nrun = Button(\"r\", @Run(m))\nm = Mutation(\"t\", {})",
        );
        let tree = a.tree().0.unwrap();
        let sends: Vec<bool> =
            tree.children().iter().map(|c| plan_sends(plan_of(c.node.prop("action")).as_ref())).collect();
        assert_eq!(sends, [false, true, true]);
    }

    #[test]
    fn number_text_and_readouts() {
        assert_eq!(number_text(1234567.891), "1,234,567.89");
        assert_eq!(number_text(0.5), "0.5");
        assert_eq!(number_text(-3.0), "-3");
        assert_eq!(number_text(-0.001), "0");
        assert_eq!(number_text(f64::NAN), "");
        assert_eq!(slider_readout(45.0, Some("%")), "45%");
        assert_eq!(slider_readout(1200.0, Some("$")), "$1,200");
        assert_eq!(slider_readout(7.0, None), "7");
    }

    #[test]
    fn number_fields_parse_like_upstream() {
        assert_eq!(parse_number_text(""), Ok(None));
        assert_eq!(parse_number_text("  "), Ok(None));
        assert_eq!(parse_number_text("1,200"), Ok(Some(1200.0)));
        assert_eq!(parse_number_text("1."), Ok(Some(1.0)));
        assert_eq!(parse_number_text(".5"), Ok(Some(0.5)));
        assert_eq!(parse_number_text("-"), Err(()));
        assert_eq!(parse_number_text("12abc"), Err(()));
        assert_eq!(parse_number_text("Infinity"), Err(()));
    }

    #[test]
    fn slider_range_and_snapping() {
        assert_eq!(slider_range(Some(0.0), Some(10.0), Some(0.5)), (0.0, 10.0, 0.5));
        assert_eq!(slider_range(None, Some(-1.0), Some(0.0)), (0.0, 100.0, 1.0));
        assert_eq!(snap(0.30000000000000004, 0.0, 1.0, 0.1), 0.3);
        assert_eq!(snap(7.3, 0.0, 10.0, 0.5), 7.5);
        assert_eq!(snap(11.0, 0.0, 10.0, 1.0), 10.0);
        assert_eq!(snap(-4.0, -5.0, 5.0, 2.0), -3.0, "half a step rounds away from min");
        assert_eq!(snap(f64::NAN, 2.0, 5.0, 1.0), 2.0);
        assert_eq!(decimals_of(0.25), 2);
    }

    #[test]
    fn dates_and_leap_days() {
        assert_eq!(parse_date("2028-02-29"), Some((2028, 2, 29)));
        assert_eq!(parse_date("2026-02-29"), None);
        assert_eq!(parse_date("2000-02-29"), Some((2000, 2, 29)));
        assert_eq!(parse_date("1900-02-29"), None);
        assert_eq!(parse_date("2026-02-30"), None);
        assert_eq!(parse_date("2026-13-01"), None);
        assert_eq!(parse_date("26-01-01"), None);
        assert_eq!(parse_date("2026-1-01"), None);
        assert_eq!(spoken_date("2028-02-29"), "Feb 29, 2028");
        assert_eq!(
            date_out_of_range("2028-02-28", Some("2028-02-29"), None).as_deref(),
            Some("Choose Feb 29, 2028 or later")
        );
        assert_eq!(
            date_out_of_range("2028-03-01", None, Some("2028-02-29")).as_deref(),
            Some("Choose Feb 29, 2028 or earlier")
        );
        assert_eq!(date_out_of_range("2028-02-29", Some("2028-02-29"), Some("2028-02-29")), None);
        assert_eq!(date_out_of_range("2028-01-01", Some("garbage"), None), None, "invalid bounds are ignored");
    }

    #[test]
    fn timer_clock() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(65), "1:05");
        assert_eq!(clock(3605), "1:00:05");
        assert_eq!(timer_seconds(&json!(9.7)), 9);
        assert_eq!(timer_seconds(&json!(-3)), 0);
        assert_eq!(timer_seconds(&json!("12")), 12);
        assert_eq!(timer_seconds(&json!(null)), 0);
    }

    #[test]
    fn annotate_fills_unbound_fields_and_reserved_props() {
        let lib = crate::Library::intelligent_ui();
        let mut a = crate::runtime_adapter::Adapter::new(lib.clone());
        a.set_program(
            "$q = \"\"\nroot = Col([f, outside, go])\nf = Form([email, bound, send])\nemail = Input(\"\", \"Email\", \"text\", null, {required: true})\nbound = Input($q, \"Q\")\nsend = Button(\"Send\")\noutside = Input(\"x\", \"Outside\")\ngo = Button(\"Go\")",
        );
        a.set_field(Some("f"), "input", "email", json!("a@b.co"));
        let mut tree = a.tree().0.unwrap();
        let mut errors = HashMap::new();
        errors.insert(("f".to_string(), "bound".to_string()), "This field is required".to_string());
        let field = |form: Option<&str>, name: &str| a.field_value(form, name);
        annotate(&mut tree, None, &Annotation { lib: &lib.inner, field: &field, errors: &errors, streaming: true });
        let form = tree.children()[0].node;
        let fields: Vec<&RenderNode> = form.children().iter().map(|c| c.node).collect();
        assert_eq!(fields[0].prop("value"), Some(&PropValue::String("a@b.co".into())));
        assert_eq!(fields[0].str_prop(FORM_PROP), Some("f"));
        assert!(matches!(fields[1].prop("value"), Some(PropValue::Binding { .. })));
        assert_eq!(fields[1].str_prop(ERROR_PROP), Some("This field is required"));
        assert_eq!(fields[2].bool_prop(STREAMING_PROP), Some(true));
        assert_eq!(fields[2].str_prop(FORM_PROP), Some("f"));
        let outside = tree.children()[1].node;
        assert_eq!(outside.prop(FORM_PROP), None);
        assert_eq!(outside.prop("value"), Some(&PropValue::String("x".into())), "literal until edited");
        assert_eq!(form_fields(form).len(), 2);
        assert_eq!(default_send(form).map(|n| n.statement.as_deref()), Some(Some("send")));
    }
}
