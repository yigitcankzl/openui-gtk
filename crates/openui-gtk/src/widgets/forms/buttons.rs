//! `Button`, `IconButton`, `Pressable` (all `gtk::Button`, so Enter/Space/click activate them
//! exactly once through `clicked`) and `Form`.
//!
//! Every action control is insensitive while the program streams (upstream disables them with
//! `useIsStreaming`); the session also refuses activations then, so no action runs on a
//! partial program.

use gtk::prelude::*;

use super::css;
use crate::bindings::STREAMING_PROP;
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, UpdateOutcome, sync_box_children};
use crate::widgets::data::icon;

fn streaming(node: &RenderNode) -> bool {
    node.bool_prop(STREAMING_PROP).unwrap_or(false)
}

fn enum_prop<'a>(node: &'a RenderNode, name: &str, allowed: &[&'a str], default: &'a str) -> &'a str {
    match node.str_prop(name) {
        Some(v) if allowed.contains(&v) => v,
        _ => default,
    }
}

/// A button's content: an optional icon and a label (`Box[Image, Label]`).
fn content(button: &gtk::Button) -> (gtk::Image, gtk::Label) {
    if let Some(b) = button.child().and_downcast::<gtk::Box>()
        && let Some(img) = b.first_child().and_downcast::<gtk::Image>()
        && let Some(label) = img.next_sibling().and_downcast::<gtk::Label>()
    {
        return (img, label);
    }
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    b.set_halign(gtk::Align::Center);
    // Decorative: the button's label names it (M5 AT-SPI check).
    let img: gtk::Image = crate::widgets::decorative();
    img.set_visible(false);
    let label = gtk::Label::new(None);
    label.set_use_markup(false);
    label.set_use_underline(false);
    b.append(&img);
    b.append(&label);
    button.set_child(Some(&b));
    (img, label)
}

fn set_icon(img: &gtk::Image, lucide: Option<&str>) {
    let shown = icon::set_image_if_known(img, lucide);
    img.set_visible(shown);
}

/// `Button(label, action?, variant?, color?, size?, icon?, disabled?, block?)`.
pub(super) struct ButtonFactory;

impl ButtonFactory {
    fn apply(b: &gtk::Button, node: &RenderNode) {
        let text = node.prop("label").and_then(PropValue::to_display_text).unwrap_or_default();
        let (img, label) = content(b);
        if label.text() != text {
            label.set_text(&text);
        }
        set_icon(&img, node.str_prop("icon"));
        let variant = enum_prop(node, "variant", &["solid", "outline", "soft", "ghost"], "solid");
        let color = enum_prop(node, "color", &["primary", "danger", "success"], "primary");
        let size = enum_prop(node, "size", &["sm", "md", "lg"], "md");
        css::set_class_family(b, "openui-btn-", Some(variant));
        css::set_class_family(b, "openui-color-", Some(color));
        css::set_class_family(b, "openui-size-", Some(size));
        // Native Adwaita looks: solid primary is the suggested action, solid danger the
        // destructive one, ghost a flat button.
        css::toggle_class(b, "suggested-action", variant == "solid" && color == "primary");
        css::toggle_class(b, "destructive-action", variant == "solid" && color == "danger");
        css::toggle_class(b, "flat", variant == "ghost");
        let block = node.bool_prop("block").unwrap_or(false);
        b.set_hexpand(block);
        b.set_halign(if block { gtk::Align::Fill } else { gtk::Align::Start });
        b.set_sensitive(!node.bool_prop("disabled").unwrap_or(false) && !streaming(node));
        b.update_property(&[gtk::accessible::Property::Label(&text)]);
    }
}

impl ComponentFactory for ButtonFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        css::ensure();
        let b = gtk::Button::new();
        b.add_css_class("openui-button");
        Self::apply(&b, node);
        let handle = ctx.handle().clone();
        b.connect_clicked(move |_| handle.activate("action"));
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Button>() {
            Some(b) => {
                Self::apply(b, new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }
}

/// `IconButton(icon, action?, label?, variant?)`: a round icon button; `label` is its
/// accessible name and tooltip. Without an action it does nothing (upstream).
pub(super) struct IconButtonFactory;

impl IconButtonFactory {
    fn spoken(node: &RenderNode) -> String {
        node.prop("label")
            .and_then(PropValue::to_display_text)
            .filter(|s| !s.is_empty())
            .or_else(|| node.str_prop("icon").map(str::to_string))
            .unwrap_or_default()
    }

    fn apply(b: &gtk::Button, node: &RenderNode) {
        let icon = node.str_prop("icon").unwrap_or("");
        match icon::resolve(icon) {
            Some(_) => {
                let img = b.child().and_downcast::<gtk::Image>().unwrap_or_else(|| {
                    // Decorative: the IconButton's accessible label names it.
                    let img: gtk::Image = crate::widgets::decorative();
                    b.set_child(Some(&img));
                    img
                });
                icon::set_image(&img, Some(icon));
            }
            // An unknown icon shows its spoken name instead of a blank circle.
            None => {
                let text = Self::spoken(node);
                if b.label().as_deref() != Some(text.as_str()) {
                    b.set_label(&text);
                }
            }
        }
        let variant = enum_prop(node, "variant", &["outline", "ghost", "solid"], "outline");
        css::set_class_family(b, "openui-btn-", Some(variant));
        css::toggle_class(b, "suggested-action", variant == "solid");
        css::toggle_class(b, "flat", variant == "ghost");
        let label = node.prop("label").and_then(PropValue::to_display_text).filter(|s| !s.is_empty());
        b.set_tooltip_text(label.as_deref());
        b.update_property(&[gtk::accessible::Property::Label(&Self::spoken(node))]);
        b.set_sensitive(!streaming(node));
    }
}

impl ComponentFactory for IconButtonFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        css::ensure();
        let b = gtk::Button::new();
        b.add_css_class("circular");
        b.add_css_class("openui-icon-button");
        b.set_halign(gtk::Align::Start);
        b.set_valign(gtk::Align::Center);
        Self::apply(&b, node);
        let handle = ctx.handle().clone();
        let weak = b.downgrade();
        b.connect_clicked(move |_| {
            let label = weak.upgrade().and_then(|b| b.tooltip_text()).map(|s| s.to_string());
            let message = handle.node(Self::spoken).or(label).unwrap_or_default();
            handle.activate_with("action", Some(&message), false);
        });
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        // Switching between an icon and a text fallback rebuilds the button's child.
        let known = |n: &RenderNode| icon::resolve(n.str_prop("icon").unwrap_or("")).is_some();
        match widget.downcast_ref::<gtk::Button>() {
            Some(b) if known(old) == known(new) => {
                Self::apply(b, new);
                UpdateOutcome::Updated
            }
            _ => UpdateOutcome::Replace,
        }
    }
}

/// Collapsed visible text of a widget subtree, at most 120 characters (upstream `textOf`).
pub(super) fn text_of(w: &gtk::Widget) -> String {
    fn walk(w: &gtk::Widget, out: &mut Vec<String>) {
        if !w.is_visible() {
            return;
        }
        if let Some(l) = w.downcast_ref::<gtk::Label>() {
            out.push(l.text().to_string());
            return;
        }
        let mut c = w.first_child();
        while let Some(child) = c {
            walk(&child, out);
            c = child.next_sibling();
        }
    }
    let mut parts = Vec::new();
    walk(w, &mut parts);
    let joined = parts.join(" ");
    joined.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect()
}

/// Spacing tokens count 4 px steps (Intelligent UI layout notes).
fn padding_px(node: &RenderNode) -> i32 {
    node.f64_prop("padding").filter(|p| p.is_finite()).map_or(3.0, |p| p.clamp(0.0, 16.0)) as i32 * 4
}

fn radius_token(node: &RenderNode) -> Option<&'static str> {
    match node.prop("radius") {
        Some(PropValue::String(s)) => match s.as_str() {
            "sm" => Some("sm"),
            "md" => Some("md"),
            "lg" => Some("lg"),
            "xl" => Some("xl"),
            "full" => Some("full"),
            _ => None,
        },
        Some(PropValue::Number(n)) if n.is_finite() => Some(match *n {
            n if n <= 5.0 => "sm",
            n if n <= 10.0 => "md",
            n if n <= 14.0 => "lg",
            n if n <= 24.0 => "xl",
            _ => "full",
        }),
        _ => None,
    }
}

fn background_token(node: &RenderNode) -> Option<&'static str> {
    // Only the library's color tokens; free CSS colors from the model are not applied.
    ["info", "success", "warning", "danger", "surface", "muted", "purple", "pink"]
        .into_iter()
        .find(|t| node.str_prop("background") == Some(*t))
}

/// `Pressable(children, action?, selected?, padding?, background?, radius?)`: a
/// `gtk::Button` whose child is a box of the node's children. Its message is the text it
/// shows. Without an action it does nothing (upstream).
pub(super) struct PressableFactory;

impl PressableFactory {
    fn inner(b: &gtk::Widget) -> Option<gtk::Box> {
        b.downcast_ref::<gtk::Button>()?.child().and_downcast::<gtk::Box>()
    }

    fn apply(b: &gtk::Button, node: &RenderNode) {
        let Some(inner) = b.child().and_downcast::<gtk::Box>() else { return };
        let pad = padding_px(node);
        inner.set_margin_top(pad);
        inner.set_margin_bottom(pad);
        inner.set_margin_start(pad);
        inner.set_margin_end(pad);
        css::set_class_family(b, "openui-radius-", radius_token(node));
        css::set_class_family(b, "openui-bg-", background_token(node));
        let selected = node.bool_prop("selected");
        css::toggle_class(b, "openui-selected", selected == Some(true));
        match selected {
            Some(s) => b.update_state(&[gtk::accessible::State::Pressed(if s {
                gtk::AccessibleTristate::True
            } else {
                gtk::AccessibleTristate::False
            })]),
            None => b.reset_state(gtk::AccessibleState::Pressed),
        }
        b.set_sensitive(!streaming(node));
    }
}

impl ComponentFactory for PressableFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        css::ensure();
        let b = gtk::Button::new();
        b.add_css_class("openui-pressable");
        let inner = gtk::Box::new(gtk::Orientation::Vertical, 6);
        b.set_child(Some(&inner));
        Self::apply(&b, node);
        let handle = ctx.handle().clone();
        b.connect_clicked(move |b| {
            let message = text_of(b.upcast_ref());
            handle.activate_with("action", Some(&message), false);
        });
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::Button>() {
            Some(b) if Self::inner(widget).is_some() => {
                Self::apply(b, new);
                UpdateOutcome::Updated
            }
            _ => UpdateOutcome::Replace,
        }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        if let Some(inner) = Self::inner(widget) {
            sync_box_children(&inner, children);
        }
    }
}

/// `Form(children)`: a vertical box with the `form` accessible role. Its name (its `name`
/// prop, else statement) groups the fields inside (see `bindings`).
pub(super) struct FormFactory;

impl ComponentFactory for FormFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        css::ensure();
        let b = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(14)
            .accessible_role(gtk::AccessibleRole::Form)
            .build();
        b.add_css_class("openui-form");
        b.update_property(&[gtk::accessible::Property::Label(&crate::bindings::form_name(node))]);
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        widget.update_property(&[gtk::accessible::Property::Label(&crate::bindings::form_name(new))]);
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        if let Some(b) = widget.downcast_ref::<gtk::Box>() {
            sync_box_children(b, children);
        }
    }
}
