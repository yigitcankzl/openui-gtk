//! The pending-reference placeholder (`ViewOptions::with_placeholders`): while a reply streams,
//! a statement a list already names but that has not arrived yet shows a rounded skeleton block
//! with a shimmer band (still when the desktop turns animations off). Its height is a guess from
//! the statement's name (`chart` → a chart, `title` → a heading line, ...), so the page does not
//! jump much when the real component replaces it in place: the placeholder's key is the
//! statement's key, so the new widget lands in the same slot.

use gtk::prelude::*;

use crate::node::RenderNode;
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};
use crate::widgets::data::image::shimmer_center;
use crate::widgets::data::paint::{Palette, rounded_rect};

/// The placeholder height for a statement name (px).
pub(crate) fn guess_height(name: &str) -> i32 {
    let n = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["chart", "graph", "plot", "trend", "pie", "donut"]) {
        240
    } else if has(&["table", "tbl", "grid", "list", "rows", "board"]) {
        160
    } else if has(&["image", "img", "photo", "picture", "gallery", "hero"]) {
        180
    } else if has(&["form", "fields"]) {
        200
    } else if has(&["card", "panel", "section", "block", "kpi", "stat", "metric", "tabs", "accordion"]) {
        110
    } else if has(&["title", "header", "heading", "label", "caption", "subtitle", "tag", "badge"]) {
        28
    } else if has(&["btn", "button", "action", "input", "field", "select", "toggle"]) {
        40
    } else {
        64
    }
}

pub(crate) struct PendingFactory;

impl ComponentFactory for PendingFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let name = node.str_prop("name").unwrap_or_default().to_string();
        let area: gtk::DrawingArea =
            gtk::glib::Object::builder().property("accessible-role", gtk::AccessibleRole::Generic).build();
        area.add_css_class("openui-pending");
        area.set_content_height(guess_height(&name));
        area.set_hexpand(true);
        area.update_property(&[gtk::accessible::Property::Label(&format!("Loading {name}"))]);
        area.set_tooltip_text(Some(&format!("{name}: still streaming")));
        area.set_draw_func(|a, cr, w, h| {
            let pal = Palette::of(a);
            let (w, h) = (w as f64, h as f64);
            rounded_rect(cr, 0.0, 0.0, w, h, 12.0_f64.min(h / 2.0));
            crate::widgets::data::paint::set_source(cr, &pal.ink, 0.06);
            let _ = cr.fill_preserve();
            let animated = a.settings().is_gtk_enable_animations();
            let frame = a.frame_clock().map(|c| c.frame_time()).filter(|_| animated);
            let center = shimmer_center(frame) * w;
            let band = (w * 0.35).max(80.0);
            let g = gtk::cairo::LinearGradient::new(center - band, 0.0, center + band, 0.0);
            let c = pal.ink;
            let (r, gg, b) = (c.red() as f64, c.green() as f64, c.blue() as f64);
            g.add_color_stop_rgba(0.0, r, gg, b, 0.0);
            g.add_color_stop_rgba(0.5, r, gg, b, 0.07);
            g.add_color_stop_rgba(1.0, r, gg, b, 0.0);
            let _ = cr.set_source(&g);
            let _ = cr.fill();
        });
        area.add_tick_callback(|a, _| {
            if a.settings().is_gtk_enable_animations() {
                a.queue_draw();
            }
            gtk::glib::ControlFlow::Continue
        });
        area.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<gtk::DrawingArea>() {
            Some(a) => {
                a.set_content_height(guess_height(new.str_prop("name").unwrap_or_default()));
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn heights_follow_the_name() {
        assert_eq!(super::guess_height("revenueChart"), 240);
        assert_eq!(super::guess_height("title"), 28);
        assert_eq!(super::guess_height("tbl"), 160);
        assert_eq!(super::guess_height("x"), 64);
    }
}
