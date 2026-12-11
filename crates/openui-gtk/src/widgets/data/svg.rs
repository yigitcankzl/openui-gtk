//! `Svg`, `G` and the shapes (`Circle`, `Ellipse`, `Rect`, `Line`, `Path`, `Polyline`,
//! `Polygon`, `SvgText`) drawn natively with Cairo. No SVG document is ever built or parsed:
//! each shape is a validated geometry ([`super::svg_geom`]), so external references, scripts,
//! `foreignObject` and DTDs cannot exist.
//!
//! Every shape node still gets its own widget (the reconciler's contract), a [`DataArea`]
//! holding the shape's item. Inside an `Svg` those widgets stay unparented: the `Svg` draws
//! its items, and a shape's `update` redraws the drawing that owns it, so state that moves a
//! shape never recreates anything. A shape placed outside an `Svg` draws itself on the
//! 0..100 grid at 160 px, like upstream `Standalone`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::cairo;
use gtk::glib;
use gtk::prelude::*;

use super::area::{DataArea, follow_width};
use super::paint::{Palette, set_source};
use super::svg_geom::{self, Affine, Seg, ViewBox};
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, UpdateOutcome};
use crate::widgets::layout_widget::{Flex, Mode, OpenUiLayout};
use crate::widgets::style::sync_parented_children;

/// Most items one drawing draws (shapes in groups count); the rest are skipped.
pub const MAX_ITEMS: usize = 5_000;
/// Deepest group nesting drawn.
pub const MAX_DEPTH: usize = 16;

/// Which shape a factory builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Circle,
    Ellipse,
    Rect,
    Line,
    Path,
    Polyline,
    Polygon,
    Text,
    Group,
}

impl ShapeKind {
    pub const ALL: [(&'static str, ShapeKind); 9] = [
        ("Circle", ShapeKind::Circle),
        ("Ellipse", ShapeKind::Ellipse),
        ("Rect", ShapeKind::Rect),
        ("Line", ShapeKind::Line),
        ("Path", ShapeKind::Path),
        ("Polyline", ShapeKind::Polyline),
        ("Polygon", ShapeKind::Polygon),
        ("SvgText", ShapeKind::Text),
        ("G", ShapeKind::Group),
    ];
}

/// A shape's validated geometry.
#[derive(Clone, Debug, PartialEq)]
pub enum Geometry {
    /// Path segments (circles, rects... are converted at draw time).
    Circle {
        cx: f64,
        cy: f64,
        r: f64,
    },
    Ellipse {
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
    },
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        rx: f64,
    },
    Segments(Vec<Seg>),
    Text {
        text: String,
        x: f64,
        y: f64,
        size: f64,
        anchor: f64,
        weight: i32,
    },
    Group {
        transform: Option<Affine>,
    },
    /// Nothing to draw (missing or invalid data).
    None,
}

/// Paint as upstream `paintAttrs`: raw model colors, resolved against the theme when drawn.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Paint {
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub stroke_width: Option<f64>,
    pub opacity: f64,
    /// Filled shapes default to the text color unless only a stroke is given.
    pub filled: bool,
}

/// One shape, as its widget holds it.
#[derive(Debug)]
pub struct SvgItem {
    pub geometry: RefCell<Geometry>,
    pub paint: RefCell<Paint>,
    /// Child shape widgets (groups only).
    pub children: RefCell<Vec<gtk::Widget>>,
    /// The drawing (or group) this shape is drawn by, when inside one.
    pub owner: RefCell<glib::WeakRef<gtk::Widget>>,
}

fn num(node: &RenderNode, name: &str) -> Option<f64> {
    svg_geom::finite(match node.prop(name) {
        Some(PropValue::Binding { value, .. }) => value.as_f64(),
        Some(v) => v.as_f64(),
        None => None,
    })
}

fn string(node: &RenderNode, name: &str) -> Option<String> {
    node.prop(name)
        .and_then(PropValue::to_display_text)
        .filter(|_| !matches!(node.prop(name), Some(PropValue::Null | PropValue::List(_) | PropValue::Map(_))))
}

/// The geometry and paint of a shape node (pure; see the tests).
pub fn shape_of(kind: ShapeKind, node: &RenderNode) -> (Geometry, Paint) {
    let n0 = |name: &str| num(node, name).unwrap_or(0.0);
    let filled = match kind {
        ShapeKind::Circle | ShapeKind::Ellipse | ShapeKind::Rect | ShapeKind::Polygon => true,
        ShapeKind::Path => node.prop("fill").is_some_and(|v| !matches!(v, PropValue::Null)),
        _ => false,
    };
    let paint = Paint {
        fill: string(node, "fill"),
        stroke: string(node, "stroke"),
        stroke_width: num(node, "strokeWidth"),
        opacity: svg_geom::opacity(num(node, "opacity")),
        filled,
    };
    let required = |names: &[&str]| names.iter().all(|n| num(node, n).is_some());
    let geometry = match kind {
        ShapeKind::Circle if required(&["cx", "cy", "r"]) => {
            Geometry::Circle { cx: n0("cx"), cy: n0("cy"), r: n0("r").max(0.0) }
        }
        ShapeKind::Ellipse if required(&["cx", "cy", "rx", "ry"]) => {
            Geometry::Ellipse { cx: n0("cx"), cy: n0("cy"), rx: n0("rx").max(0.0), ry: n0("ry").max(0.0) }
        }
        ShapeKind::Rect if required(&["width", "height"]) => Geometry::Rect {
            x: n0("x"),
            y: n0("y"),
            w: n0("width").max(0.0),
            h: n0("height").max(0.0),
            rx: n0("rx").max(0.0),
        },
        ShapeKind::Line if required(&["x1", "y1", "x2", "y2"]) => {
            Geometry::Segments(vec![Seg::Move(n0("x1"), n0("y1")), Seg::Line(n0("x2"), n0("y2"))])
        }
        ShapeKind::Path => match string(node, "d").map(|d| svg_geom::parse_path(&d)) {
            Some(Ok(segs)) => Geometry::Segments(segs),
            _ => Geometry::None,
        },
        ShapeKind::Polyline | ShapeKind::Polygon => {
            match string(node, "points").and_then(|p| svg_geom::parse_points(&p)) {
                Some(points) if !points.is_empty() => {
                    let mut segs: Vec<Seg> = points
                        .iter()
                        .enumerate()
                        .map(|(i, &(x, y))| if i == 0 { Seg::Move(x, y) } else { Seg::Line(x, y) })
                        .collect();
                    if kind == ShapeKind::Polygon {
                        segs.push(Seg::Close);
                    }
                    Geometry::Segments(segs)
                }
                _ => Geometry::None,
            }
        }
        ShapeKind::Text => match string(node, "text") {
            Some(text) if required(&["x", "y"]) => Geometry::Text {
                text: text.chars().take(2_000).collect(),
                x: n0("x"),
                y: n0("y"),
                size: num(node, "size").unwrap_or(12.0).clamp(0.0, 10_000.0),
                anchor: match node.str_prop("anchor") {
                    Some("middle") => 0.5,
                    Some("end") => 1.0,
                    _ => 0.0,
                },
                weight: match node.str_prop("weight") {
                    Some("semibold") => 640,
                    Some("medium") => 560,
                    _ => 440,
                },
            },
            _ => Geometry::None,
        },
        ShapeKind::Group => {
            Geometry::Group { transform: string(node, "transform").and_then(|t| svg_geom::parse_transform(&t)) }
        }
        _ => Geometry::None,
    };
    (geometry, paint)
}

/// The fill and stroke a shape draws with (upstream `paintAttrs`), alpha 0 meaning none.
pub fn resolve_paint(p: &Paint, pal: &Palette) -> (Option<gtk::gdk::RGBA>, Option<gtk::gdk::RGBA>, f64) {
    let fill = match &p.fill {
        Some(f) => pal.color(f),
        None if p.filled && p.stroke.is_none() => Some(pal.ink),
        None => None,
    };
    let stroke = match &p.stroke {
        Some(s) => pal.color(s),
        None if p.filled => None,
        None => Some(pal.ink),
    };
    let width = p.stroke_width.unwrap_or(if p.filled { 1.0 } else { 2.0 }).clamp(0.0, 10_000.0);
    (fill.filter(|c| c.alpha() > 0.0), stroke.filter(|c| c.alpha() > 0.0), width)
}

pub(crate) fn append_path(cr: &cairo::Context, segs: &[Seg]) {
    for s in segs {
        match *s {
            Seg::Move(x, y) => cr.move_to(x, y),
            Seg::Line(x, y) => cr.line_to(x, y),
            Seg::Cubic(a, b, c, d, e, f) => cr.curve_to(a, b, c, d, e, f),
            Seg::Close => cr.close_path(),
        }
    }
}

/// Draws a list of shape widgets. `budget` counts items left.
pub fn draw_items(cr: &cairo::Context, pal: &Palette, widgets: &[gtk::Widget], depth: usize, budget: &Cell<usize>) {
    if depth > MAX_DEPTH {
        return;
    }
    for w in widgets {
        if budget.get() == 0 {
            return;
        }
        budget.set(budget.get() - 1);
        if let Some(item) = DataArea::state_of::<SvgItem>(w) {
            draw_item(cr, pal, &item, depth, budget);
        }
    }
}

fn draw_item(cr: &cairo::Context, pal: &Palette, item: &SvgItem, depth: usize, budget: &Cell<usize>) {
    let geometry = item.geometry.borrow();
    let paint = item.paint.borrow();
    let _ = cr.save();
    let grouped = paint.opacity < 1.0;
    if grouped {
        cr.push_group();
    }
    match &*geometry {
        Geometry::Group { transform } => {
            if let Some(t) = transform {
                let [a, b, c, d, e, f] = t.0;
                cr.transform(cairo::Matrix::new(a, b, c, d, e, f));
            }
            let children = item.children.borrow().clone();
            draw_items(cr, pal, &children, depth + 1, budget);
        }
        Geometry::Text { text, x, y, size, anchor, weight } => {
            let (fill, _, _) = resolve_paint(&Paint { filled: true, stroke: None, ..paint.clone() }, pal);
            if let Some(fill) = fill
                && *size > 0.0
            {
                let layout = pangocairo::functions::create_layout(cr);
                let mut fd = gtk::pango::FontDescription::new();
                fd.set_family("Sans");
                fd.set_absolute_size(size * gtk::pango::SCALE as f64);
                fd.set_weight(match weight {
                    640 => gtk::pango::Weight::Semibold,
                    560 => gtk::pango::Weight::Medium,
                    _ => gtk::pango::Weight::Normal,
                });
                layout.set_font_description(Some(&fd));
                layout.set_text(text);
                let (_, logical) = layout.pixel_extents();
                let baseline = layout.baseline() as f64 / gtk::pango::SCALE as f64;
                cr.move_to(x - logical.width() as f64 * anchor, y - baseline);
                set_source(cr, &fill, 1.0);
                pangocairo::functions::show_layout(cr, &layout);
            }
        }
        Geometry::None => {}
        g => {
            cr.new_path();
            match g {
                Geometry::Circle { cx, cy, r } => cr.arc(*cx, *cy, *r, 0.0, std::f64::consts::TAU),
                Geometry::Ellipse { cx, cy, rx, ry } => {
                    if *rx > 0.0 && *ry > 0.0 {
                        let _ = cr.save();
                        cr.translate(*cx, *cy);
                        cr.scale(*rx, *ry);
                        cr.arc(0.0, 0.0, 1.0, 0.0, std::f64::consts::TAU);
                        let _ = cr.restore();
                    }
                }
                Geometry::Rect { x, y, w, h, rx } => {
                    if *rx > 0.0 {
                        super::paint::rounded_rect(cr, *x, *y, *w, *h, *rx);
                    } else {
                        cr.rectangle(*x, *y, *w, *h);
                    }
                }
                Geometry::Segments(segs) => append_path(cr, segs),
                _ => {}
            }
            let (fill, stroke, width) = resolve_paint(&paint, pal);
            cr.set_fill_rule(cairo::FillRule::Winding);
            if let Some(f) = fill {
                set_source(cr, &f, 1.0);
                if stroke.is_some() {
                    let _ = cr.fill_preserve();
                } else {
                    let _ = cr.fill();
                }
            }
            if let Some(s) = stroke
                && width > 0.0
            {
                set_source(cr, &s, 1.0);
                cr.set_line_width(width);
                cr.set_line_cap(cairo::LineCap::Round);
                cr.set_line_join(cairo::LineJoin::Round);
                let _ = cr.stroke();
            }
            cr.new_path();
        }
    }
    if grouped {
        let _ = cr.pop_group_to_source();
        let _ = cr.paint_with_alpha(paint.opacity);
    }
    let _ = cr.restore();
}

/// Redraws the drawing a shape belongs to (walking up groups), or the shape itself.
fn invalidate(widget: &gtk::Widget) {
    widget.queue_draw();
    let owner = DataArea::state_of::<SvgItem>(widget).and_then(|i| i.owner.borrow().upgrade());
    if let Some(o) = owner {
        invalidate(&o);
    }
}

/// Factory of one shape kind (and `G`).
pub struct ShapeFactory(pub ShapeKind);

impl ComponentFactory for ShapeFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let area = DataArea::new(gtk::AccessibleRole::Img);
        area.add_css_class("openui-svg-shape");
        let (geometry, paint) = shape_of(self.0, node);
        let item = Rc::new(SvgItem {
            geometry: RefCell::new(geometry),
            paint: RefCell::new(paint),
            children: RefCell::new(Vec::new()),
            owner: RefCell::new(glib::WeakRef::new()),
        });
        area.set_state(item.clone());
        // Standalone: its own 160 px drawing on the 0..100 grid (upstream `Standalone`).
        area.set_content_width(160);
        area.set_content_height(160);
        area.set_halign(gtk::Align::Start);
        area.update_state(&[gtk::accessible::State::Hidden(true)]);
        let weak = Rc::downgrade(&item);
        area.set_draw_func(move |a, cr, w, h| {
            let Some(item) = weak.upgrade() else { return };
            let pal = Palette::of(a);
            let [ma, mb, mc, md, me, mf] = ViewBox::DEFAULT.fit(w as f64, h as f64).0;
            cr.transform(cairo::Matrix::new(ma, mb, mc, md, me, mf));
            draw_item(cr, &pal, &item, 0, &Cell::new(MAX_ITEMS));
        });
        area.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(item) = DataArea::state_of::<SvgItem>(widget) else { return UpdateOutcome::Replace };
        let (geometry, paint) = shape_of(self.0, new);
        *item.geometry.borrow_mut() = geometry;
        *item.paint.borrow_mut() = paint;
        invalidate(widget);
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(item) = DataArea::state_of::<SvgItem>(widget) else { return };
        let mut list = Vec::new();
        for c in children {
            if let Some(ci) = DataArea::state_of::<SvgItem>(c.widget) {
                *ci.owner.borrow_mut() = widget.downgrade();
                list.push(c.widget.clone());
            }
        }
        *item.children.borrow_mut() = list;
        invalidate(widget);
    }
}

/// How wide a drawing is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SvgLength {
    Px(f64),
    Fraction(f64),
}

/// A `Length` prop: px number, `"240"`, `"240px"` or `"50%"` (other CSS units are ignored).
pub fn parse_length(v: Option<&PropValue>) -> Option<SvgLength> {
    match v? {
        PropValue::Number(n) if n.is_finite() => Some(SvgLength::Px(n.max(0.0))),
        PropValue::String(s) => {
            let s = s.trim();
            if let Some(p) = s.strip_suffix('%') {
                p.parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .map(|n| SvgLength::Fraction((n / 100.0).clamp(0.0, 1.0)))
            } else {
                s.strip_suffix("px")
                    .unwrap_or(s)
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .map(|n| SvgLength::Px(n.max(0.0)))
            }
        }
        _ => None,
    }
}

/// The drawing's state.
#[derive(Debug)]
pub struct SvgRoot {
    pub view_box: Cell<ViewBox>,
    pub width: Cell<Option<SvgLength>>,
    pub height: Cell<Option<SvgLength>>,
    pub children: RefCell<Vec<gtk::Widget>>,
}

impl SvgRoot {
    /// The drawn box (w, h) in px for an allocated width (pure).
    pub fn draw_size(&self, alloc_w: f64) -> (f64, f64) {
        let vb = self.view_box.get();
        let w = match self.width.get() {
            Some(SvgLength::Px(px)) => px.min(alloc_w.max(1.0)),
            Some(SvgLength::Fraction(f)) => alloc_w * f,
            // Fills the column, up to 1.5x the view box (at least 280 px), like upstream.
            None => alloc_w.min((vb.w * 1.5).max(280.0)),
        };
        let h = match self.height.get() {
            Some(SvgLength::Px(px)) => px,
            _ => w * vb.h / vb.w,
        };
        (w.max(0.0), h.max(0.0))
    }
}

/// `Svg(children, viewBox, label?, width?, height?)`.
pub struct SvgFactory;

impl SvgFactory {
    fn area(widget: &gtk::Widget) -> Option<DataArea> {
        widget.first_child().and_downcast::<DataArea>()
    }

    fn apply(area: &DataArea, root: &SvgRoot, node: &RenderNode) {
        root.view_box.set(ViewBox::parse(&string(node, "viewBox").unwrap_or_default()));
        root.width.set(parse_length(node.prop("width")));
        root.height.set(parse_length(node.prop("height")));
        match string(node, "label").map(|l| l.trim().to_string()).filter(|l| !l.is_empty()) {
            Some(label) => {
                area.update_state(&[gtk::accessible::State::Hidden(false)]);
                area.update_property(&[gtk::accessible::Property::Label(&label)]);
                area.set_tooltip_text(None);
            }
            None => area.update_state(&[gtk::accessible::State::Hidden(true)]),
        }
        match root.width.get() {
            Some(SvgLength::Px(px)) => {
                area.set_content_width(px.round() as i32);
                area.set_hexpand(false);
            }
            _ => {
                area.set_content_width(160);
                area.set_hexpand(true);
            }
        }
        if let Some(SvgLength::Px(h)) = root.height.get() {
            area.set_content_height(h.round().max(1.0) as i32);
        }
        area.queue_draw();
    }
}

impl ComponentFactory for SvgFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        // The SDK's layout container: page components given to the drawing go below it.
        let outer = OpenUiLayout::new(Mode::Flex(Flex { gap: Some(8.0), ..Flex::default() }));
        outer.add_css_class("openui-svg");
        let area = DataArea::new(gtk::AccessibleRole::Img);
        let root = Rc::new(SvgRoot {
            view_box: Cell::new(ViewBox::DEFAULT),
            width: Cell::new(None),
            height: Cell::new(None),
            children: RefCell::new(Vec::new()),
        });
        area.set_state(root.clone());
        // A first height until the width is known (a zero-height child would never get one).
        area.set_content_height(150);
        Self::apply(&area, &root, node);
        let weak = Rc::downgrade(&root);
        follow_width(&area, move |w| {
            weak.upgrade().map_or(1, |r| match r.height.get() {
                Some(SvgLength::Px(h)) => h.round() as i32,
                _ => r.draw_size(w as f64).1.ceil() as i32,
            })
        });
        let weak = Rc::downgrade(&root);
        area.set_draw_func(move |a, cr, w, h| {
            let Some(root) = weak.upgrade() else { return };
            let (dw, dh) = root.draw_size(w as f64);
            let dh = dh.min(h as f64);
            cr.rectangle(0.0, 0.0, dw, dh);
            cr.clip();
            let [ma, mb, mc, md, me, mf] = root.view_box.get().fit(dw, dh).0;
            cr.transform(cairo::Matrix::new(ma, mb, mc, md, me, mf));
            let pal = Palette::of(a);
            let children = root.children.borrow().clone();
            draw_items(cr, &pal, &children, 0, &Cell::new(MAX_ITEMS));
        });
        area.set_parent(&outer);
        outer.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(area) = Self::area(widget) else { return UpdateOutcome::Replace };
        let Some(root) = area.state::<SvgRoot>() else { return UpdateOutcome::Replace };
        Self::apply(&area, &root, new);
        let w = area.width();
        if w > 0 && root.height.get().is_none() {
            area.set_content_height(root.draw_size(w as f64).1.ceil().max(1.0) as i32);
        }
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(area) = Self::area(widget) else { return };
        let Some(root) = area.state::<SvgRoot>() else { return };
        let mut drawn = Vec::new();
        let area_w: gtk::Widget = area.clone().upcast();
        // Page components given to a drawing show below it (upstream `Svg.tsx`).
        let mut placed = vec![area_w.clone()];
        for c in children {
            if let Some(item) = DataArea::state_of::<SvgItem>(c.widget) {
                *item.owner.borrow_mut() = area_w.downgrade();
                if c.widget.parent().as_ref() == Some(widget) {
                    c.widget.unparent();
                }
                drawn.push(c.widget.clone());
            } else {
                placed.push(c.widget.clone());
            }
        }
        *root.children.borrow_mut() = drawn;
        sync_parented_children(widget, &placed);
        area.queue_draw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::WidgetKey;
    use indexmap::IndexMap;

    fn node(component: &str, props: &[(&str, PropValue)]) -> RenderNode {
        RenderNode {
            key: WidgetKey::new("@t"),
            component: component.into(),
            statement: None,
            props: props.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<IndexMap<_, _>>(),
            partial: false,
        }
    }

    fn n(v: f64) -> PropValue {
        PropValue::Number(v)
    }

    fn s(v: &str) -> PropValue {
        PropValue::String(v.into())
    }

    #[test]
    fn paint_defaults_follow_upstream_paint_attrs() {
        let pal = Palette::light();
        // Filled shape, nothing set: filled with ink, no stroke.
        let (_, p) = shape_of(ShapeKind::Circle, &node("Circle", &[("cx", n(1.0)), ("cy", n(1.0)), ("r", n(1.0))]));
        assert_eq!(resolve_paint(&p, &pal), (Some(pal.ink), None, 1.0));
        // Filled shape with only a stroke: unfilled.
        let (_, p) = shape_of(ShapeKind::Rect, &node("Rect", &[("stroke", s("chart2"))]));
        assert_eq!(resolve_paint(&p, &pal), (None, Some(pal.chart(1)), 1.0));
        // Line: ink stroke, 2 wide.
        let (_, p) = shape_of(ShapeKind::Line, &node("Line", &[]));
        assert_eq!(resolve_paint(&p, &pal), (None, Some(pal.ink), 2.0));
        // Path: unfilled unless fill is set; with fill and no stroke, no stroke.
        let (_, p) = shape_of(ShapeKind::Path, &node("Path", &[("d", s("M0 0 L1 1"))]));
        assert_eq!(resolve_paint(&p, &pal), (None, Some(pal.ink), 2.0));
        let (_, p) = shape_of(ShapeKind::Path, &node("Path", &[("d", s("M0 0 L1 1")), ("fill", s("danger"))]));
        assert_eq!(resolve_paint(&p, &pal), (pal.token("danger"), None, 1.0));
        // Fill "none" and unsafe colors draw no fill.
        let (_, p) = shape_of(ShapeKind::Circle, &node("Circle", &[("fill", s("none")), ("stroke", s("ink"))]));
        assert_eq!(resolve_paint(&p, &pal).0, None);
        let (_, p) = shape_of(ShapeKind::Circle, &node("Circle", &[("fill", s("url(#evil)"))]));
        assert_eq!(resolve_paint(&p, &pal).0, None);
        // Opacity is clamped.
        let (_, p) = shape_of(ShapeKind::Circle, &node("Circle", &[("opacity", n(3.0))]));
        assert_eq!(p.opacity, 1.0);
        let (_, p) = shape_of(ShapeKind::Circle, &node("Circle", &[("opacity", n(-1.0))]));
        assert_eq!(p.opacity, 0.0);
    }

    #[test]
    fn geometry_validates_inputs() {
        let (g, _) = shape_of(ShapeKind::Circle, &node("Circle", &[("cx", n(5.0)), ("cy", n(6.0)), ("r", n(-3.0))]));
        assert_eq!(g, Geometry::Circle { cx: 5.0, cy: 6.0, r: 0.0 });
        // A required number missing (state not set yet): nothing drawn.
        let (g, _) = shape_of(ShapeKind::Circle, &node("Circle", &[("cx", n(5.0))]));
        assert_eq!(g, Geometry::None);
        let (g, _) = shape_of(ShapeKind::Path, &node("Path", &[("d", s("M0 0 L <script>"))]));
        assert_eq!(g, Geometry::None);
        let (g, _) = shape_of(ShapeKind::Polygon, &node("Polygon", &[("points", s("0,0 10,0 5,8"))]));
        assert!(matches!(g, Geometry::Segments(ref v) if v.len() == 4 && v[3] == Seg::Close));
        let (g, _) = shape_of(ShapeKind::Group, &node("G", &[("transform", s("rotate( 90 80)"))]));
        assert_eq!(g, Geometry::Group { transform: None });
        let (g, _) = shape_of(
            ShapeKind::Text,
            &node(
                "SvgText",
                &[("text", s("Hi")), ("x", n(1.0)), ("y", n(2.0)), ("anchor", s("middle")), ("weight", s("semibold"))],
            ),
        );
        assert_eq!(g, Geometry::Text { text: "Hi".into(), x: 1.0, y: 2.0, size: 12.0, anchor: 0.5, weight: 640 });
        // A bound number reads the state value.
        let bound = PropValue::Binding { target: "$x".into(), value: serde_json::json!(42) };
        let (g, _) = shape_of(ShapeKind::Circle, &node("Circle", &[("cx", bound), ("cy", n(0.0)), ("r", n(1.0))]));
        assert_eq!(g, Geometry::Circle { cx: 42.0, cy: 0.0, r: 1.0 });
    }

    #[test]
    fn lengths_and_draw_size() {
        assert_eq!(parse_length(Some(&n(120.0))), Some(SvgLength::Px(120.0)));
        assert_eq!(parse_length(Some(&s("50%"))), Some(SvgLength::Fraction(0.5)));
        assert_eq!(parse_length(Some(&s("240px"))), Some(SvgLength::Px(240.0)));
        assert_eq!(parse_length(Some(&s("12em"))), None);
        let root = SvgRoot {
            view_box: Cell::new(ViewBox::parse("0 0 240 160")),
            width: Cell::new(None),
            height: Cell::new(None),
            children: RefCell::new(vec![]),
        };
        // Up to 1.5x the view box: 360 px wide, 240 tall.
        assert_eq!(root.draw_size(800.0), (360.0, 240.0));
        assert_eq!(root.draw_size(300.0), (300.0, 200.0));
        root.width.set(Some(SvgLength::Fraction(0.5)));
        assert_eq!(root.draw_size(800.0), (400.0, 400.0 * 160.0 / 240.0));
        root.height.set(Some(SvgLength::Px(50.0)));
        assert_eq!(root.draw_size(800.0).1, 50.0);
    }
}
