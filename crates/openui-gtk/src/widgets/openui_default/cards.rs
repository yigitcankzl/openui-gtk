//! The card blocks of the default library: `SnippetCardBlock`, `OverviewCardBlock`,
//! `ContextCardBlock`, `CompositeCardBlock`, `VisualCardBlock` and their items. A block lays its
//! items out in a responsive grid (columns drop as the width shrinks) or a horizontal scrolling
//! row (`layout: "carousel"`). When the block has an `action`, every item is clickable (mouse,
//! Enter or Space): normalization gave each item the block's plan with the item's context
//! appended to its `@ToAssistant` steps (upstream `withItemContext`).

use std::rc::Rc;

use gtk::prelude::*;

use super::{ITEM_ACTION, text};
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome, sync_box_children};
use crate::widgets::layout_widget::{Mode, OpenUiLayout};
use crate::widgets::style::{set_state, state, sync_parented_children, toggle_class};

pub(super) fn register(r: &mut Registry) {
    for name in ["SnippetCardBlock", "OverviewCardBlock", "ContextCardBlock", "CompositeCardBlock", "VisualCardBlock"] {
        r.insert(name, Rc::new(BlockFactory));
    }
    r.insert("SnippetCardItem", Rc::new(ItemFactory { kind: Item::Snippet }));
    r.insert("OverviewCardItem", Rc::new(ItemFactory { kind: Item::Overview }));
    r.insert("ContextCardItem", Rc::new(ItemFactory { kind: Item::Context }));
    r.insert("CompositeCardItem", Rc::new(ItemFactory { kind: Item::Composite }));
    r.insert("VisualCardItem", Rc::new(ItemFactory { kind: Item::Visual }));
}

fn gap(node: &RenderNode) -> f64 {
    match node.prop("gap") {
        Some(PropValue::Number(n)) if n.is_finite() => n.clamp(0.0, 64.0),
        Some(PropValue::String(s)) => {
            super::layout::gap_px(Some(s)).or_else(|| s.trim_end_matches("px").parse().ok()).unwrap_or(12.0)
        }
        _ => 12.0,
    }
}

/// A card block: a grid, or a horizontal scrolling row.
struct BlockFactory;

struct BlockParts {
    carousel: bool,
    /// Where the items go: the layout itself (grid) or the row inside the scroller.
    target: gtk::Widget,
}

impl BlockFactory {
    fn grid_mode(node: &RenderNode) -> Mode {
        let min = if node.component == "SnippetCardBlock" { 200.0 } else { 220.0 };
        Mode::Grid { columns: 3, min_child: Some(min), gap: gap(node) }
    }
}

impl ComponentFactory for BlockFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let carousel = node.str_prop("layout") == Some("carousel");
        if carousel {
            let scroll = gtk::ScrolledWindow::new();
            scroll.set_vscrollbar_policy(gtk::PolicyType::Never);
            scroll.set_propagate_natural_height(true);
            scroll.add_css_class("openui-d-cardblock");
            scroll.add_css_class("openui-d-cardblock-carousel");
            let row = gtk::Box::new(gtk::Orientation::Horizontal, gap(node) as i32);
            scroll.set_child(Some(&row));
            set_state(&scroll, BlockParts { carousel, target: row.upcast() });
            scroll.upcast()
        } else {
            let w = OpenUiLayout::new(Self::grid_mode(node));
            w.add_css_class("openui-d-cardblock");
            set_state(&w, BlockParts { carousel, target: w.clone().upcast() });
            w.upcast()
        }
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        if old.str_prop("layout") != new.str_prop("layout") {
            return UpdateOutcome::Replace;
        }
        if let Some(l) = widget.downcast_ref::<OpenUiLayout>() {
            l.set_mode(Self::grid_mode(new));
        }
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(p) = state::<BlockParts>(widget) else { return };
        let p = p.borrow();
        if p.carousel {
            if let Some(row) = p.target.downcast_ref::<gtk::Box>() {
                sync_box_children(row, children);
                for c in children {
                    c.widget.set_size_request(260, -1);
                }
            }
        } else {
            sync_parented_children(&p.target, &children.iter().map(|c| c.widget.clone()).collect::<Vec<_>>());
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Snippet,
    Overview,
    Context,
    Composite,
    Visual,
}

struct ItemParts {
    /// Slot boxes by prop name.
    slots: Vec<(&'static str, gtk::Box)>,
    title: gtk::Label,
    body: gtk::Label,
}

fn slot_box(o: gtk::Orientation, spacing: i32, class: &str) -> gtk::Box {
    let b = gtk::Box::new(o, spacing);
    b.add_css_class(class);
    b
}

struct ItemFactory {
    kind: Item,
}

impl ItemFactory {
    fn texts(&self, p: &ItemParts, node: &RenderNode) {
        // ContextCardItem: a string title (a Tag title is a child) and a body; others have none.
        let title = match node.prop("title") {
            Some(PropValue::Node(_)) => None,
            _ => text(node, "title"),
        };
        p.title.set_text(title.as_deref().unwrap_or(""));
        p.title.set_visible(title.is_some());
        let body = if self.kind == Item::Context { text(node, "body") } else { None };
        p.body.set_text(body.as_deref().unwrap_or(""));
        p.body.set_visible(body.is_some());
    }

    fn clickable(card: &gtk::Widget, node: &RenderNode) {
        toggle_class(card, "openui-d-clickable", node.prop(ITEM_ACTION).is_some());
        card.set_focusable(node.prop(ITEM_ACTION).is_some());
    }
}

impl ComponentFactory for ItemFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let v = gtk::Orientation::Vertical;
        let h = gtk::Orientation::Horizontal;
        let card = gtk::Box::new(v, 10);
        card.add_css_class("openui-d-carditem");
        let title = super::content::label("openui-d-carditem-title");
        let body = super::content::label("openui-d-carditem-body");
        let mut slots: Vec<(&'static str, gtk::Box)> = Vec::new();
        match self.kind {
            Item::Snippet => {
                card.add_css_class("openui-d-snippet");
                let row = gtk::Box::new(h, 12);
                let lhs = slot_box(v, 0, "openui-d-slot");
                lhs.set_hexpand(true);
                let rhs = slot_box(v, 0, "openui-d-slot");
                rhs.set_halign(gtk::Align::End);
                rhs.set_valign(gtk::Align::Center);
                row.append(&lhs);
                row.append(&rhs);
                card.append(&row);
                slots.push(("lhs", lhs));
                slots.push(("rhs", rhs));
            }
            Item::Overview => {
                card.add_css_class("openui-d-overview");
                let top = slot_box(v, 0, "openui-d-slot");
                let bottom = slot_box(v, 0, "openui-d-slot");
                card.append(&top);
                card.append(&bottom);
                slots.push(("top", top));
                slots.push(("bottom", bottom));
            }
            Item::Context => {
                card.add_css_class("openui-d-context");
                toggle_class(&card, "openui-d-context-gray", node.str_prop("bgColor") == Some("gray"));
                let bg = slot_box(v, 0, "openui-d-slot");
                let tag = slot_box(v, 0, "openui-d-slot");
                tag.set_halign(gtk::Align::Start);
                card.append(&bg);
                card.append(&tag);
                card.append(&title);
                card.append(&body);
                slots.push(("background", bg));
                slots.push(("title", tag));
            }
            Item::Composite => {
                card.add_css_class("openui-d-composite");
                let header = slot_box(v, 0, "openui-d-slot");
                let bodies = slot_box(v, 8, "openui-d-slot");
                let footer = slot_box(h, 12, "openui-d-carditem-footer");
                card.append(&header);
                card.append(&bodies);
                card.append(&footer);
                slots.push(("header", header));
                slots.push(("body", bodies));
                slots.push(("footer", footer));
            }
            Item::Visual => {
                card.add_css_class("openui-d-visual");
                let overlay = gtk::Overlay::new();
                let bg = slot_box(v, 0, "openui-d-visual-bg");
                bg.set_size_request(-1, 150);
                overlay.set_child(Some(&bg));
                let front = gtk::Box::new(v, 6);
                front.add_css_class("openui-d-visual-front");
                front.set_valign(gtk::Align::End);
                let tag = slot_box(v, 0, "openui-d-slot");
                tag.set_halign(gtk::Align::Start);
                let bodies = slot_box(v, 0, "openui-d-slot");
                front.append(&tag);
                front.append(&bodies);
                overlay.add_overlay(&front);
                card.append(&overlay);
                slots.push(("background", bg));
                slots.push(("tag", tag));
                slots.push(("body", bodies));
            }
        }
        let p = ItemParts { slots, title, body };
        self.texts(&p, node);
        set_state(&card, p);
        Self::clickable(card.upcast_ref(), node);
        let handle = ctx.handle().clone();
        let click = gtk::GestureClick::new();
        let h2 = handle.clone();
        click.connect_released(move |g, _, _, _| {
            if h2.node(|n| n.prop(ITEM_ACTION).is_some()) != Some(true) {
                return;
            }
            g.set_state(gtk::EventSequenceState::Claimed);
            h2.activate_with(ITEM_ACTION, None, false);
        });
        card.add_controller(click);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, _| {
            use gtk::gdk::Key;
            if matches!(key, Key::Return | Key::KP_Enter | Key::space)
                && handle.node(|n| n.prop(ITEM_ACTION).is_some()) == Some(true)
            {
                handle.activate_with(ITEM_ACTION, None, false);
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        card.add_controller(keys);
        card.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(p) = state::<ItemParts>(widget) else { return UpdateOutcome::Replace };
        self.texts(&p.borrow(), new);
        Self::clickable(widget, new);
        toggle_class(widget, "openui-d-context-gray", new.str_prop("bgColor") == Some("gray"));
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(p) = state::<ItemParts>(widget) else { return };
        let p = p.borrow();
        for (slot, b) in &p.slots {
            let mine: Vec<MountedChild<'_>> = children.iter().filter(|c| c.slot == *slot).copied().collect();
            sync_box_children(b, &mine);
            b.set_visible(!mine.is_empty() || *slot == "background" && self.kind == Item::Visual);
            if *slot == "footer" {
                // Price on the left, the button on the right.
                for (i, c) in mine.iter().enumerate() {
                    c.widget.set_hexpand(i == 0);
                    c.widget.set_halign(if i == 0 { gtk::Align::Start } else { gtk::Align::End });
                    c.widget.set_valign(gtk::Align::Center);
                }
            }
        }
    }
}
