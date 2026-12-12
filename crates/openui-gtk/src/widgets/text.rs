//! Text components of the Intelligent UI library: `Title`, `Text`, `Caption`, `Label`,
//! `Badge`, `Link`, `Quote`, `Code`, `List`, `ListItem`, plus `Icon` (used inside `Text`,
//! `Badge` and `Popover` triggers).
//!
//! Model text is never Pango markup: `Title`, `Caption`, `Label`, `Badge` and `Code` set plain
//! text; `Text`, `ListItem` and `Quote` go through [`super::inline::to_markup`], which escapes
//! everything and only adds its own tags. Links never open anything: a click becomes an
//! `open_url` host event through [`crate::NodeHandle::open_url`], which accepts only absolute
//! http(s) URLs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use super::inline::to_markup;
use super::layout_widget::{Align, Flex, Mode, OpenUiLayout};
use super::style::{
    enum_prop, fg_class, host_of, set_class_group, set_state, state, sync_parented_children, text_prop, toggle_class,
    web_url,
};
use crate::node::{PropValue, RenderNode, WidgetKey};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome};
use crate::session::NodeHandle;

pub(crate) fn register(r: &mut Registry) {
    r.insert("Title", Rc::new(TitleFactory));
    r.insert("Text", Rc::new(TextFactory));
    r.insert("Caption", Rc::new(CaptionFactory));
    r.insert("Label", Rc::new(FieldLabelFactory));
    r.insert("Badge", Rc::new(BadgeFactory));
    r.insert("Link", Rc::new(LinkFactory));
    r.insert("Quote", Rc::new(QuoteFactory));
    r.insert("Code", Rc::new(CodeFactory));
    r.insert("List", Rc::new(ListFactory));
    r.insert("ListItem", Rc::new(ListItemFactory));
    r.insert("Icon", Rc::new(IconFactory));
}

/// A wrapping, left-aligned label for model text.
fn text_label() -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_use_markup(false);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_xalign(0.0);
    l.set_yalign(0.0);
    l
}

use super::set_selectable;

/// Sets markup only when it changed (keeps selection and avoids relayout).
fn set_markup_if_changed(l: &gtk::Label, markup: &str) {
    if !l.uses_markup() || l.label() != markup {
        l.set_markup(markup);
    }
}

fn set_text_if_changed(l: &gtk::Label, text: &str) {
    if l.uses_markup() {
        l.set_use_markup(false);
    }
    if l.label() != text {
        l.set_label(text);
    }
}

/// Routes `<a href>` clicks in a label to the host as `open_url`, never to the desktop.
fn route_links(l: &gtk::Label, handle: &NodeHandle) {
    let handle = handle.clone();
    l.connect_activate_link(move |_, uri| {
        handle.open_url(uri);
        glib::Propagation::Stop
    });
}

/// The display text of a `string | Node[]` prop's scalar parts.
fn scalar_text(v: Option<&PropValue>) -> String {
    match v {
        Some(PropValue::List(items)) => items.iter().map(|i| scalar_text(Some(i))).collect(),
        Some(PropValue::Node(_)) => String::new(),
        Some(v) => v.to_display_text().unwrap_or_default(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// Title

fn heading_level(size: &str) -> i32 {
    match size {
        "3xl" => 1,
        "2xl" | "xl" | "lg" => 2,
        "md" => 3,
        _ => 4,
    }
}

/// `Title`: a heading label; its accessible level follows its size.
struct TitleFactory;

/// Whether numbers may count up in this update (motion decides the rest): never while the
/// program streams, where a literal arrives digit by digit.
fn may_count(ctx: &NodeContext) -> bool {
    !ctx.handle().is_streaming()
}

impl TitleFactory {
    fn apply(l: &gtk::Label, node: &RenderNode, count: bool) {
        crate::motion::set_label_text(l, &text_prop(node, "text"), false, count);
        let size = enum_prop(node, "size", &["sm", "md", "lg", "xl", "2xl", "3xl"]).unwrap_or("md");
        set_class_group(l, "openui-size-", Some(&format!("openui-size-{size}")));
        l.update_property(&[gtk::accessible::Property::Level(heading_level(size))]);
        let fg = fg_class(node.str_prop("color"));
        set_class_group(l, "openui-fg-", None);
        set_class_group(l, "openui-raw-fg-", None);
        if let Some(c) = fg {
            l.add_css_class(&c);
        }
    }
}

impl ComponentFactory for TitleFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let l: gtk::Label = glib::Object::builder().property("accessible-role", gtk::AccessibleRole::Heading).build();
        l.set_wrap(true);
        // Words stay whole, so the minimum width is the longest word: a KPI value such as
        // `$14.5M` is never broken over two lines; its container makes room or reflows.
        l.set_wrap_mode(gtk::pango::WrapMode::Word);
        l.set_xalign(0.0);
        l.add_css_class("openui-title");
        l.add_css_class("openui-tnum");
        set_selectable(&l, false);
        Self::apply(&l, node, false);
        l.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Label>() {
            Some(l) => {
                Self::apply(l, new, may_count(ctx));
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Text

/// Style classes shared by both Text modes.
fn apply_text_style(w: &gtk::Widget, node: &RenderNode) {
    let size = enum_prop(node, "size", &["xs", "sm", "md", "lg"]).unwrap_or("default");
    set_class_group(w, "openui-size-", Some(&format!("openui-size-{size}")));
    let weight = enum_prop(node, "weight", &["normal", "medium", "semibold"]);
    set_class_group(w, "openui-weight-", weight.map(|x| format!("openui-weight-{x}")).as_deref());
    toggle_class(w, "openui-italic", node.bool_prop("italic") == Some(true));
    toggle_class(w, "openui-strike", node.bool_prop("lineThrough") == Some(true));
    toggle_class(w, "openui-tnum", node.bool_prop("tabularNums") == Some(true));
    set_class_group(w, "openui-fg-", None);
    set_class_group(w, "openui-raw-fg-", None);
    if let Some(c) = fg_class(node.str_prop("color")) {
        w.add_css_class(&c);
    }
}

fn max_lines(node: &RenderNode) -> Option<i32> {
    node.f64_prop("maxLines").filter(|n| n.is_finite() && *n >= 1.0).map(|n| n.round().min(1000.0) as i32)
}

fn apply_lines(l: &gtk::Label, lines: Option<i32>) {
    match lines {
        Some(n) => {
            l.set_lines(n);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        }
        None => {
            l.set_lines(-1);
            l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        }
    }
}

/// A `Text` whose `text` list holds components (Icon, Badge, ...).
fn has_inline_nodes(node: &RenderNode) -> bool {
    fn walk(v: &PropValue) -> bool {
        match v {
            PropValue::Node(_) => true,
            PropValue::List(items) => items.iter().any(walk),
            _ => false,
        }
    }
    node.prop("text").is_some_and(walk)
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(String),
    Node(WidgetKey),
}

fn parts_of(node: &RenderNode) -> Vec<Part> {
    fn walk(v: &PropValue, out: &mut Vec<Part>) {
        match v {
            PropValue::Node(n) => out.push(Part::Node(n.key.clone())),
            PropValue::List(items) => items.iter().for_each(|i| walk(i, out)),
            other => {
                if let Some(t) = other.to_display_text()
                    && !t.is_empty()
                {
                    out.push(Part::Text(t));
                }
            }
        }
    }
    let mut out = Vec::new();
    if let Some(v) = node.prop("text") {
        walk(v, &mut out);
    }
    out
}

pub(crate) struct InlineTextState {
    parts: Vec<Part>,
    labels: Vec<gtk::Label>,
    children: HashMap<WidgetKey, gtk::Widget>,
    handle: NodeHandle,
    lines: Option<i32>,
}

/// `Text`: a paragraph `GtkLabel` with inline Markdown; when `text` mixes strings and
/// components it becomes a wrapping row of label runs and the components' own widgets.
struct TextFactory;

impl TextFactory {
    fn apply_label(l: &gtk::Label, node: &RenderNode, count: bool) {
        let markup = to_markup(&scalar_text(node.prop("text")));
        crate::motion::set_label_text(l, &markup.text, true, count);
        set_selectable(l, markup.has_links);
        apply_lines(l, max_lines(node));
        apply_text_style(l.upcast_ref(), node);
    }

    fn arrange(container: &gtk::Widget, st: &mut InlineTextState) {
        let mut desired = Vec::new();
        let mut li = 0;
        for p in &st.parts {
            match p {
                Part::Text(t) => {
                    if st.labels.len() <= li {
                        let l = text_label();
                        route_links(&l, &st.handle);
                        st.labels.push(l);
                    }
                    let l = &st.labels[li];
                    let markup = to_markup(t);
                    set_markup_if_changed(l, &markup.text);
                    set_selectable(l, markup.has_links);
                    apply_lines(l, st.lines);
                    desired.push(l.clone().upcast());
                    li += 1;
                }
                Part::Node(k) => {
                    if let Some(w) = st.children.get(k) {
                        w.set_valign(gtk::Align::Center);
                        desired.push(w.clone());
                    }
                }
            }
        }
        st.labels.truncate(li);
        sync_parented_children(container, &desired);
    }
}

impl ComponentFactory for TextFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        if has_inline_nodes(node) {
            let w = OpenUiLayout::new(Mode::Flex(Flex {
                row: true,
                gap: Some(3.0),
                align: Align::Center,
                wrap: true,
                ..Flex::default()
            }));
            w.add_css_class("openui-text");
            w.add_css_class("openui-text-inline");
            apply_text_style(w.upcast_ref(), node);
            set_state(
                &w,
                InlineTextState {
                    parts: parts_of(node),
                    labels: Vec::new(),
                    children: HashMap::new(),
                    handle: ctx.handle().clone(),
                    lines: max_lines(node),
                },
            );
            return w.upcast();
        }
        let l = text_label();
        l.add_css_class("openui-text");
        route_links(&l, ctx.handle());
        Self::apply_label(&l, node, false);
        l.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        let inline = has_inline_nodes(new);
        if let Some(l) = widget.downcast_ref::<gtk::Label>() {
            if inline {
                return UpdateOutcome::Replace;
            }
            Self::apply_label(l, new, may_count(ctx));
            return UpdateOutcome::Updated;
        }
        match (inline, state::<InlineTextState>(widget)) {
            (true, Some(st)) => {
                apply_text_style(widget, new);
                let mut s = st.borrow_mut();
                s.parts = parts_of(new);
                s.lines = max_lines(new);
                UpdateOutcome::Updated
            }
            _ => UpdateOutcome::Replace,
        }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(st) = state::<InlineTextState>(widget) else { return };
        let mut s = st.borrow_mut();
        s.children = children.iter().map(|c| (c.key.clone(), c.widget.clone())).collect();
        Self::arrange(widget, &mut s);
    }
}

// ---------------------------------------------------------------------------------------------
// Caption, Label

/// `Caption`: small secondary text.
struct CaptionFactory;

impl ComponentFactory for CaptionFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let l = text_label();
        l.add_css_class("openui-caption");
        set_selectable(&l, false);
        self.update(l.upcast_ref(), node, node, ctx);
        l.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(l) = widget.downcast_ref::<gtk::Label>() else { return UpdateOutcome::Replace };
        set_text_if_changed(l, &text_prop(new, "text"));
        set_class_group(l, "openui-fg-", None);
        set_class_group(l, "openui-raw-fg-", None);
        if let Some(c) = fg_class(new.str_prop("color")) {
            l.add_css_class(&c);
        }
        UpdateOutcome::Updated
    }
}

/// `Label`: a field or group label.
struct FieldLabelFactory;

impl ComponentFactory for FieldLabelFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let l = text_label();
        l.add_css_class("openui-label");
        l.set_text(&text_prop(node, "text"));
        l.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(l) = widget.downcast_ref::<gtk::Label>() else { return UpdateOutcome::Replace };
        set_text_if_changed(l, &text_prop(new, "text"));
        UpdateOutcome::Updated
    }
}

// ---------------------------------------------------------------------------------------------
// Badge, Icon

const BADGE_TONES: &[&str] = &["neutral", "info", "success", "warning", "danger", "purple", "pink"];

/// Badges up to this many characters show their whole text; longer ones ellipsize at no
/// fewer than this many.
const BADGE_MIN_CHARS: i32 = 24;

/// `Badge`: a pill with an optional leading icon.
struct BadgeFactory;

impl BadgeFactory {
    fn apply(b: &gtk::Box, node: &RenderNode, count: bool) {
        let (Some(icon), Some(label)) =
            (b.first_child().and_downcast::<gtk::Image>(), b.last_child().and_downcast::<gtk::Label>())
        else {
            return;
        };
        let text = text_prop(node, "text");
        // A short badge (`+19.5%`, `3 critical`) is never ellipsized: its minimum width is
        // its whole text, so a squeezed parent reflows instead of showing `+19.…`. Only a
        // long one may ellipsize, and never below `BADGE_MIN_CHARS`.
        let long = text.chars().count() > BADGE_MIN_CHARS as usize;
        label.set_ellipsize(if long { gtk::pango::EllipsizeMode::End } else { gtk::pango::EllipsizeMode::None });
        label.set_width_chars(if long { BADGE_MIN_CHARS } else { -1 });
        crate::motion::set_label_text(&label, &text, false, count);
        let tone = enum_prop(node, "color", BADGE_TONES).unwrap_or("neutral");
        set_class_group(b, "openui-tone-", Some(&format!("openui-tone-{tone}")));
        match node.str_prop("icon").filter(|i| !i.trim().is_empty()) {
            Some(name) => {
                super::data::icon::set_image(&icon, Some(name));
                icon.set_visible(true);
            }
            None => icon.set_visible(false),
        }
    }
}

impl ComponentFactory for BadgeFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        b.add_css_class("openui-badge");
        b.set_halign(gtk::Align::Start);
        b.set_valign(gtk::Align::Center);
        // Decorative: the badge text names it.
        let icon: gtk::Image = super::decorative();
        icon.set_pixel_size(14);
        b.append(&icon);
        let label = gtk::Label::new(None);
        label.set_max_width_chars(40);
        b.append(&label);
        Self::apply(&b, node, false);
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Box>() {
            Some(b) => {
                Self::apply(b, new, may_count(ctx));
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }
}

/// `Icon`: the Lucide 0.575 icon by name (see `data::icon`), `circle-dot` for unknown names,
/// in the token color at 14/18/24/32 px.
struct IconFactory;

impl IconFactory {
    fn apply(img: &gtk::Image, node: &RenderNode) {
        let name = text_prop(node, "name");
        super::data::icon::set_image(img, Some(&name));
        let px = match enum_prop(node, "size", &["sm", "md", "lg", "xl"]).unwrap_or("md") {
            "sm" => 14,
            "lg" => 24,
            "xl" => 32,
            _ => 18,
        };
        img.set_pixel_size(px);
        img.update_property(&[gtk::accessible::Property::Label(&name)]);
        set_class_group(img, "openui-fg-", None);
        set_class_group(img, "openui-raw-fg-", None);
        if let Some(c) = fg_class(node.str_prop("color")) {
            img.add_css_class(&c);
        }
    }
}

impl ComponentFactory for IconFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let img = gtk::Image::new();
        img.add_css_class("openui-icon");
        img.set_halign(gtk::Align::Start);
        Self::apply(&img, node);
        img.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Image>() {
            Some(i) => {
                Self::apply(i, new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Link

/// `Link`: a `GtkLinkButton` for an absolute http(s) URL (activation becomes an `open_url`
/// host event; the SDK never opens it), or plain text for any other URL.
struct LinkFactory;

impl LinkFactory {
    fn text(node: &RenderNode, url: &str) -> String {
        let t = text_prop(node, "text");
        if t.trim().is_empty() { host_of(url) } else { t }
    }
}

impl ComponentFactory for LinkFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let raw = text_prop(node, "url");
        let Some(url) = web_url(&raw) else {
            let l = text_label();
            l.add_css_class("openui-link-plain");
            l.set_text(&text_prop(node, "text"));
            return l.upcast();
        };
        let b = gtk::LinkButton::new(&url);
        b.add_css_class("openui-link");
        b.set_halign(gtk::Align::Start);
        let label = gtk::Label::new(Some(&Self::text(node, &url)));
        label.set_wrap(true);
        label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        label.set_xalign(0.0);
        // The arrow is visual. GTK 4.14 ignores the label property on links, so the link is
        // named by its text label (M5 AT-SPI check).
        let arrow: gtk::Label = super::decorative();
        arrow.set_text("\u{2197}");
        arrow.set_valign(gtk::Align::Start);
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        content.append(&label);
        content.append(&arrow);
        b.set_child(Some(&content));
        b.set_tooltip_text(Some(&url));
        b.update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
        let handle = ctx.handle().clone();
        b.connect_activate_link(move |b| {
            handle.open_url(&b.uri());
            glib::Propagation::Stop
        });
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let url = web_url(&text_prop(new, "url"));
        match (widget.downcast_ref::<gtk::LinkButton>(), url) {
            (Some(b), Some(url)) => {
                if b.uri() != url {
                    b.set_uri(&url);
                    b.set_tooltip_text(Some(&url));
                }
                if let Some(l) = b.child().and_then(|c| c.first_child()).and_downcast::<gtk::Label>() {
                    set_text_if_changed(&l, &Self::text(new, &url));
                }
                UpdateOutcome::Updated
            }
            (None, None) => match widget.downcast_ref::<gtk::Label>() {
                Some(l) => {
                    set_text_if_changed(l, &text_prop(new, "text"));
                    UpdateOutcome::Updated
                }
                None => UpdateOutcome::Replace,
            },
            _ => UpdateOutcome::Replace,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Quote

/// `Quote`: a quotation with a side rule and an optional cite line.
struct QuoteFactory;

impl QuoteFactory {
    fn apply(b: &gtk::Box, node: &RenderNode) {
        let (Some(text), Some(cite)) =
            (b.first_child().and_downcast::<gtk::Label>(), b.last_child().and_downcast::<gtk::Label>())
        else {
            return;
        };
        let markup = to_markup(&text_prop(node, "text"));
        set_markup_if_changed(&text, &markup.text);
        set_selectable(&text, markup.has_links);
        match node.prop("cite").and_then(PropValue::to_display_text).filter(|c| !c.trim().is_empty()) {
            Some(c) => {
                set_text_if_changed(&cite, &format!("\u{2014} {c}"));
                cite.set_visible(true);
            }
            None => cite.set_visible(false),
        }
    }
}

impl ComponentFactory for QuoteFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
        b.add_css_class("openui-quote");
        b.update_property(&[gtk::accessible::Property::RoleDescription("Quote")]);
        let text = text_label();
        text.add_css_class("openui-quote-text");
        route_links(&text, ctx.handle());
        b.append(&text);
        let cite = text_label();
        cite.add_css_class("openui-quote-cite");
        b.append(&cite);
        Self::apply(&b, node);
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Box>() {
            Some(b) => {
                Self::apply(b, new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Code

pub(crate) struct CodeState {
    code: String,
    lang: gtk::Label,
    body: gtk::Label,
    copy: gtk::Button,
    reset: Option<glib::SourceId>,
}

/// `Code`: a monospace block with a language header and a Copy button. The button writes the
/// code to the clipboard only when the user clicks it; the SDK never reads the clipboard.
struct CodeFactory;

impl CodeFactory {
    fn apply(st: &mut CodeState, node: &RenderNode) {
        st.code = text_prop(node, "code");
        set_text_if_changed(&st.body, &st.code);
        let lang = node.str_prop("language").filter(|l| !l.trim().is_empty()).unwrap_or("code");
        set_text_if_changed(&st.lang, lang);
    }

    fn show_copy_state(st: &Rc<RefCell<CodeState>>, text: &str) {
        let mut s = st.borrow_mut();
        s.copy.set_label(text);
        if let Some(id) = s.reset.take() {
            id.remove();
        }
        let weak = Rc::downgrade(st);
        s.reset = Some(glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
            if let Some(st) = weak.upgrade() {
                let mut s = st.borrow_mut();
                s.reset = None;
                s.copy.set_label("Copy");
            }
        }));
    }
}

impl ComponentFactory for CodeFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("openui-code");
        root.set_overflow(gtk::Overflow::Hidden);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        head.add_css_class("openui-code-head");
        let lang = gtk::Label::new(None);
        lang.add_css_class("openui-code-lang");
        lang.set_hexpand(true);
        lang.set_xalign(0.0);
        head.append(&lang);
        let copy = gtk::Button::with_label("Copy");
        copy.add_css_class("openui-code-copy");
        copy.add_css_class("flat");
        copy.set_tooltip_text(Some("Copy code"));
        copy.update_property(&[gtk::accessible::Property::Label("Copy code")]);
        head.append(&copy);
        root.append(&head);
        let body = gtk::Label::new(None);
        body.add_css_class("openui-code-body");
        body.set_xalign(0.0);
        body.set_yalign(0.0);
        body.set_use_markup(false);
        set_selectable(&body, false);
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
        scroller.set_propagate_natural_height(true);
        scroller.set_child(Some(&body));
        root.append(&scroller);
        let st = set_state(&root, CodeState { code: String::new(), lang, body, copy: copy.clone(), reset: None });
        Self::apply(&mut st.borrow_mut(), node);
        let weak = Rc::downgrade(&st);
        copy.connect_clicked(move |b| {
            let Some(st) = weak.upgrade() else { return };
            let code = st.borrow().code.clone();
            b.clipboard().set_text(&code);
            Self::show_copy_state(&st, "Copied");
        });
        root.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match state::<CodeState>(widget) {
            Some(st) => {
                Self::apply(&mut st.borrow_mut(), new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }

    fn dispose(&self, widget: &gtk::Widget, _ctx: &NodeContext) {
        if let Some(st) = state::<CodeState>(widget)
            && let Some(id) = st.borrow_mut().reset.take()
        {
            id.remove();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// List, ListItem

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MarkerStyle {
    None,
    Bullet,
    Number,
    Chip,
    Text,
}

/// The marker column of one list row (a `List` string row or a `ListItem` widget).
pub(crate) struct RowParts {
    marker_col: gtk::Box,
    marker: gtk::Label,
    line: gtk::Box,
    body: gtk::Widget,
    /// The `ListItem`'s own `marker` prop.
    custom: Option<String>,
    /// What the enclosing `List` assigned: (text, style, last, timeline). `None` = standalone.
    assigned: Option<(String, MarkerStyle, bool, bool)>,
}

/// A step marker (1-2 letters or digits) shows as a chip.
fn is_step(m: &str) -> bool {
    let n = m.chars().count();
    (1..=2).contains(&n) && m.chars().all(|c| c.is_ascii_alphanumeric())
}

impl RowParts {
    fn new(body: &gtk::Widget) -> (gtk::Box, Self) {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.add_css_class("openui-list-row");
        let marker_col = gtk::Box::new(gtk::Orientation::Vertical, 0);
        marker_col.add_css_class("openui-list-marker");
        let marker: gtk::Label = super::decorative();
        marker.set_valign(gtk::Align::Start);
        marker_col.append(&marker);
        let line = gtk::Box::new(gtk::Orientation::Vertical, 0);
        line.add_css_class("openui-list-line");
        line.set_vexpand(true);
        line.set_halign(gtk::Align::Center);
        marker_col.append(&line);
        row.append(&marker_col);
        body.set_hexpand(true);
        row.append(body);
        (row, Self { marker_col, marker, line, body: body.clone(), custom: None, assigned: None })
    }

    fn refresh(&self) {
        let Some((assigned, style, last, timeline)) = &self.assigned else {
            self.marker_col.set_visible(false);
            self.body.set_margin_bottom(0);
            return;
        };
        let (text, style) = match &self.custom {
            Some(c) if !c.is_empty() => (c.clone(), if is_step(c) { MarkerStyle::Chip } else { MarkerStyle::Text }),
            _ => (assigned.clone(), *style),
        };
        self.marker_col.set_visible(style != MarkerStyle::None);
        set_text_if_changed(&self.marker, &text);
        let class = match style {
            MarkerStyle::Bullet => Some("openui-list-bullet"),
            MarkerStyle::Number => Some("openui-list-number"),
            MarkerStyle::Chip => Some("openui-list-chip"),
            MarkerStyle::Text => Some("openui-list-marker-text"),
            MarkerStyle::None => None,
        };
        for c in ["openui-list-bullet", "openui-list-number", "openui-list-chip", "openui-list-marker-text"] {
            toggle_class(&self.marker, c, Some(c) == class);
        }
        self.marker.set_halign(match style {
            MarkerStyle::Chip | MarkerStyle::Bullet => gtk::Align::Center,
            MarkerStyle::Number => gtk::Align::End,
            _ => gtk::Align::Start,
        });
        self.line.set_visible(*timeline && !*last);
        self.body.set_margin_bottom(if *timeline && !*last { 14 } else { 0 });
    }
}

pub(crate) struct ListState {
    /// For each item: a string (own row index) or a ListItem key.
    items: Vec<Part>,
    marker: String,
    timeline: bool,
    own: Vec<(gtk::Box, gtk::Label)>,
    children: HashMap<WidgetKey, gtk::Widget>,
    sizes: gtk::SizeGroup,
    handle: NodeHandle,
}

/// `List`: rows of strings (inline Markdown) and `ListItem`s with bullets, numbers, custom
/// markers (a `ListItem`'s `marker`) and an optional timeline line joining the markers.
struct ListFactory;

impl ListFactory {
    fn items(node: &RenderNode) -> Vec<Part> {
        let mut out = Vec::new();
        fn walk(v: &PropValue, out: &mut Vec<Part>) {
            match v {
                PropValue::List(items) => items.iter().for_each(|i| walk(i, out)),
                PropValue::Node(n) => out.push(Part::Node(n.key.clone())),
                PropValue::Null => {}
                other => out.push(Part::Text(other.to_display_text().unwrap_or_default())),
            }
        }
        if let Some(v) = node.prop("items") {
            walk(v, &mut out);
        }
        out
    }

    fn apply(w: &OpenUiLayout, st: &mut ListState, node: &RenderNode) {
        st.items = Self::items(node);
        st.marker = enum_prop(node, "marker", &["bullet", "number", "none"]).unwrap_or("bullet").to_string();
        st.timeline = node.bool_prop("timeline") == Some(true);
        w.set_mode(Mode::Flex(Flex { row: false, gap: Some(if st.timeline { 0.0 } else { 8.0 }), ..Flex::default() }));
        toggle_class(w, "openui-list-timeline", st.timeline);
        set_class_group(w, "openui-marker-", Some(&format!("openui-marker-{}", st.marker)));
    }

    fn arrange(w: &gtk::Widget, st: &mut ListState) {
        let n = st.items.len();
        let mut desired: Vec<gtk::Widget> = Vec::with_capacity(n);
        let mut oi = 0;
        for (i, item) in st.items.iter().enumerate() {
            let (text, style) = match (st.marker.as_str(), st.timeline) {
                ("number", false) => (format!("{}.", i + 1), MarkerStyle::Number),
                ("number", true) => ((i + 1).to_string(), MarkerStyle::Chip),
                ("none", _) => (String::new(), MarkerStyle::None),
                (_, true) => ("\u{25CF}".to_string(), MarkerStyle::Bullet),
                _ => ("\u{2022}".to_string(), MarkerStyle::Bullet),
            };
            let assigned = Some((text, style, i + 1 == n, st.timeline));
            let row: gtk::Widget = match item {
                Part::Text(t) => {
                    if st.own.len() <= oi {
                        let body = text_label();
                        body.add_css_class("openui-list-text");
                        route_links(&body, &st.handle);
                        let (row, parts) = RowParts::new(body.upcast_ref());
                        st.sizes.add_widget(&parts.marker_col);
                        set_state(&row, parts);
                        st.own.push((row, body));
                    }
                    let (row, body) = &st.own[oi];
                    let markup = to_markup(t);
                    set_markup_if_changed(body, &markup.text);
                    set_selectable(body, markup.has_links);
                    oi += 1;
                    row.clone().upcast()
                }
                Part::Node(k) => match st.children.get(k) {
                    Some(c) => c.clone(),
                    None => continue,
                },
            };
            if let Some(parts) = state::<RowParts>(&row) {
                let mut p = parts.borrow_mut();
                p.assigned = assigned;
                p.refresh();
                if row.has_css_class("openui-listitem") && !st.sizes.widgets().contains(&p.marker_col.clone().upcast())
                {
                    st.sizes.add_widget(&p.marker_col);
                }
            }
            desired.push(row);
        }
        for (row, _) in st.own.drain(oi..) {
            if let Some(p) = state::<RowParts>(&row) {
                st.sizes.remove_widget(&p.borrow().marker_col);
            }
        }
        // ListItems that left this list go back to standalone (no marker).
        let staying: Vec<&gtk::Widget> = desired.iter().collect();
        let mut c = w.first_child();
        while let Some(child) = c {
            c = child.next_sibling();
            if !staying.contains(&&child)
                && let Some(p) = state::<RowParts>(&child)
            {
                st.sizes.remove_widget(&p.borrow().marker_col);
            }
        }
        sync_parented_children(w, &desired);
        w.update_property(&[gtk::accessible::Property::Description(&format!("List, {n} items"))]);
    }
}

impl ComponentFactory for ListFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let w = OpenUiLayout::new(Mode::Flex(Flex { row: false, gap: Some(8.0), ..Flex::default() }));
        w.add_css_class("openui-list");
        let mut st = ListState {
            items: Vec::new(),
            marker: "bullet".into(),
            timeline: false,
            own: Vec::new(),
            children: HashMap::new(),
            sizes: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            handle: ctx.handle().clone(),
        };
        Self::apply(&w, &mut st, node);
        set_state(&w, st);
        w.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match (widget.downcast_ref::<OpenUiLayout>(), state::<ListState>(widget)) {
            (Some(w), Some(st)) => {
                Self::apply(w, &mut st.borrow_mut(), new);
                UpdateOutcome::Updated
            }
            _ => UpdateOutcome::Replace,
        }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(st) = state::<ListState>(widget) else { return };
        let mut s = st.borrow_mut();
        s.children = children.iter().map(|c| (c.key.clone(), c.widget.clone())).collect();
        Self::arrange(widget, &mut s);
    }
}

pub(crate) struct ListItemState {
    title: gtk::Label,
    description: gtk::Label,
    children: OpenUiLayout,
}

/// `ListItem`: a title, optional description and nested content. Inside a `List` its row
/// shows the list's marker (or its own `marker`); on its own it shows just its content.
struct ListItemFactory;

impl ListItemFactory {
    fn apply(row: &gtk::Widget, st: &ListItemState, node: &RenderNode) {
        let title = to_markup(&text_prop(node, "title"));
        set_markup_if_changed(&st.title, &title.text);
        set_selectable(&st.title, title.has_links);
        match node.prop("description").and_then(PropValue::to_display_text).filter(|d| !d.is_empty()) {
            Some(d) => {
                let m = to_markup(&d);
                set_markup_if_changed(&st.description, &m.text);
                set_selectable(&st.description, m.has_links);
                st.description.set_visible(true);
            }
            None => st.description.set_visible(false),
        }
        if let Some(parts) = state::<RowParts>(row) {
            let mut p = parts.borrow_mut();
            p.custom = node.str_prop("marker").filter(|m| !m.is_empty()).map(str::to_string);
            p.refresh();
        }
    }
}

impl ComponentFactory for ListItemFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let body = gtk::Box::new(gtk::Orientation::Vertical, 2);
        body.add_css_class("openui-listitem-body");
        let title = text_label();
        title.add_css_class("openui-listitem-title");
        route_links(&title, ctx.handle());
        body.append(&title);
        let description = text_label();
        description.add_css_class("openui-listitem-description");
        route_links(&description, ctx.handle());
        body.append(&description);
        let children = OpenUiLayout::new(Mode::Flex(Flex { row: false, gap: Some(8.0), ..Flex::default() }));
        children.add_css_class("openui-listitem-children");
        children.set_margin_top(6);
        children.set_visible(false);
        body.append(&children);
        let (row, parts) = RowParts::new(body.upcast_ref());
        row.add_css_class("openui-listitem");
        parts.refresh();
        set_state(&row, parts);
        let st = ListItemState { title, description, children };
        Self::apply(row.upcast_ref(), &st, node);
        set_state(&row, st);
        row.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match state::<ListItemState>(widget) {
            Some(st) => {
                Self::apply(widget, &st.borrow(), new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(st) = state::<ListItemState>(widget) else { return };
        let st = st.borrow();
        let list: Vec<gtk::Widget> = children.iter().map(|c| c.widget.clone()).collect();
        st.children.set_visible(!list.is_empty());
        sync_parented_children(st.children.upcast_ref(), &list);
    }
}
