//! OpenUI's default component library (`@openuidev/react-ui` 0.20.3 `openuiLibrary`, 82
//! components) on native GTK widgets.
//!
//! Two steps, both only for views whose library is [`crate::Library::openui_default`]:
//!
//! 1. [`normalize`] rewrites the evaluated tree before it is rendered (after form values and
//!    errors are filled in, so the session, the reconciler and every factory see the same
//!    node). Data children (`Series`, `Slice`, `Point`, `SelectItem`, `RadioItem`, `ChipItem`,
//!    `Col`, ...) are folded into plain maps on their parent, so a change in a series updates
//!    the chart through the normal `update` path and no widget is built for them. Where an
//!    Intelligent UI factory already draws the same thing natively (charts, tables, inputs,
//!    selects, buttons, images, Markdown, code), the parent also gets that factory's props
//!    (`BarChart(labels, [Series...])` gains `type`, `data`, `x`, `series`). Text that upstream
//!    renders as Markdown (`Callout` descriptions, `StepsItem` details, `TextCallout`) and image
//!    URLs become child `Markdown` and `Image` nodes with keys derived from the parent's key,
//!    so they keep their identity across renders.
//! 2. [`register`] puts the default library's factories into the view's registry on top of the
//!    built-ins: names the two libraries share (`Card`, `Text`, `Col`, `ListItem`, `Slider`,
//!    `RadioGroup`, `Form`, ...) follow the default library's signatures in such a view.
//!
//! The per-component mapping (widget, full or partial, and why) is `docs/DEFAULT-LIBRARY.md`.

use std::rc::Rc;

use indexmap::IndexMap;

use crate::node::{ActionPlan, PropValue, RenderNode};
use crate::registry::{ComponentFactory, Registry};

mod cards;
mod charts;
mod content;
mod forms;
mod layout;

/// Hooks the GTK integration tests use to reach default-library widget internals (exported as
/// `openui_gtk::__default_testing`, hidden from the docs; not a stable API).
pub mod testing {
    pub use super::charts::{drawn_chart_data, titled_chart};
    pub use super::forms::{choice_buttons, editable_cells, slider_scales};
    pub use super::layout::modal_window;
}

/// Components that only carry data for their parent. Written on their own (a model sometimes
/// streams one as a statement before its parent), each renders a one-line summary.
pub(crate) const DATA_CHILDREN: &[&str] = &[
    "Series",
    "Slice",
    "ScatterSeries",
    "Point",
    "SelectItem",
    "CheckBoxItem",
    "RadioItem",
    "SwitchItem",
    "ChipItem",
    "OptionCard",
    "Col",
    "StepsItem",
];

/// Registers the default library's factories over the built-in (Intelligent UI) ones.
pub(crate) fn register(r: &mut Registry) {
    let builtin = |r: &Registry, name: &str| -> Rc<dyn ComponentFactory> {
        r.get(name).unwrap_or_else(|| panic!("built-in factory {name} exists"))
    };
    // Intelligent UI factories that draw a normalized default node as is.
    let chart = builtin(r, "Chart");
    let image = builtin(r, "Image");
    let markdown = builtin(r, "Markdown");
    let code = builtin(r, "Code");
    let badge = builtin(r, "Badge");
    let icon_button = builtin(r, "IconButton");
    let carousel = builtin(r, "Carousel");
    // Kept under their own names (same factory, normalized props): Input, TextArea, Select,
    // DatePicker, Button, Label, Image, Icon, Table.
    for name in ["BarChart", "LineChart", "AreaChart", "PieChart", "ScatterChart"] {
        r.insert(name, Rc::new(charts::Titled { inner: chart.clone() }));
    }
    r.insert("ImageBlock", image.clone());
    r.insert("MarkDownRenderer", Rc::new(content::Surface { inner: markdown, class: "openui-d-markdown" }));
    r.insert("CodeBlock", code);
    r.insert("Tag", Rc::new(content::TagFactory { badge }));
    r.insert("IconButton", icon_button);
    r.insert("Carousel", Rc::new(layout::DefaultCarousel { inner: carousel }));
    for name in DATA_CHILDREN {
        r.insert(name, Rc::new(content::DataSummary));
    }
    layout::register(r);
    content::register(r);
    forms::register(r);
    charts::register(r);
    cards::register(r);
}

/// Styles of the default library's widgets, one copy per scheme (see `theme.rs`: `S` is the
/// scope, `{name}` a palette token). Every line starts with `S `.
pub(crate) const CSS: &str = r#"
S .openui-d-card { background-color: {card}; border: 1px solid {border}; border-radius: 16px; box-shadow: {shadow_card}; font-size: 10.5pt; }
S .openui-d-card.openui-d-card-sunk { background-color: {surface}; border-color: transparent; box-shadow: none; }
S .openui-d-card.openui-d-card-clear { background-color: transparent; border-color: transparent; box-shadow: none; }
S .openui-d-card .openui-d-card { border-radius: 12px; box-shadow: none; }
S .openui-d-header-title { font-size: 13.5pt; font-weight: 720; letter-spacing: -0.2px; }
S .openui-d-inline-heading { font-size: 12.5pt; font-weight: 700; }
S .openui-d-subtitle { color: {muted}; font-size: 9.75pt; }
S .openui-d-textcontent-label { font-size: 11pt; }
S .openui-d-size-small { font-size: 9.75pt; }
S .openui-d-size-large { font-size: 13.5pt; }
S .openui-d-size-small-heavy { font-size: 9.75pt; font-weight: 700; }
S .openui-d-size-large-heavy { font-size: 17pt; font-weight: 780; letter-spacing: -0.4px; }
S .openui-d-value { font-size: 11pt; }
S .openui-d-value-xs { font-size: 9pt; }
S .openui-d-value-sm { font-size: 10pt; }
S .openui-d-value-lg { font-size: 15pt; }
S .openui-d-bold { font-weight: 720; }
S .openui-d-subtext { color: {muted}; font-size: 9.5pt; font-feature-settings: "tnum"; }
S .openui-d-tone-success { color: {success}; }
S .openui-d-tone-danger { color: {danger}; }
S .openui-d-tone-neutral { color: {muted}; }
S .openui-d-metric-value { font-size: 15pt; font-weight: 760; font-feature-settings: "tnum"; }
S .openui-d-metric-previous { color: {muted}; font-size: 11pt; }
S .openui-d-trend { font-size: 9.5pt; font-weight: 700; font-feature-settings: "tnum"; }
S .openui-d-callout-box { border-radius: 12px; padding: 12px 14px; background-color: {surface}; border: 1px solid {border}; }
S .openui-d-tone-box-info { background-color: {info_soft}; border-color: alpha({info}, 0.25); }
S .openui-d-tone-box-info .openui-d-callout-icon { color: {info}; }
S .openui-d-tone-box-success { background-color: {success_soft}; border-color: alpha({success}, 0.25); }
S .openui-d-tone-box-success .openui-d-callout-icon { color: {success}; }
S .openui-d-tone-box-warning { background-color: {warning_soft}; border-color: alpha({warning}, 0.3); }
S .openui-d-tone-box-warning .openui-d-callout-icon { color: {warning}; }
S .openui-d-tone-box-danger { background-color: {danger_soft}; border-color: alpha({danger}, 0.25); }
S .openui-d-tone-box-danger .openui-d-callout-icon { color: {danger}; }
S .openui-d-callout-title { font-weight: 700; }
S .openui-d-tag-sm { font-size: 8.5pt; padding: 1px 8px; min-height: 14px; }
S .openui-d-tag-lg { font-size: 10.5pt; padding: 5px 12px; }
S .openui-d-entity-cell { padding: 7px 2px; border-bottom: 1px solid {border}; }
S .openui-d-entity-head { color: {muted}; font-size: 9.25pt; font-weight: 700; }
S .openui-d-entity-foot { font-weight: 760; border-bottom: none; }
S .openui-d-entitylist-small .openui-d-entity-cell { padding: 4px 2px; font-size: 9.75pt; }
S .openui-d-listitem-row { padding: 9px 2px; border-bottom: 1px solid {border}; }
S .openui-d-listitem-title { font-weight: 650; }
S .openui-d-list-number { background-color: {accent_soft}; color: {accent_text}; border-radius: 999px; min-width: 24px; min-height: 24px; font-size: 9pt; font-weight: 750; }
S .openui-d-listblock-small .openui-d-listitem-row { padding: 5px 2px; }
S button.openui-d-listitem-action { min-height: 30px; padding: 2px 12px; border-radius: 9px; background: transparent; box-shadow: inset 0 0 0 1px {border_strong}; }
S .openui-d-icon-tile { border-radius: 10px; background-color: {surface_strong}; color: {ink}; }
S .openui-d-icon-info { background-color: {info_soft}; color: {info}; }
S .openui-d-icon-success { background-color: {success_soft}; color: {success}; }
S .openui-d-icon-warning { background-color: {warning_soft}; color: {warning}; }
S .openui-d-icon-danger { background-color: {danger_soft}; color: {danger}; }
S .openui-d-icon-inverted, S .openui-d-icon-filled { background-color: {accent_fill}; color: {on_accent}; }
S .openui-d-icon-soft { background-color: {accent_soft}; color: {accent_text}; }
S .openui-d-icontext-title { font-weight: 560; }
S .openui-d-surface-card { background-color: {card}; border: 1px solid {border}; border-radius: 12px; padding: 12px 14px; }
S .openui-d-surface-sunk { background-color: {surface}; border-radius: 12px; padding: 12px 14px; }
S .openui-d-steps { padding-left: 2px; }
S .openui-d-step-number { background-color: {accent_fill}; color: {on_accent}; border-radius: 999px; min-width: 26px; min-height: 26px; font-size: 9.5pt; font-weight: 760; }
S .openui-d-step-line { background-color: {border_strong}; min-width: 2px; margin-bottom: 4px; }
S .openui-d-step:last-child .openui-d-step-line { background-color: transparent; }
S .openui-d-step { padding-bottom: 4px; }
S .openui-d-step-title { font-weight: 700; margin-top: 3px; }
S .openui-d-tab-strip > button { border-radius: 9px; padding: 4px 14px; font-weight: 650; }
S .openui-d-tab-strip { background-color: {surface_strong}; border-radius: 12px; padding: 3px; }
S .openui-d-accordion-item { border-bottom: 1px solid {border}; padding: 10px 2px; }
S .openui-d-accordion-item > title { font-weight: 650; }
S .openui-d-panel { padding-top: 6px; }
S .openui-d-carditem { background-color: {card}; border: 1px solid {border}; border-radius: 14px; padding: 14px 16px; }
S .openui-d-carditem.openui-d-clickable:hover { background-color: {surface}; border-color: {border_strong}; }
S .openui-d-carditem:focus-visible { outline: 2px solid {accent}; outline-offset: 2px; }
S .openui-d-context-gray { background-color: {surface}; border-color: transparent; }
S .openui-d-carditem-title { font-weight: 700; }
S .openui-d-carditem-body { color: {muted}; }
S .openui-d-carditem-footer { padding-top: 4px; border-top: 1px solid {border}; }
S .openui-d-visual { padding: 0; }
S .openui-d-visual-bg { background-color: {surface_strong}; border-radius: 14px; }
S .openui-d-visual-front { padding: 12px 14px; background-image: linear-gradient(to bottom, alpha({card}, 0), alpha({card}, 0.92)); border-radius: 0 0 14px 14px; }
S .openui-d-axis-title { color: {muted}; font-size: 9pt; font-weight: 650; }
S button.openui-d-chip { border-radius: 999px; padding: 4px 14px; min-height: 30px; background: {surface_strong}; box-shadow: none; font-weight: 600; }
S button.openui-d-chip:checked { background: {accent_fill}; color: {on_accent}; }
S button.openui-d-optioncard { border-radius: 14px; padding: 14px 16px; background: {card}; box-shadow: inset 0 0 0 1px {border_strong}; font-weight: normal; }
S button.openui-d-optioncard:hover { background: {surface}; }
S button.openui-d-optioncard:checked { background: {accent_soft}; box-shadow: inset 0 0 0 2px {accent}; color: inherit; }
S .openui-d-optioncard-title { font-weight: 700; }
S .openui-d-toggle-row { padding: 6px 0; }
S .openui-d-toggle-title { font-weight: 560; }
S .openui-d-etable-grid { border: 1px solid {border}; border-radius: 12px; }
S .openui-d-etable-head { color: {muted}; font-size: 9.25pt; font-weight: 700; padding: 8px 10px; background-color: {surface}; border-bottom: 1px solid {border}; }
S entry.openui-d-etable-cell, S dropdown.openui-d-etable-cell > button { border-radius: 0; border: none; border-bottom: 1px solid {border}; background-color: transparent; min-height: 34px; }
S .openui-d-etable-bar { padding: 6px 2px; }
S .openui-d-gallery { padding: 2px; }
S .openui-d-modal-body { padding: 18px 20px; }
S .openui-d-data { font-style: italic; }
S .openui-pending { border-radius: 12px; }
"#;

// -------------------------------------------------------------------------------------------
// Normalization

/// Rewrites a default-library tree in place (see the module docs). Pure: no GTK.
pub(crate) fn normalize(node: &mut RenderNode) {
    normalize_one(node);
    for v in node.props.values_mut() {
        walk(v);
    }
}

fn walk(v: &mut PropValue) {
    match v {
        PropValue::Node(n) => normalize(n),
        PropValue::List(items) => items.iter_mut().for_each(walk),
        PropValue::Map(m) => m.values_mut().for_each(walk),
        _ => {}
    }
}

/// A prop as display text, `None` when missing or empty.
pub(crate) fn text(node: &RenderNode, prop: &str) -> Option<String> {
    node.prop(prop).and_then(PropValue::to_display_text).filter(|s| !s.is_empty())
}

fn s(v: impl Into<String>) -> PropValue {
    PropValue::String(v.into())
}

/// The items of a list prop, with nested lists (from `@Each`) flattened.
fn items(v: Option<&PropValue>) -> Vec<&PropValue> {
    fn flat<'a>(v: &'a PropValue, out: &mut Vec<&'a PropValue>) {
        match v {
            PropValue::List(items) => items.iter().for_each(|i| flat(i, out)),
            other => out.push(other),
        }
    }
    let mut out = Vec::new();
    if let Some(v @ PropValue::List(_)) = v {
        flat(v, &mut out);
    }
    out
}

/// The child nodes of a list prop with one of `components` (placeholders and others skipped).
fn nodes<'a>(v: Option<&'a PropValue>, components: &[&str]) -> Vec<&'a RenderNode> {
    items(v)
        .into_iter()
        .filter_map(|i| match i {
            PropValue::Node(n) if components.contains(&n.component.as_str()) => Some(&**n),
            _ => None,
        })
        .collect()
}

/// A field of a data child given as a node or as a map (`{value: "a", label: "A"}`).
fn field<'a>(v: &'a PropValue, key: &str) -> Option<&'a PropValue> {
    match v {
        PropValue::Node(n) => n.prop(key),
        PropValue::Map(m) => m.get(key),
        _ => None,
    }
}

fn field_text(v: &PropValue, key: &str) -> Option<String> {
    field(v, key).and_then(PropValue::to_display_text).filter(|s| !s.is_empty())
}

fn number(v: &PropValue) -> Option<f64> {
    match v {
        PropValue::Number(n) if n.is_finite() => Some(*n),
        PropValue::String(t) => t.trim().replace(',', "").parse::<f64>().ok().filter(|n| n.is_finite()),
        PropValue::Binding { value, .. } => value.as_f64(),
        _ => None,
    }
}

fn numbers(v: Option<&PropValue>) -> Vec<Option<f64>> {
    items(v).into_iter().map(number).collect()
}

fn strings(v: Option<&PropValue>) -> Vec<String> {
    items(v).into_iter().map(|i| i.to_display_text().unwrap_or_default()).collect()
}

fn map(pairs: Vec<(&str, PropValue)>) -> PropValue {
    PropValue::Map(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn num(n: Option<f64>) -> PropValue {
    n.map_or(PropValue::Null, PropValue::Number)
}

/// A child node made by normalization, keyed under its parent (`<parent>/<segment>`), so it
/// keeps its widget across renders.
fn synthetic(parent: &RenderNode, segment: &str, component: &str, props: Vec<(&str, PropValue)>) -> PropValue {
    PropValue::Node(Box::new(RenderNode {
        key: parent.key.child(segment),
        component: component.to_string(),
        statement: None,
        props: props.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        partial: parent.partial,
    }))
}

/// An `Icon` given as a node (`Icon("users", "people")`) or a string, as a name.
fn icon_name(v: Option<&PropValue>) -> Option<String> {
    match v? {
        PropValue::Node(n) if n.component == "Icon" => text(n, "name"),
        PropValue::String(t) if !t.is_empty() => Some(t.clone()),
        _ => None,
    }
}

/// A `Markdown` child with `text`, or nothing for empty text.
fn markdown_child(parent: &RenderNode, segment: &str, text: Option<String>) -> PropValue {
    match text {
        Some(t) => synthetic(parent, segment, "Markdown", vec![("text", s(t))]),
        None => PropValue::Null,
    }
}

/// An `Image` child for a URL prop, or nothing.
fn image_child(parent: &RenderNode, segment: &str, src: Option<String>, alt: Option<String>, ratio: f64) -> PropValue {
    match src {
        Some(src) => synthetic(
            parent,
            segment,
            "Image",
            vec![
                ("src", s(src)),
                ("alt", s(alt.unwrap_or_default())),
                ("aspectRatio", PropValue::Number(ratio)),
                ("fit", s("cover")),
            ],
        ),
        None => PropValue::Null,
    }
}

/// Moves one prop to another name (the old one is removed).
fn rename(node: &mut RenderNode, from: &str, to: &str) {
    if let Some(v) = node.props.shift_remove(from) {
        node.props.insert(to.to_string(), v);
    }
}

/// The category key of a normalized chart's rows (never one of the series names).
fn category_key(series: &[String], wanted: Option<String>) -> String {
    let mut key = wanted.unwrap_or_else(|| "Category".to_string());
    while series.contains(&key) {
        key.push(' ');
    }
    key
}

/// `labels` + `[Series(category, values)]` as Intelligent UI `Chart` rows.
fn series_rows(node: &RenderNode) -> (String, Vec<String>, PropValue) {
    let labels = strings(node.prop("labels"));
    let series: Vec<(String, Vec<Option<f64>>)> = items(node.prop("series"))
        .into_iter()
        .filter(|v| matches!(v, PropValue::Map(_)) || matches!(v, PropValue::Node(n) if n.component == "Series"))
        .enumerate()
        .map(|(i, v)| {
            (field_text(v, "category").unwrap_or_else(|| format!("Series {}", i + 1)), numbers(field(v, "values")))
        })
        .collect();
    let names: Vec<String> = series.iter().map(|(n, _)| n.clone()).collect();
    let key = category_key(&names, text(node, "xLabel"));
    let rows = labels
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let mut m: IndexMap<String, PropValue> = IndexMap::new();
            m.insert(key.clone(), s(l.clone()));
            for (name, values) in &series {
                m.insert(name.clone(), num(values.get(i).copied().flatten()));
            }
            PropValue::Map(m)
        })
        .collect();
    (key, names, PropValue::List(rows))
}

/// `labels` + `values` (numbers, or `Slice(category, value)` nodes) as `(label, value)` pairs.
pub(crate) fn slices(node: &RenderNode) -> Vec<(String, f64)> {
    let values = items(node.prop("values"));
    let as_slices: Vec<(String, f64)> = values
        .iter()
        .filter_map(|v| match v {
            PropValue::Node(n) if n.component == "Slice" => {
                Some((text(n, "category").unwrap_or_default(), n.prop("value").and_then(number).unwrap_or(0.0)))
            }
            _ => None,
        })
        .collect();
    if !as_slices.is_empty() {
        return as_slices;
    }
    let labels = strings(node.prop("labels"));
    values
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let label = labels.get(i).cloned().unwrap_or_else(|| format!("Item {}", i + 1));
            number(v).map(|n| (label, n))
        })
        .collect()
}

fn slice_rows(node: &RenderNode) -> PropValue {
    PropValue::List(
        slices(node).into_iter().map(|(l, v)| map(vec![("label", s(l)), ("value", PropValue::Number(v))])).collect(),
    )
}

/// The default library's button vocabulary in Intelligent UI terms.
fn button_props(node: &mut RenderNode) {
    let variant = match node.str_prop("variant") {
        Some("secondary") => "outline",
        Some("tertiary") => "ghost",
        _ => "solid",
    };
    let size = match node.str_prop("size") {
        Some("extra-small" | "small") => "sm",
        Some("large") => "lg",
        _ => "md",
    };
    let destructive = node.str_prop("type") == Some("destructive");
    node.props.insert("variant".into(), s(variant));
    node.props.insert("size".into(), s(size));
    if destructive {
        node.props.insert("color".into(), s("danger"));
    }
}

/// Appends the item context to every `@ToAssistant` of a card block's action (upstream
/// `withItemContext`), giving the plan an item runs when clicked.
fn with_item_context(plan: &ActionPlan, context: &serde_json::Value) -> ActionPlan {
    use openui_lang::{Step, Value};
    let suffix = format!("Selected item: {context}");
    let steps = plan
        .0
        .steps
        .iter()
        .map(|step| match step {
            Step::ToAssistant { message, context } => {
                let joined = match context {
                    None | Some(Value::Null) => suffix.clone(),
                    Some(Value::Str(t)) => format!("{t}\n{suffix}"),
                    Some(other) => format!("{}\n{suffix}", other.to_json()),
                };
                Step::ToAssistant { message: message.clone(), context: Some(Value::Str(joined)) }
            }
            other => other.clone(),
        })
        .collect();
    ActionPlan(Rc::new(openui_lang::Plan { steps }))
}

/// The prop where a card item keeps the click plan its block gave it.
pub(crate) const ITEM_ACTION: &str = "__openui_item_action";

fn normalize_one(node: &mut RenderNode) {
    match node.component.as_str() {
        "Button" => button_props(node),
        "IconButton" => {
            if let Some(name) = icon_name(node.prop("icon")) {
                node.props.insert("icon".into(), s(name));
            } else {
                node.props.shift_remove("icon");
            }
            let label = text(node, "name");
            node.props.insert("label".into(), label.map_or(PropValue::Null, s));
            let variant = match node.str_prop("variant") {
                Some("primary") => "solid",
                Some("tertiary") => "ghost",
                _ => "outline",
            };
            node.props.insert("variant".into(), s(variant));
        }
        "Tag" => {
            let tone = node.str_prop("variant").unwrap_or("neutral").to_string();
            node.props.insert("color".into(), s(tone));
            match icon_name(node.prop("icon")) {
                Some(i) => node.props.insert("icon".into(), s(i)),
                None => node.props.shift_remove("icon"),
            };
        }
        "IconText" => {
            let name = icon_name(node.prop("icon"));
            node.props.insert("icon".into(), name.map_or(PropValue::Null, s));
        }
        "ChipItem" => {
            let name = icon_name(node.prop("icon"));
            node.props.insert("icon".into(), name.map_or(PropValue::Null, s));
        }
        "Select" => {
            let options: Vec<PropValue> = items(node.prop("items"))
                .into_iter()
                .filter_map(|v| {
                    let value = field_text(v, "value");
                    let label = field_text(v, "label");
                    (value.is_some() || label.is_some()).then(|| {
                        map(vec![
                            ("value", s(value.clone().or(label.clone()).unwrap_or_default())),
                            ("label", s(label.or(value).unwrap_or_default())),
                        ])
                    })
                })
                .collect();
            node.props.shift_remove("items");
            node.props.insert("options".into(), PropValue::List(options));
        }
        "RadioGroup" => {
            let options: Vec<PropValue> = items(node.prop("items"))
                .into_iter()
                .filter_map(|v| {
                    let value = field_text(v, "value")?;
                    Some(map(vec![
                        ("value", s(value.clone())),
                        ("label", s(field_text(v, "label").unwrap_or(value))),
                        ("description", field_text(v, "description").map_or(PropValue::Null, s)),
                    ]))
                })
                .collect();
            node.props.shift_remove("items");
            node.props.insert("options".into(), PropValue::List(options));
            node.props.insert("variant".into(), s("list"));
            if node.prop("value").is_none()
                && let Some(d) = node.prop("defaultValue").cloned()
            {
                node.props.insert("value".into(), d);
            }
        }
        "CheckBoxGroup" | "SwitchGroup" | "Chips" | "OptionCards" => {
            let image_items: Vec<(usize, PropValue)> = items(node.prop("items"))
                .into_iter()
                .enumerate()
                .filter_map(|(i, v)| match field(v, "topContent") {
                    Some(PropValue::Node(n)) if n.component == "Image" => Some((i, PropValue::Node(n.clone()))),
                    _ => None,
                })
                .collect();
            let options: Vec<PropValue> = items(node.prop("items"))
                .into_iter()
                .map(|v| {
                    let mut m: IndexMap<String, PropValue> = IndexMap::new();
                    for k in ["label", "description", "name", "value", "title", "subtitle"] {
                        if let Some(t) = field_text(v, k) {
                            m.insert(k.to_string(), s(t));
                        }
                    }
                    for k in ["defaultChecked", "disabled"] {
                        if let Some(PropValue::Bool(b)) = field(v, k) {
                            m.insert(k.to_string(), PropValue::Bool(*b));
                        }
                    }
                    if let Some(i) = icon_name(field(v, "icon")).or_else(|| icon_name(field(v, "topContent"))) {
                        m.insert("icon".into(), s(i));
                    }
                    PropValue::Map(m)
                })
                .collect();
            node.props.insert("items".into(), PropValue::List(options));
            // OptionCard images stay nodes (rendered and mounted by OptionCards), keyed by index.
            if !image_items.is_empty() {
                let images = image_items
                    .into_iter()
                    .map(|(i, v)| match v {
                        PropValue::Node(mut n) => {
                            n.props.insert("__index".into(), PropValue::Number(i as f64));
                            PropValue::Node(n)
                        }
                        other => other,
                    })
                    .collect();
                node.props.insert("images".into(), PropValue::List(images));
            }
        }
        "CodeBlock" => rename(node, "codeString", "code"),
        "MarkDownRenderer" => {
            let t = text(node, "textMarkdown").unwrap_or_default();
            node.props.insert("text".into(), s(t));
        }
        "ImageBlock" => {
            node.props.insert("aspectRatio".into(), PropValue::Number(16.0 / 9.0));
            node.props.insert("radius".into(), s("lg"));
            node.props.insert("fit".into(), s("cover"));
        }
        "Image" => {
            if node.prop("aspectRatio").is_none() {
                node.props.insert("aspectRatio".into(), PropValue::Number(1.5));
            }
            if node.prop("alt").is_none() {
                node.props.insert("alt".into(), s(""));
            }
        }
        "Table" => {
            let cols = nodes(node.prop("columns"), &["Col"]);
            let labels: Vec<PropValue> = cols.iter().map(|c| s(text(c, "label").unwrap_or_default())).collect();
            let data: Vec<Vec<PropValue>> = cols
                .iter()
                .map(|c| match c.prop("data") {
                    Some(PropValue::List(v)) => v.clone(),
                    Some(PropValue::Null) | None => Vec::new(),
                    Some(other) => vec![other.clone()],
                })
                .collect();
            let n = data.iter().map(Vec::len).max().unwrap_or(0);
            let rows = (0..n)
                .map(|r| PropValue::List(data.iter().map(|d| d.get(r).cloned().unwrap_or(PropValue::Null)).collect()))
                .collect();
            node.props.insert("columns".into(), PropValue::List(labels));
            node.props.insert("rows".into(), PropValue::List(rows));
        }
        "BarChart" | "LineChart" | "AreaChart" => {
            let (x, series, data) = series_rows(node);
            let kind = match node.component.as_str() {
                "LineChart" => "line",
                "AreaChart" => "area",
                _ => "bar",
            };
            let stacked = node.str_prop("variant") == Some("stacked");
            let curve = match node.str_prop("variant") {
                Some("linear") => "linear",
                Some("step") => "step",
                _ => "monotone",
            };
            node.props.shift_remove("series");
            node.props.insert("type".into(), s(kind));
            node.props.insert("data".into(), data);
            node.props.insert("x".into(), s(x));
            node.props.insert("series".into(), PropValue::List(series.into_iter().map(s).collect()));
            node.props.insert("stacked".into(), PropValue::Bool(stacked));
            node.props.insert("curve".into(), s(curve));
        }
        "HorizontalBarChart" | "RadarChart" => {
            let (x, series, data) = series_rows(node);
            node.props.shift_remove("series");
            node.props.insert("data".into(), data);
            node.props.insert("x".into(), s(x));
            node.props.insert("series".into(), PropValue::List(series.into_iter().map(s).collect()));
        }
        "PieChart" => {
            let donut = node.str_prop("variant") == Some("donut");
            let half = node.str_prop("appearance") == Some("semiCircular");
            node.props.insert("data".into(), slice_rows(node));
            node.props.shift_remove("values");
            node.props.insert("type".into(), s(if donut { "donut" } else { "pie" }));
            node.props.insert("x".into(), s("label"));
            node.props.insert("series".into(), PropValue::List(vec![s("value")]));
            node.props.insert("format".into(), s("percent"));
            node.props.insert("half".into(), PropValue::Bool(half));
        }
        "RadialChart" | "SingleStackedBarChart" => {
            node.props.insert("data".into(), slice_rows(node));
            node.props.shift_remove("values");
        }
        "ScatterChart" => {
            let mut names = Vec::new();
            let mut rows = Vec::new();
            for (i, set) in items(node.prop("datasets")).into_iter().enumerate() {
                let name = field_text(set, "name").unwrap_or_else(|| format!("Series {}", i + 1));
                names.push(name);
            }
            let key = category_key(&names, text(node, "xLabel"));
            for (i, set) in items(node.prop("datasets")).into_iter().enumerate() {
                for p in items(field(set, "points")) {
                    let (Some(x), Some(y)) = (field(p, "x").and_then(number), field(p, "y").and_then(number)) else {
                        continue;
                    };
                    let mut m: IndexMap<String, PropValue> = IndexMap::new();
                    m.insert(key.clone(), PropValue::Number(x));
                    m.insert(names[i].clone(), PropValue::Number(y));
                    rows.push(PropValue::Map(m));
                }
            }
            node.props.shift_remove("datasets");
            node.props.insert("type".into(), s("scatter"));
            node.props.insert("data".into(), PropValue::List(rows));
            node.props.insert("x".into(), s(key));
            node.props.insert("series".into(), PropValue::List(names.into_iter().map(s).collect()));
        }
        "Carousel" => {
            let slides: Vec<PropValue> = match node.prop("children") {
                Some(PropValue::List(list)) => list
                    .iter()
                    .enumerate()
                    .filter_map(|(i, slide)| {
                        let children = match slide {
                            PropValue::List(items) => items.clone(),
                            PropValue::Node(_) => vec![slide.clone()],
                            _ => return None,
                        };
                        Some(synthetic(
                            node,
                            &format!("slide.{i}"),
                            "Stack",
                            vec![("children", PropValue::List(children))],
                        ))
                    })
                    .collect(),
                _ => Vec::new(),
            };
            node.props.insert("children".into(), PropValue::List(slides));
            node.props.insert("itemWidth".into(), PropValue::Number(300.0));
            node.props.insert("gap".into(), PropValue::Number(3.0));
        }
        "Steps" => {
            let steps: Vec<PropValue> = items(node.prop("items"))
                .into_iter()
                .enumerate()
                .map(|(i, v)| {
                    let title = field_text(v, "title").unwrap_or_default();
                    let details = field_text(v, "details");
                    synthetic(
                        node,
                        &format!("step.{i}"),
                        "OpenUiStep",
                        vec![
                            ("index", PropValue::Number((i + 1) as f64)),
                            ("title", s(title)),
                            ("details", markdown_child(node, &format!("step.{i}/details"), details)),
                        ],
                    )
                })
                .collect();
            node.props.insert("items".into(), PropValue::List(steps));
        }
        "Callout" => {
            let d = text(node, "description");
            node.props.insert("body".into(), markdown_child(node, "body", d));
        }
        "TextCallout" => {
            let d = text(node, "description");
            node.props.insert("body".into(), markdown_child(node, "body", d));
        }
        "Tabs" | "Accordion" => {
            let list = nodes(node.prop("items"), &["TabItem", "AccordionItem"]);
            let triggers: Vec<PropValue> = list.iter().map(|n| s(text(n, "trigger").unwrap_or_default())).collect();
            let values: Vec<PropValue> =
                list.iter().enumerate().map(|(i, n)| s(text(n, "value").unwrap_or_else(|| i.to_string()))).collect();
            node.props.insert("triggers".into(), PropValue::List(triggers));
            node.props.insert("values".into(), PropValue::List(values));
        }
        "ListItem" => {
            let img = match node.prop("image") {
                Some(PropValue::Map(m)) => (
                    m.get("src").and_then(PropValue::to_display_text).filter(|t| !t.is_empty()),
                    m.get("alt").and_then(PropValue::to_display_text),
                ),
                _ => (None, None),
            };
            node.props.insert("image".into(), image_child(node, "image", img.0, img.1, 1.0));
        }
        "ImageText" | "ImageTextLarge" => {
            let ratio = if node.component == "ImageTextLarge" { 1.5 } else { 1.0 };
            let img = image_child(node, "image", text(node, "src"), text(node, "alt"), ratio);
            node.props.insert("image".into(), img);
        }
        "ContextCardItem" | "VisualCardItem" => {
            let img = image_child(node, "background", text(node, "bgImageSrc"), text(node, "bgImageAlt"), 1.6);
            node.props.insert("background".into(), img);
        }
        "ImageGallery" => {
            let thumbs: Vec<PropValue> = items(node.prop("images"))
                .into_iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    let src = field_text(v, "src")?;
                    Some(image_child(node, &format!("image.{i}"), Some(src), field_text(v, "alt"), 1.0))
                })
                .collect();
            node.props.insert("thumbs".into(), PropValue::List(thumbs));
        }
        "SnippetCardBlock" | "OverviewCardBlock" | "ContextCardBlock" | "CompositeCardBlock" | "VisualCardBlock" => {
            let plan = crate::bindings::plan_of(node.prop("action"));
            if let (Some(plan), Some(PropValue::List(list))) = (plan, node.props.get_mut("items")) {
                for (i, item) in list.iter_mut().enumerate() {
                    let PropValue::Node(n) = item else { continue };
                    let title = text(n, "title").or_else(|| {
                        ["lhs", "top", "header", "body"].iter().find_map(|slot| match n.prop(slot) {
                            Some(PropValue::Node(c)) => text(c, "title").or_else(|| text(c, "value")),
                            _ => None,
                        })
                    });
                    let mut ctx = serde_json::Map::new();
                    ctx.insert("itemIndex".into(), serde_json::json!(i));
                    if let Some(id) = text(n, "id") {
                        ctx.insert("itemId".into(), serde_json::json!(id));
                    }
                    if let Some(t) = title {
                        ctx.insert("itemTitle".into(), serde_json::json!(t));
                    }
                    let item_plan = with_item_context(&plan, &serde_json::Value::Object(ctx));
                    n.props.insert(ITEM_ACTION.into(), PropValue::Action(item_plan));
                }
            }
        }
        _ => {}
    }
}

/// The keys of every node in a tree, for tests.
#[cfg(test)]
fn keys(n: &RenderNode, out: &mut Vec<String>) {
    out.push(format!("{} {}", n.key, n.component));
    for c in n.children() {
        keys(c.node, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Library;

    fn tree(src: &str) -> RenderNode {
        let mut a = crate::runtime_adapter::Adapter::new(Library::openui_default());
        a.set_program(src);
        let (t, _) = a.tree();
        let mut t = t.expect("a tree");
        normalize(&mut t);
        t
    }

    #[test]
    fn bar_chart_series_become_chart_rows() {
        let t = tree(
            "root = BarChart(labels, [s1, s2], \"stacked\")\nlabels = [\"Oct\", \"Nov\"]\ns1 = Series(\"A\", [1, 2])\ns2 = Series(\"B\", [3, 4])",
        );
        assert_eq!(t.str_prop("type"), Some("bar"));
        assert_eq!(t.bool_prop("stacked"), Some(true));
        assert_eq!(t.str_prop("x"), Some("Category"));
        let PropValue::List(rows) = t.prop("data").unwrap() else { panic!() };
        assert_eq!(rows.len(), 2);
        let PropValue::Map(r1) = &rows[1] else { panic!() };
        assert_eq!(r1.get("Category"), Some(&PropValue::String("Nov".into())));
        assert_eq!(r1.get("B"), Some(&PropValue::Number(4.0)));
        // No Series node is left to render.
        let mut k = Vec::new();
        keys(&t, &mut k);
        assert_eq!(k.len(), 1, "{k:?}");
    }

    #[test]
    fn table_columns_transpose_into_rows_and_keep_component_cells() {
        let t = tree(
            "root = Table([Col(\"Name\", [\"a\", \"b\"]), Col(\"State\", [Tag(\"ok\"), Tag(\"bad\", null, \"sm\", \"danger\")])])",
        );
        let PropValue::List(rows) = t.prop("rows").unwrap() else { panic!() };
        assert_eq!(rows.len(), 2);
        let PropValue::List(r0) = &rows[0] else { panic!() };
        assert_eq!(r0[0], PropValue::String("a".into()));
        assert!(matches!(&r0[1], PropValue::Node(n) if n.component == "Tag"));
        let PropValue::List(r1) = &rows[1] else { panic!() };
        let PropValue::Node(tag) = &r1[1] else { panic!() };
        assert_eq!(tag.str_prop("color"), Some("danger"));
    }

    #[test]
    fn select_items_become_options_and_buttons_map_variants() {
        let t = tree(
            "root = Stack([s, b])\ns = Select(\"country\", [SelectItem(\"us\", \"United States\")])\nb = Button(\"Delete\", null, \"tertiary\", \"destructive\", \"small\")",
        );
        let PropValue::List(kids) = t.prop("children").unwrap() else { panic!() };
        let PropValue::Node(sel) = &kids[0] else { panic!() };
        let PropValue::List(opts) = sel.prop("options").unwrap() else { panic!() };
        assert_eq!(opts.len(), 1);
        let PropValue::Node(b) = &kids[1] else { panic!() };
        assert_eq!(b.str_prop("variant"), Some("ghost"));
        assert_eq!(b.str_prop("color"), Some("danger"));
        assert_eq!(b.str_prop("size"), Some("sm"));
    }

    #[test]
    fn card_block_items_get_their_click_plan_with_context() {
        let t = tree(
            "root = SnippetCardBlock([i1], \"grid\", false, @ToAssistant(\"Open\"))\ni1 = SnippetCardItem(\"rev\", IconText(Icon(\"users\"), \"neutral\", \"m\", \"Revenue\"))",
        );
        let PropValue::List(list) = t.prop("items").unwrap() else { panic!() };
        let PropValue::Node(item) = &list[0] else { panic!() };
        let Some(PropValue::Action(plan)) = item.prop(ITEM_ACTION) else { panic!("no item action") };
        let d = plan.describe();
        assert_eq!(d.len(), 1);
        match &plan.0.steps[0] {
            openui_lang::Step::ToAssistant { context: Some(openui_lang::Value::Str(c)), .. } => {
                assert!(c.contains("\"itemId\":\"rev\"") && c.contains("Revenue"), "{c}");
            }
            other => panic!("{other:?}"),
        }
        // The icon node was folded into a name.
        let Some(PropValue::Node(lhs)) = item.prop("lhs") else { panic!() };
        assert_eq!(lhs.str_prop("icon"), Some("users"));
    }

    #[test]
    fn synthetic_children_have_stable_keys() {
        let a = tree("root = Callout(\"info\", \"Note\", \"Read **this**\")");
        let b = tree("root = Callout(\"info\", \"Note\", \"Read **that**\")");
        let (Some(PropValue::Node(x)), Some(PropValue::Node(y))) = (a.prop("body"), b.prop("body")) else { panic!() };
        assert_eq!(x.key, y.key);
        assert_eq!(x.component, "Markdown");
    }

    #[test]
    fn upstream_examples_normalize_without_unknown_children() {
        for (title, program) in Library::openui_default_examples() {
            let t = tree(&program);
            let mut k = Vec::new();
            keys(&t, &mut k);
            for line in &k {
                let component = line.rsplit(' ').next().unwrap();
                assert!(!DATA_CHILDREN.contains(&component) || component == "Col", "{title}: {line}");
            }
        }
    }
}
