//! Content components of the default library: text (`TextContent`, `CardHeader`,
//! `InlineHeader`, `Text`, `BoldText`), callouts, tags, lists (`EntityList`, `ListBlock`,
//! `ListItem`), icon and image rows (`IconText`, `ImageText`, `ImageTextLarge`), metrics,
//! `ImageGallery`, the `Tag` and `MarkDownRenderer` wrappers over Intelligent UI factories, and
//! the one-line summary of a data child written on its own.

use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use super::text;
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome, sync_box_children};
use crate::widgets::data::markdown::inline_markup;
use crate::widgets::layout_widget::{Mode, OpenUiLayout};
use crate::widgets::style::{set_class_group, set_state, slot_widgets, state, sync_parented_children, toggle_class};

pub(super) fn register(r: &mut Registry) {
    r.insert("TextContent", Rc::new(Leaf { class: "openui-d-textcontent", build: text_content }));
    r.insert("CardHeader", Rc::new(Leaf { class: "openui-d-cardheader", build: card_header }));
    r.insert("InlineHeader", Rc::new(Leaf { class: "openui-d-inlineheader", build: inline_header }));
    r.insert("Text", Rc::new(Leaf { class: "openui-d-text", build: |n, c, s| value_text(n, c, s, false) }));
    r.insert("BoldText", Rc::new(Leaf { class: "openui-d-boldtext", build: |n, c, s| value_text(n, c, s, true) }));
    r.insert("Callout", Rc::new(CalloutFactory));
    r.insert("TextCallout", Rc::new(Leaf { class: "openui-d-callout", build: text_callout }));
    r.insert("TagBlock", Rc::new(Leaf { class: "openui-d-tagblock", build: tag_block }));
    r.insert("EntityList", Rc::new(Leaf { class: "openui-d-entitylist", build: entity_list }));
    r.insert("ListBlock", Rc::new(ListBlockFactory));
    r.insert("ListItem", Rc::new(Leaf { class: "openui-d-listitem", build: list_item }));
    r.insert("IconText", Rc::new(Leaf { class: "openui-d-icontext", build: icon_text }));
    r.insert("ImageText", Rc::new(Leaf { class: "openui-d-imagetext", build: |n, c, s| image_text(n, c, s, false) }));
    r.insert(
        "ImageTextLarge",
        Rc::new(Leaf { class: "openui-d-imagetext-large", build: |n, c, s| image_text(n, c, s, true) }),
    );
    r.insert(
        "MetricIndicatorInline",
        Rc::new(Leaf { class: "openui-d-metric", build: |n, c, s| metric(n, c, s, false) }),
    );
    r.insert(
        "MetricIndicatorWithStrikethrough",
        Rc::new(Leaf { class: "openui-d-metric", build: |n, c, s| metric(n, c, s, true) }),
    );
    r.insert("ImageGallery", Rc::new(GalleryFactory));
}

/// A wrapping, left-aligned label with one CSS class.
pub(crate) fn label(class: &str) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_xalign(0.0);
    l.set_halign(gtk::Align::Fill);
    l.add_css_class(class);
    l
}

fn text_label(class: &str, t: &str) -> gtk::Label {
    let l = label(class);
    l.set_text(t);
    l
}

/// A label showing inline Markdown (bold, italic, code, links through the host).
fn markup_label(class: &str, t: &str, ctx: &NodeContext) -> gtk::Label {
    let l = crate::widgets::data::markdown::markup_label(&inline_markup(t), ctx.handle());
    l.add_css_class(class);
    l
}

fn icon_image(name: &str, size: i32) -> gtk::Image {
    let img: gtk::Image = crate::widgets::decorative();
    img.set_pixel_size(size);
    crate::widgets::data::icon::set_image(&img, Some(name));
    img
}

/// A component drawn from its own props only: `build` makes its content inside an outer box,
/// and puts the persistent `slot` box (where child widgets go) wherever it belongs. A prop
/// change rebuilds the content; the slot and the children in it are kept.
pub(super) struct Leaf {
    pub class: &'static str,
    pub build: fn(&RenderNode, &NodeContext, &gtk::Box) -> gtk::Widget,
}

struct LeafState {
    slot: gtk::Box,
}

impl Leaf {
    fn fill(&self, outer: &gtk::Box, slot: &gtk::Box, node: &RenderNode, ctx: &NodeContext) {
        if let Some(p) = slot.parent().and_downcast::<gtk::Box>() {
            p.remove(slot);
        }
        while let Some(c) = outer.first_child() {
            outer.remove(&c);
        }
        outer.append(&(self.build)(node, ctx, slot));
    }
}

impl ComponentFactory for Leaf {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        outer.add_css_class(self.class);
        let slot = gtk::Box::new(gtk::Orientation::Vertical, 8);
        slot.add_css_class("openui-d-slot");
        self.fill(&outer, &slot, node, ctx);
        set_state(&outer, LeafState { slot });
        outer.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        let (Some(outer), Some(st)) = (widget.downcast_ref::<gtk::Box>(), state::<LeafState>(widget)) else {
            return UpdateOutcome::Replace;
        };
        let slot = st.borrow().slot.clone();
        self.fill(outer, &slot, new, ctx);
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        if let Some(st) = state::<LeafState>(widget) {
            let slot = st.borrow().slot.clone();
            sync_box_children(&slot, children);
            slot.set_visible(!children.is_empty());
        }
    }
}

/// Adds CSS classes from a variant prop to an Intelligent UI factory's widget.
pub(super) struct Surface {
    pub inner: Rc<dyn ComponentFactory>,
    pub class: &'static str,
}

impl Surface {
    fn style(&self, w: &gtk::Widget, node: &RenderNode) {
        w.add_css_class(self.class);
        let v = node.str_prop("variant").filter(|v| ["clear", "card", "sunk"].contains(v)).unwrap_or("clear");
        set_class_group(w, "openui-d-surface-", Some(&format!("openui-d-surface-{v}")));
    }
}

impl ComponentFactory for Surface {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let w = self.inner.create(node, ctx);
        self.style(&w, node);
        w
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        let out = self.inner.update(widget, old, new, ctx);
        if out == UpdateOutcome::Updated {
            self.style(widget, new);
        }
        out
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], ctx: &NodeContext) {
        self.inner.mount_children(widget, children, ctx);
    }

    fn dispose(&self, widget: &gtk::Widget, ctx: &NodeContext) {
        self.inner.dispose(widget, ctx);
    }
}

/// `Tag(text, icon, size, variant)`: the Intelligent UI badge (tone = variant) with a size.
pub(super) struct TagFactory {
    pub badge: Rc<dyn ComponentFactory>,
}

impl TagFactory {
    fn size(w: &gtk::Widget, node: &RenderNode) {
        let size = node.str_prop("size").filter(|s| ["sm", "md", "lg"].contains(s)).unwrap_or("md");
        set_class_group(w, "openui-d-tag-", Some(&format!("openui-d-tag-{size}")));
    }
}

impl ComponentFactory for TagFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let w = self.badge.create(node, ctx);
        Self::size(&w, node);
        w
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        let out = self.badge.update(widget, old, new, ctx);
        Self::size(widget, new);
        out
    }
}

/// A data child written on its own (`Series`, `SelectItem`, ...): one muted line.
pub(super) struct DataSummary;

impl DataSummary {
    fn line(node: &RenderNode) -> String {
        let name = ["category", "label", "title", "name"].iter().find_map(|p| text(node, p));
        let mut out = node.component.clone();
        let value = text(node, "value");
        match (name, value) {
            (Some(n), Some(v)) => out.push_str(&format!(": {n} {v}")),
            (Some(n), None) | (None, Some(n)) => out.push_str(&format!(": {n}")),
            (None, None) => {}
        }
        if let Some(PropValue::List(v)) = node.prop("values").or(node.prop("points")).or(node.prop("data")) {
            out.push_str(&format!(" ({} values)", v.len()));
        }
        out
    }
}

impl ComponentFactory for DataSummary {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let l = text_label("openui-caption", &Self::line(node));
        l.add_css_class("openui-d-data");
        l.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Label>() {
            Some(l) => {
                l.set_text(&Self::line(new));
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }
}

fn text_content(node: &RenderNode, ctx: &NodeContext, _slot: &gtk::Box) -> gtk::Widget {
    let size = node
        .str_prop("size")
        .filter(|s| ["small", "default", "large", "small-heavy", "large-heavy"].contains(s))
        .unwrap_or("default");
    let l = markup_label("openui-d-textcontent-label", &text(node, "text").unwrap_or_default(), ctx);
    l.add_css_class(&format!("openui-d-size-{size}"));
    if size.ends_with("heavy") {
        l.update_property(&[gtk::accessible::Property::RoleDescription("heading")]);
    }
    l.upcast()
}

fn header(title: Option<String>, subtitle: Option<String>, title_class: &str) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
    if let Some(t) = title {
        let l: gtk::Label = glib::Object::builder().property("accessible-role", gtk::AccessibleRole::Heading).build();
        l.set_wrap(true);
        l.set_xalign(0.0);
        l.set_text(&t);
        l.add_css_class(title_class);
        b.append(&l);
    }
    if let Some(s) = subtitle {
        b.append(&text_label("openui-d-subtitle", &s));
    }
    b.upcast()
}

fn card_header(node: &RenderNode, _ctx: &NodeContext, _slot: &gtk::Box) -> gtk::Widget {
    header(text(node, "title"), text(node, "subtitle"), "openui-d-header-title")
}

fn inline_header(node: &RenderNode, _ctx: &NodeContext, _slot: &gtk::Box) -> gtk::Widget {
    header(text(node, "heading"), text(node, "description"), "openui-d-inline-heading")
}

/// The tone class of a change: `+3.4%` success, `-0.3%` danger, else neutral.
fn sign_tone(t: &str) -> &'static str {
    match t.trim_start().chars().next() {
        Some('+') => "success",
        Some('-' | '−') => "danger",
        _ => "neutral",
    }
}

fn value_text(node: &RenderNode, _ctx: &NodeContext, _slot: &gtk::Box, bold: bool) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let size = node.str_prop("size").filter(|s| ["xs", "sm", "md", "lg"].contains(s)).unwrap_or("md");
    let v = text_label("openui-d-value", &text(node, "value").unwrap_or_default());
    v.add_css_class(&format!("openui-d-value-{size}"));
    toggle_class(&v, "openui-d-bold", bold);
    toggle_class(&v, "openui-tnum", node.str_prop("variant") == Some("number"));
    b.append(&v);
    if let Some(sub) = text(node, "subtext") {
        let l = text_label("openui-d-subtext", &sub);
        match node.str_prop("subtextVariant") {
            Some("metric") => l.add_css_class(&format!("openui-d-tone-{}", sign_tone(&sub))),
            Some("number") => l.add_css_class("openui-tnum"),
            _ => {}
        }
        b.append(&l);
    }
    b.upcast()
}

fn trend(node: &RenderNode) -> Option<(bool, String)> {
    let PropValue::Map(m) = node.prop("trend")? else { return None };
    let up = m.get("direction").and_then(PropValue::as_str) != Some("down");
    let v = m.get("value").and_then(PropValue::to_display_text).unwrap_or_default();
    Some((up, v))
}

fn metric(node: &RenderNode, _ctx: &NodeContext, _slot: &gtk::Box, strike: bool) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let v = text_label("openui-d-metric-value", &text(node, "value").unwrap_or_default());
    v.set_hexpand(false);
    row.append(&v);
    if strike && let Some(prev) = text(node, "previousValue") {
        let p = text_label("openui-d-metric-previous", &prev);
        p.add_css_class("openui-strike");
        row.append(&p);
    }
    if let Some((up, value)) = trend(node) {
        let t = text_label("openui-d-trend", &format!("{} {value}%", if up { "▲" } else { "▼" }));
        t.add_css_class(if up { "openui-d-tone-success" } else { "openui-d-tone-danger" });
        t.update_property(&[gtk::accessible::Property::Label(&format!(
            "{} {value} percent",
            if up { "Up" } else { "Down" }
        ))]);
        row.append(&t);
    }
    b.append(&row);
    if let Some(sub) = text(node, "subtext") {
        b.append(&text_label("openui-d-subtext", &sub));
    }
    b.upcast()
}

const TONES: &[&str] = &["neutral", "info", "warning", "success", "danger", "error"];

fn tone_icon(tone: &str) -> &'static str {
    match tone {
        "info" => "info",
        "warning" | "error" => "triangle-alert",
        "success" => "circle-check",
        "danger" => "circle-x",
        _ => "message-square",
    }
}

fn callout_box(tone: &str, title: Option<String>, slot: &gtk::Box) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    // Upstream draws `error` with the warning palette.
    let palette = if tone == "error" { "warning" } else { tone };
    row.add_css_class(&format!("openui-d-tone-box-{palette}"));
    row.add_css_class("openui-d-callout-box");
    let icon = icon_image(tone_icon(tone), 18);
    icon.set_valign(gtk::Align::Start);
    icon.add_css_class("openui-d-callout-icon");
    row.append(&icon);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
    col.set_hexpand(true);
    if let Some(t) = title {
        col.append(&text_label("openui-d-callout-title", &t));
    }
    col.append(slot);
    row.append(&col);
    row.upcast()
}

fn text_callout(node: &RenderNode, _ctx: &NodeContext, slot: &gtk::Box) -> gtk::Widget {
    let tone = node.str_prop("variant").filter(|v| TONES.contains(v)).unwrap_or("neutral");
    callout_box(tone, text(node, "title"), slot)
}

/// `Callout(variant, title, description, visible)`: a toned banner; with a bound `visible` it
/// hides while that is false and sets it to false 3 s after it shows (upstream auto-dismiss).
struct CalloutFactory;

struct CalloutState {
    slot: gtk::Box,
    timer: Option<glib::SourceId>,
}

fn callout_visible(node: &RenderNode) -> (bool, bool) {
    match node.prop("visible") {
        Some(PropValue::Binding { value, .. }) => {
            (true, value == &serde_json::json!(true) || value == &serde_json::json!("true"))
        }
        _ => (false, true),
    }
}

impl CalloutFactory {
    fn apply(outer: &gtk::Box, st: &Rc<std::cell::RefCell<CalloutState>>, node: &RenderNode, ctx: &NodeContext) {
        let slot = st.borrow().slot.clone();
        if let Some(p) = slot.parent().and_downcast::<gtk::Box>() {
            p.remove(&slot);
        }
        while let Some(c) = outer.first_child() {
            outer.remove(&c);
        }
        let tone = node.str_prop("variant").filter(|v| TONES.contains(v)).unwrap_or("info");
        outer.append(&callout_box(tone, text(node, "title"), &slot));
        let (bound, visible) = callout_visible(node);
        outer.set_visible(visible);
        if let Some(t) = st.borrow_mut().timer.take() {
            t.remove();
        }
        if bound && visible {
            let h = ctx.handle().clone();
            let weak = Rc::downgrade(st);
            let id = glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
                if let Some(st) = weak.upgrade() {
                    st.borrow_mut().timer = None;
                }
                h.user_input("visible", "callout", serde_json::Value::Bool(false));
            });
            st.borrow_mut().timer = Some(id);
        }
    }
}

impl ComponentFactory for CalloutFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        outer.add_css_class("openui-d-callout");
        let slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let st = set_state(&outer, CalloutState { slot, timer: None });
        Self::apply(&outer, &st, node, ctx);
        outer.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        let (Some(outer), Some(st)) = (widget.downcast_ref::<gtk::Box>(), state::<CalloutState>(widget)) else {
            return UpdateOutcome::Replace;
        };
        Self::apply(outer, &st, new, ctx);
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        if let Some(st) = state::<CalloutState>(widget) {
            sync_box_children(&st.borrow().slot, children);
        }
    }

    fn dispose(&self, widget: &gtk::Widget, _ctx: &NodeContext) {
        if let Some(st) = state::<CalloutState>(widget)
            && let Some(t) = st.borrow_mut().timer.take()
        {
            t.remove();
        }
    }
}

fn tag_block(node: &RenderNode, _ctx: &NodeContext, _slot: &gtk::Box) -> gtk::Widget {
    let size = node.str_prop("size").filter(|s| ["sm", "md", "lg"].contains(s)).unwrap_or("md");
    let flow = gtk::FlowBox::new();
    flow.set_selection_mode(gtk::SelectionMode::None);
    flow.set_column_spacing(6);
    flow.set_row_spacing(6);
    flow.set_max_children_per_line(64);
    flow.set_homogeneous(false);
    for t in super::strings(node.prop("tags")) {
        let l = gtk::Label::new(Some(&t));
        l.add_css_class("openui-badge");
        l.add_css_class(&format!("openui-d-tag-{size}"));
        flow.append(&l);
    }
    flow.upcast()
}

fn entity_list(node: &RenderNode, _ctx: &NodeContext, _slot: &gtk::Box) -> gtk::Widget {
    let grid = gtk::Grid::new();
    grid.set_column_spacing(16);
    grid.set_row_spacing(0);
    let small = node.str_prop("size") == Some("small");
    toggle_class(&grid, "openui-d-entitylist-small", small);
    let mut row = 0;
    let mut put = |m: &indexmap::IndexMap<String, PropValue>, class: &str| {
        let t = |k: &str| m.get(k).and_then(PropValue::to_display_text).unwrap_or_default();
        let left = text_label(class, &t("left"));
        left.set_hexpand(true);
        let right = text_label(class, &t("right"));
        right.set_xalign(1.0);
        if m.get("rightVariant").and_then(PropValue::as_str) == Some("number") {
            right.add_css_class("openui-tnum");
        }
        left.add_css_class("openui-d-entity-cell");
        right.add_css_class("openui-d-entity-cell");
        grid.attach(&left, 0, row, 1, 1);
        grid.attach(&right, 1, row, 1, 1);
        row += 1;
    };
    if let Some(PropValue::Map(h)) = node.prop("header") {
        put(h, "openui-d-entity-head");
    }
    for r in super::items(node.prop("rows")) {
        if let PropValue::Map(m) = r {
            put(m, "openui-d-entity-row");
        }
    }
    if let Some(PropValue::Map(f)) = node.prop("footer") {
        put(f, "openui-d-entity-foot");
    }
    grid.upcast()
}

/// `ListBlock(items, variant, size)`: list items in order, numbered when `variant` is
/// `number` (the default), with their images when it is `image`.
struct ListBlockFactory;

#[derive(Default)]
struct ListBlockState {
    numbered: bool,
}

/// The marker label of a `ListItem` widget (its first child row's first child).
fn list_marker(item: &gtk::Widget) -> Option<gtk::Label> {
    item.first_child()?.first_child().and_downcast::<gtk::Label>()
}

impl ComponentFactory for ListBlockFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
        b.add_css_class("openui-d-listblock");
        set_state(&b, ListBlockState { numbered: node.str_prop("variant") != Some("image") });
        toggle_class(&b, "openui-d-listblock-small", node.str_prop("size") == Some("small"));
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(st) = state::<ListBlockState>(widget) else { return UpdateOutcome::Replace };
        st.borrow_mut().numbered = new.str_prop("variant") != Some("image");
        toggle_class(widget, "openui-d-listblock-small", new.str_prop("size") == Some("small"));
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let (Some(b), Some(st)) = (widget.downcast_ref::<gtk::Box>(), state::<ListBlockState>(widget)) else { return };
        sync_box_children(b, children);
        let numbered = st.borrow().numbered;
        for (i, c) in children.iter().enumerate() {
            if let Some(m) = list_marker(c.widget) {
                m.set_text(&(i + 1).to_string());
                m.set_visible(numbered);
            }
        }
    }
}

fn list_item(node: &RenderNode, ctx: &NodeContext, slot: &gtk::Box) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("openui-d-listitem-row");
    let marker = gtk::Label::new(None);
    marker.add_css_class("openui-d-list-number");
    marker.set_valign(gtk::Align::Center);
    marker.set_visible(false);
    row.append(&marker);
    slot.set_size_request(44, 44);
    slot.set_valign(gtk::Align::Center);
    row.append(slot);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
    col.set_hexpand(true);
    col.set_valign(gtk::Align::Center);
    col.append(&text_label("openui-d-listitem-title", &text(node, "title").unwrap_or_default()));
    if let Some(sub) = text(node, "subtitle") {
        col.append(&text_label("openui-d-subtitle", &sub));
    }
    row.append(&col);
    let has_action = crate::bindings::plan_of(node.prop("action")).is_some();
    if let Some(label) = text(node, "actionLabel").or(has_action.then(String::new)) {
        let b = if label.is_empty() {
            let b = gtk::Button::new();
            b.set_child(Some(&icon_image("chevron-right", 16)));
            b.update_property(&[gtk::accessible::Property::Label(&text(node, "title").unwrap_or_default())]);
            b
        } else {
            gtk::Button::with_label(&label)
        };
        b.add_css_class("openui-d-listitem-action");
        b.set_valign(gtk::Align::Center);
        b.set_sensitive(has_action);
        let h = ctx.handle().clone();
        b.connect_clicked(move |_| h.activate_with("action", None, false));
        row.append(&b);
    }
    row.upcast()
}

const ICON_SIZES: &[(&str, i32)] =
    &[("xs", 14), ("s", 16), ("sm", 16), ("m", 20), ("md", 20), ("l", 24), ("lg", 24), ("xl", 30)];

fn icon_text(node: &RenderNode, _ctx: &NodeContext, _slot: &gtk::Box) -> gtk::Widget {
    let vertical = node.str_prop("layout") == Some("vertical");
    let b = gtk::Box::new(if vertical { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 10);
    let size = node.str_prop("iconSize").and_then(|s| ICON_SIZES.iter().find(|(k, _)| *k == s)).map_or(20, |p| p.1);
    if let Some(name) = text(node, "icon") {
        let tile = gtk::Box::new(gtk::Orientation::Vertical, 0);
        tile.add_css_class("openui-d-icon-tile");
        let variant = node
            .str_prop("iconVariant")
            .filter(|v| ["neutral", "info", "success", "warning", "danger", "inverted", "filled", "soft"].contains(v))
            .unwrap_or("neutral");
        tile.add_css_class(&format!("openui-d-icon-{variant}"));
        let img = icon_image(&name, size);
        img.set_halign(gtk::Align::Center);
        img.set_valign(gtk::Align::Center);
        img.set_vexpand(true);
        tile.set_size_request(size + 16, size + 16);
        tile.set_halign(gtk::Align::Start);
        tile.set_valign(gtk::Align::Center);
        tile.append(&img);
        b.append(&tile);
    }
    let col = gtk::Box::new(gtk::Orientation::Vertical, 1);
    col.set_valign(gtk::Align::Center);
    let title = text_label("openui-d-icontext-title", &text(node, "title").unwrap_or_default());
    toggle_class(&title, "openui-d-bold", node.bool_prop("bold") == Some(true));
    col.append(&title);
    if let Some(sub) = text(node, "subtitle") {
        col.append(&text_label("openui-d-subtitle", &sub));
    }
    b.append(&col);
    b.upcast()
}

fn image_text(node: &RenderNode, _ctx: &NodeContext, slot: &gtk::Box, large: bool) -> gtk::Widget {
    let vertical = large || node.str_prop("layout") == Some("vertical");
    let b = gtk::Box::new(if vertical { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 10);
    let size = if large {
        -1
    } else {
        node.f64_prop("imageSize").filter(|s| s.is_finite()).map_or(44, |s| s.clamp(16.0, 240.0) as i32)
    };
    slot.set_size_request(size, -1);
    slot.set_valign(gtk::Align::Center);
    b.append(slot);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 1);
    col.set_valign(gtk::Align::Center);
    col.set_hexpand(true);
    let title = text_label("openui-d-icontext-title", &text(node, "title").unwrap_or_default());
    toggle_class(&title, "openui-d-bold", node.bool_prop("bold") == Some(true) || large);
    col.append(&title);
    if let Some(sub) = text(node, "subtitle") {
        col.append(&text_label("openui-d-subtitle", &sub));
    }
    b.append(&col);
    b.upcast()
}

/// `ImageGallery(images)`: a grid of thumbnails (normalized into `Image` children); clicking one
/// opens it large in a dialog with its details.
struct GalleryFactory;

impl ComponentFactory for GalleryFactory {
    fn create(&self, _node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let w = OpenUiLayout::new(Mode::Grid { columns: 3, min_child: Some(140.0), gap: 8.0 });
        w.add_css_class("openui-d-gallery");
        w.upcast()
    }

    fn update(&self, _w: &gtk::Widget, _o: &RenderNode, _n: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], ctx: &NodeContext) {
        let thumbs = slot_widgets(children, "thumbs");
        sync_parented_children(widget, &thumbs);
        for (i, t) in thumbs.iter().enumerate() {
            if state::<GalleryClick>(t).is_some() {
                continue;
            }
            set_state(t, GalleryClick);
            let click = gtk::GestureClick::new();
            let h = ctx.handle().clone();
            click.connect_released(move |g, _, _, _| {
                if let Some(w) = g.widget() {
                    open_preview(&w, &h, i);
                }
            });
            t.add_controller(click);
            t.set_cursor_from_name(Some("zoom-in"));
        }
    }
}

/// Marks a thumbnail that already has its click handler.
struct GalleryClick;

/// A larger view of thumbnail `index`: the same image source in a dialog, with its details.
fn open_preview(thumb: &gtk::Widget, handle: &crate::NodeHandle, index: usize) {
    // Only items with a source have a thumbnail to enlarge.
    let Some((alt, details)) = handle
        .node(|n| {
            let v = super::items(n.prop("images")).get(index).cloned().cloned()?;
            super::field_text(&v, "src")?;
            Some((super::field_text(&v, "alt"), super::field_text(&v, "details")))
        })
        .flatten()
    else {
        return;
    };
    let window = gtk::Window::builder().modal(true).default_width(720).default_height(560).build();
    window.set_title(Some(alt.as_deref().unwrap_or("Image")));
    if let Some(root) = thumb.root().and_downcast::<gtk::Window>() {
        window.set_transient_for(Some(&root));
    }
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.set_margin_top(12);
    b.set_margin_bottom(12);
    b.set_margin_start(12);
    b.set_margin_end(12);
    // The thumbnail's own drawing, scaled up: it already holds the decoded (policy-checked) image.
    let paintable = gtk::WidgetPaintable::new(Some(thumb));
    let pic = gtk::Picture::for_paintable(&paintable);
    pic.set_vexpand(true);
    pic.set_content_fit(gtk::ContentFit::Contain);
    b.append(&pic);
    if let Some(d) = details.or(alt) {
        b.append(&text_label("openui-caption", &d));
    }
    window.set_child(Some(&b));
    window.present();
}
