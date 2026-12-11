//! `Math(tex, inline?)`: TeX typeset natively. [`super::math_tex`] parses and lays out the
//! formula with Pango glyph metrics; this widget paints the result with Cairo and Pango. No
//! WebView, no KaTeX: a native subset (see `docs/COVERAGE.md`). Commands outside it are drawn
//! as red TeX source and named in the tooltip; input too long or too deep for the layout is
//! shown as plain source text.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::cairo;
use gtk::pango;
use gtk::prelude::*;

use super::area::{DataArea, DataBox};
use super::math_tex::{self, Draw, Font, Layout, MBox, Measure, Parsed, Style};
use super::paint::{Palette, set_source};
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};

/// Glyph metrics from Pango.
pub struct PangoMeasure {
    ctx: pango::Context,
}

fn font_desc(size: f64, font: Font) -> pango::FontDescription {
    let mut fd = pango::FontDescription::new();
    fd.set_family(match font {
        Font::Sans => "Sans",
        Font::Mono => "Monospace",
        _ => "Serif",
    });
    if font == Font::Italic {
        fd.set_style(pango::Style::Italic);
    }
    if font == Font::Bold {
        fd.set_weight(pango::Weight::Bold);
    }
    fd.set_absolute_size(size * pango::SCALE as f64);
    fd
}

fn text_layout(ctx: &pango::Context, text: &str, size: f64, font: Font) -> pango::Layout {
    let l = pango::Layout::new(ctx);
    l.set_font_description(Some(&font_desc(size, font)));
    l.set_text(text);
    l
}

impl Measure for PangoMeasure {
    fn measure(&self, text: &str, size: f64, font: Font) -> (f64, f64, f64) {
        let l = text_layout(&self.ctx, text, size, font);
        let (ink, logical) = l.extents();
        let s = pango::SCALE as f64;
        let baseline = l.baseline() as f64 / s;
        let (iy, ih) = (ink.y() as f64 / s, ink.height() as f64 / s);
        let asc = if ih > 0.0 { (baseline - iy).max(0.0) } else { 0.0 };
        let desc = if ih > 0.0 { (iy + ih - baseline).max(0.0) } else { 0.0 };
        (logical.width() as f64 / s, asc, desc)
    }
}

/// The formula, laid out.
pub struct MathState {
    pub tex: RefCell<String>,
    pub inline: std::cell::Cell<bool>,
    pub parsed: RefCell<Parsed>,
    pub laid: RefCell<MBox>,
}

const PAD: f64 = 2.0;

fn base_size(widget: &impl IsA<gtk::Widget>) -> f64 {
    let ctx = widget.as_ref().pango_context();
    let fd = ctx.font_description().unwrap_or_default();
    let size = fd.size() as f64 / pango::SCALE as f64;
    let px = if fd.is_size_absolute() { size } else { size * 96.0 / 72.0 };
    (if px > 0.0 { px } else { 14.0 }) * 1.21
}

fn relayout(area: &DataArea, st: &MathState) {
    let parsed = st.parsed.borrow();
    let size = base_size(area);
    let m = PangoMeasure { ctx: area.pango_context() };
    let laid = if parsed.fallback {
        // Plain source text in the monospace font.
        let (w, asc, desc) = m.measure(&st.tex.borrow(), size * 0.8, Font::Mono);
        MBox {
            w,
            asc,
            desc,
            draws: vec![Draw::Error { x: 0.0, y: 0.0, text: st.tex.borrow().clone(), size: size * 0.8 }],
            ..MBox::default()
        }
    } else {
        let style = if st.inline.get() { Style::Text } else { Style::Display };
        Layout { m: &m, size }.layout(&parsed.nodes, style)
    };
    let vpad = if st.inline.get() { PAD } else { 8.0 };
    area.set_content_width((laid.w + 2.0 * PAD).ceil().max(1.0) as i32);
    area.set_content_height((laid.asc + laid.desc + 2.0 * vpad).ceil().max(1.0) as i32);
    drop(parsed);
    *st.laid.borrow_mut() = laid;
    area.queue_draw();
}

fn paint(area: &DataArea, cr: &cairo::Context, w: f64, h: f64, st: &MathState) {
    let pal = Palette::of(area);
    let laid = st.laid.borrow();
    let x0 = if st.inline.get() { PAD } else { ((w - laid.w) / 2.0).max(PAD) };
    let content_h = laid.asc + laid.desc;
    let y0 = (h - content_h) / 2.0 + laid.asc;
    let ctx = pangocairo::functions::create_context(cr);
    let color = |c: &Option<String>| c.as_deref().and_then(|c| pal.color(c)).unwrap_or(pal.ink);
    for d in &laid.draws {
        match d {
            Draw::Text { x, y, text, size, font, color: c } => {
                let l = text_layout(&ctx, text, *size, *font);
                let baseline = l.baseline() as f64 / pango::SCALE as f64;
                set_source(cr, &color(c), 1.0);
                cr.move_to(x0 + x, y0 + y - baseline);
                pangocairo::functions::show_layout(cr, &l);
            }
            Draw::Rect { x, y, w, h, color: c } => {
                set_source(cr, &color(c), 1.0);
                cr.rectangle(x0 + x, y0 + y, *w, *h);
                let _ = cr.fill();
            }
            Draw::Stroke { points, width, curve, color: c } => {
                if points.is_empty() {
                    continue;
                }
                set_source(cr, &color(c), 1.0);
                cr.set_line_width(*width);
                cr.set_line_cap(cairo::LineCap::Round);
                cr.set_line_join(cairo::LineJoin::Round);
                cr.new_path();
                cr.move_to(x0 + points[0].0, y0 + points[0].1);
                if *curve {
                    for c in points[1..].chunks(3) {
                        if let [a, b, e] = c {
                            cr.curve_to(x0 + a.0, y0 + a.1, x0 + b.0, y0 + b.1, x0 + e.0, y0 + e.1);
                        }
                    }
                } else {
                    for p in &points[1..] {
                        cr.line_to(x0 + p.0, y0 + p.1);
                    }
                }
                let _ = cr.stroke();
            }
            Draw::Error { x, y, text, size } => {
                let l = text_layout(&ctx, text, *size, Font::Mono);
                let baseline = l.baseline() as f64 / pango::SCALE as f64;
                set_source(cr, &pal.token("danger").unwrap_or(pal.ink), 1.0);
                cr.move_to(x0 + x, y0 + y - baseline);
                pangocairo::functions::show_layout(cr, &l);
            }
        }
    }
}

fn apply(area: &DataArea, st: &MathState, node: &RenderNode) {
    let tex = node.prop("tex").and_then(PropValue::to_display_text).unwrap_or_default();
    let inline = node.bool_prop("inline").unwrap_or(false);
    st.inline.set(inline);
    if *st.tex.borrow() != tex || st.laid.borrow().draws.is_empty() {
        *st.parsed.borrow_mut() = math_tex::parse(&tex);
        *st.tex.borrow_mut() = tex.clone();
    }
    area.set_hexpand(!inline);
    area.set_halign(if inline { gtk::Align::Start } else { gtk::Align::Fill });
    area.update_property(&[gtk::accessible::Property::Label(&math_tex::spoken(&tex))]);
    let unsupported = st.parsed.borrow().unsupported.clone();
    let tip = if st.parsed.borrow().fallback {
        Some("Formula too large to typeset; shown as TeX source".to_string())
    } else if unsupported.is_empty() {
        None
    } else {
        Some(format!("Not typeset natively: {}", unsupported.join(", ")))
    };
    area.set_tooltip_text(tip.as_deref());
    relayout(area, st);
}

/// `Math` factory.
pub struct MathFactory;

impl ComponentFactory for MathFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let outer = DataBox::new(gtk::Orientation::Horizontal, 0, gtk::AccessibleRole::Group);
        outer.add_css_class("openui-math");
        let area = DataArea::new(gtk::AccessibleRole::Img);
        let st = Rc::new(MathState {
            tex: RefCell::new(String::new()),
            inline: std::cell::Cell::new(false),
            parsed: RefCell::new(math_tex::parse("")),
            laid: RefCell::new(MBox::default()),
        });
        area.set_state(st.clone());
        let weak = Rc::downgrade(&st);
        area.set_draw_func(move |a, cr, w, h| {
            if let (Some(st), Some(a)) = (weak.upgrade(), a.downcast_ref::<DataArea>()) {
                paint(a, cr, w as f64, h as f64, &st);
            }
        });
        // Fonts or scale changed: lay out again.
        let weak = Rc::downgrade(&st);
        area.connect_realize(move |a| {
            if let (Some(st), Some(a)) = (weak.upgrade(), a.downcast_ref::<DataArea>()) {
                relayout(a, &st);
            }
        });
        apply(&area, &st, node);
        outer.append(&area);
        outer.set_hexpand(!st.inline.get());
        outer.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(area) = widget.first_child().and_downcast::<DataArea>() else { return UpdateOutcome::Replace };
        let Some(st) = area.state::<MathState>() else { return UpdateOutcome::Replace };
        apply(&area, &st, new);
        widget.set_hexpand(!st.inline.get());
        UpdateOutcome::Updated
    }
}

/// Test hook: (unsupported commands, fallback, laid-out width, height).
pub fn info(widget: &gtk::Widget) -> Option<(Vec<String>, bool, f64, f64)> {
    let area = widget.first_child().and_downcast::<DataArea>()?;
    let st = area.state::<MathState>()?;
    let p = st.parsed.borrow();
    let l = st.laid.borrow();
    Some((p.unsupported.clone(), p.fallback, l.w, l.asc + l.desc))
}
