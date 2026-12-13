//! Charts of the default library. `BarChart`, `LineChart`, `AreaChart`, `PieChart` and
//! `ScatterChart` are the Intelligent UI Cairo chart (normalized rows, legend, hover card,
//! data table, grow-in) with the axis titles (`xLabel`, `yLabel`) around it. The four kinds it
//! has no mode for are drawn here with Cairo: `HorizontalBarChart` (grouped or stacked bars
//! from the left), `RadarChart` (one polygon per series on a radial grid), `RadialChart`
//! (concentric rings, one per value, as a share of the largest) and `SingleStackedBarChart`
//! (one bar split by share). All use the chart series colors and the theme's ink.

use std::rc::Rc;

use gtk::cairo;
use gtk::pango;
use gtk::prelude::*;

use super::text;
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome};
use crate::widgets::data::chart_math::{format_percent, nice_ticks, tick_label};
use crate::widgets::data::paint::{Palette, format_grouped, rounded_rect, set_source};
use crate::widgets::style::{set_state, state};

pub(super) fn register(r: &mut Registry) {
    for (name, kind) in [
        ("HorizontalBarChart", Kind::HBar),
        ("RadarChart", Kind::Radar),
        ("RadialChart", Kind::Radial),
        ("SingleStackedBarChart", Kind::Stacked1D),
    ] {
        r.insert(name, Rc::new(DrawnChart { kind }));
    }
}

/// An Intelligent UI chart with the default library's axis titles: `yLabel` above the plot,
/// `xLabel` under it.
pub(super) struct Titled {
    pub inner: Rc<dyn ComponentFactory>,
}

struct TitledParts {
    chart: gtk::Widget,
    x: gtk::Label,
    y: gtk::Label,
}

fn axis_titles(p: &TitledParts, node: &RenderNode) {
    for (l, prop) in [(&p.x, "xLabel"), (&p.y, "yLabel")] {
        let t = text(node, prop);
        l.set_text(t.as_deref().unwrap_or(""));
        l.set_visible(t.is_some());
    }
}

impl ComponentFactory for Titled {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 4);
        b.add_css_class("openui-d-chart");
        let y = gtk::Label::new(None);
        y.set_xalign(0.0);
        y.add_css_class("openui-d-axis-title");
        let chart = self.inner.create(node, ctx);
        let x = gtk::Label::new(None);
        x.add_css_class("openui-d-axis-title");
        b.append(&y);
        b.append(&chart);
        b.append(&x);
        let p = TitledParts { chart, x, y };
        axis_titles(&p, node);
        set_state(&b, p);
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        let Some(p) = state::<TitledParts>(widget) else { return UpdateOutcome::Replace };
        let p = p.borrow();
        let out = self.inner.update(&p.chart, old, new, ctx);
        if out == UpdateOutcome::Updated {
            axis_titles(&p, new);
        }
        out
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], ctx: &NodeContext) {
        if let Some(p) = state::<TitledParts>(widget) {
            self.inner.mount_children(&p.borrow().chart, children, ctx);
        }
    }

    fn dispose(&self, widget: &gtk::Widget, ctx: &NodeContext) {
        if let Some(p) = state::<TitledParts>(widget) {
            self.inner.dispose(&p.borrow().chart, ctx);
        }
    }
}

/// Test hook: the Intelligent UI chart inside a titled default-library chart.
pub fn titled_chart(widget: &gtk::Widget) -> Option<gtk::Widget> {
    state::<TitledParts>(widget).map(|p| p.borrow().chart.clone())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    HBar,
    Radar,
    Radial,
    Stacked1D,
}

/// The data a drawn chart shows: category labels and one value list per series.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Data {
    pub labels: Vec<String>,
    pub series: Vec<String>,
    /// `[series][label]`
    pub values: Vec<Vec<f64>>,
    pub stacked: bool,
    pub x_title: Option<String>,
    pub y_title: Option<String>,
}

fn data_of(kind: Kind, node: &RenderNode) -> Data {
    let rows: Vec<&indexmap::IndexMap<String, PropValue>> = super::items(node.prop("data"))
        .into_iter()
        .filter_map(|r| match r {
            PropValue::Map(m) => Some(m),
            _ => None,
        })
        .collect();
    match kind {
        Kind::Radial | Kind::Stacked1D => Data {
            labels: rows
                .iter()
                .map(|r| r.get("label").and_then(PropValue::to_display_text).unwrap_or_default())
                .collect(),
            series: vec!["value".into()],
            values: vec![rows.iter().map(|r| r.get("value").and_then(PropValue::as_f64).unwrap_or(0.0)).collect()],
            ..Data::default()
        },
        Kind::HBar | Kind::Radar => {
            let x = node.str_prop("x").unwrap_or("Category").to_string();
            let series = super::strings(node.prop("series"));
            Data {
                labels: rows
                    .iter()
                    .map(|r| r.get(&x).and_then(PropValue::to_display_text).unwrap_or_default())
                    .collect(),
                values: series
                    .iter()
                    .map(|s| rows.iter().map(|r| r.get(s).and_then(PropValue::as_f64).unwrap_or(0.0)).collect())
                    .collect(),
                series,
                stacked: node.str_prop("variant") == Some("stacked"),
                x_title: text(node, "xLabel"),
                y_title: text(node, "yLabel"),
            }
        }
    }
}

/// A one-line text alternative for assistive technology.
fn summary(kind: Kind, d: &Data) -> String {
    let name = match kind {
        Kind::HBar => "Horizontal bar chart",
        Kind::Radar => "Radar chart",
        Kind::Radial => "Radial chart",
        Kind::Stacked1D => "Stacked bar",
    };
    let parts: Vec<String> = d
        .series
        .iter()
        .enumerate()
        .flat_map(|(s, sn)| {
            d.labels.iter().enumerate().map(move |(i, l)| {
                let v = d.values.get(s).and_then(|v| v.get(i)).copied().unwrap_or(0.0);
                if d.series.len() > 1 {
                    format!("{l} {sn} {}", format_grouped(v, 2))
                } else {
                    format!("{l} {}", format_grouped(v, 2))
                }
            })
        })
        .collect();
    format!("{name}: {}", parts.join(", "))
}

struct DrawnChart {
    kind: Kind,
}

struct DrawnParts {
    area: gtk::DrawingArea,
    legend: gtk::FlowBox,
    data: Rc<std::cell::RefCell<Data>>,
}

fn small(widget: &gtk::DrawingArea, t: &str, scale: f64, bold: bool) -> pango::Layout {
    let l = widget.create_pango_layout(Some(t));
    let mut fd = widget.pango_context().font_description().unwrap_or_default();
    let size = fd.size() as f64 * scale;
    fd.set_size(size.max(1.0) as i32);
    if bold {
        fd.set_weight(pango::Weight::Semibold);
    }
    l.set_font_description(Some(&fd));
    l
}

fn size_of(l: &pango::Layout) -> (f64, f64) {
    let (w, h) = l.pixel_size();
    (w as f64, h as f64)
}

fn show(cr: &cairo::Context, l: &pango::Layout, x: f64, y: f64) {
    cr.move_to(x, y);
    pangocairo::functions::show_layout(cr, l);
}

fn draw(area: &gtk::DrawingArea, cr: &cairo::Context, w: f64, h: f64, kind: Kind, d: &Data) {
    let pal = Palette::of(area);
    if d.labels.is_empty() {
        let l = small(area, "No data", 0.95, false);
        let (tw, th) = size_of(&l);
        set_source(cr, &pal.muted(), 1.0);
        show(cr, &l, (w - tw) / 2.0, (h - th) / 2.0);
        return;
    }
    match kind {
        Kind::HBar => draw_hbar(area, cr, w, h, d, &pal),
        Kind::Radar => draw_radar(area, cr, w, h, d, &pal),
        Kind::Radial => draw_radial(area, cr, w, h, d, &pal),
        Kind::Stacked1D => draw_stacked(area, cr, w, h, d, &pal),
    }
}

fn draw_hbar(area: &gtk::DrawingArea, cr: &cairo::Context, w: f64, h: f64, d: &Data, pal: &Palette) {
    let n = d.labels.len();
    let label_w = d.labels.iter().map(|l| size_of(&small(area, l, 0.9, false)).0).fold(0.0, f64::max).min(w * 0.35);
    let x0 = label_w + 12.0;
    let x1 = w - 8.0;
    let top = 4.0;
    let bottom = h - 22.0;
    let max = if d.stacked {
        (0..n).map(|i| d.values.iter().map(|s| s[i].max(0.0)).sum::<f64>()).fold(0.0, f64::max)
    } else {
        d.values.iter().flatten().copied().fold(0.0, f64::max)
    };
    let ticks = nice_ticks(0.0, max.max(1e-9), 4);
    let scale = |v: f64| x0 + (x1 - x0) * (v / ticks.max.max(1e-9)).clamp(0.0, 1.0);
    // Grid and tick labels.
    for t in &ticks.values {
        let x = scale(*t);
        set_source(cr, &pal.ink, 0.08);
        cr.set_line_width(1.0);
        cr.move_to(x.round() + 0.5, top);
        cr.line_to(x.round() + 0.5, bottom);
        let _ = cr.stroke();
        let l = small(area, &tick_label(*t, ticks.step, ticks.max), 0.82, false);
        let (tw, _) = size_of(&l);
        set_source(cr, &pal.muted(), 1.0);
        show(cr, &l, x - tw / 2.0, bottom + 4.0);
    }
    let band = (bottom - top) / n as f64;
    let groups = if d.stacked { 1 } else { d.series.len().max(1) };
    let bar_h = ((band * 0.7) / groups as f64).min(28.0);
    for i in 0..n {
        let y_band = top + band * i as f64;
        let l = small(area, &d.labels[i], 0.9, false);
        l.set_width((label_w * pango::SCALE as f64) as i32);
        l.set_ellipsize(pango::EllipsizeMode::End);
        let (_, th) = size_of(&l);
        set_source(cr, &pal.ink, 0.85);
        show(cr, &l, 4.0, y_band + band / 2.0 - th / 2.0);
        let mut acc = 0.0;
        let total_h = bar_h * groups as f64;
        for (s, series) in d.values.iter().enumerate() {
            let v = series[i].max(0.0);
            let (xa, xb, y) = if d.stacked {
                let a = scale(acc);
                acc += v;
                (a, scale(acc), y_band + (band - bar_h) / 2.0)
            } else {
                (x0, scale(v), y_band + (band - total_h) / 2.0 + bar_h * s as f64)
            };
            if xb - xa < 0.5 {
                continue;
            }
            set_source(cr, &pal.chart(s), 1.0);
            rounded_rect(cr, xa, y + 1.0, xb - xa, bar_h - 2.0, if d.stacked { 2.0 } else { 4.0 });
            let _ = cr.fill();
        }
    }
}

fn draw_radar(area: &gtk::DrawingArea, cr: &cairo::Context, w: f64, h: f64, d: &Data, pal: &Palette) {
    let n = d.labels.len().max(3);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let r = (w.min(h) / 2.0 - 34.0).max(20.0);
    let max = d.values.iter().flatten().copied().fold(0.0, f64::max).max(1e-9);
    let angle = |i: usize| -std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU * i as f64 / n as f64;
    cr.set_line_width(1.0);
    for ring in 1..=4 {
        let rr = r * ring as f64 / 4.0;
        for i in 0..=n {
            let (x, y) = (cx + rr * angle(i % n).cos(), cy + rr * angle(i % n).sin());
            if i == 0 { cr.move_to(x, y) } else { cr.line_to(x, y) }
        }
        set_source(cr, &pal.ink, 0.1);
        let _ = cr.stroke();
    }
    for (i, label) in d.labels.iter().enumerate() {
        let a = angle(i);
        cr.move_to(cx, cy);
        cr.line_to(cx + r * a.cos(), cy + r * a.sin());
        set_source(cr, &pal.ink, 0.1);
        let _ = cr.stroke();
        let l = small(area, label, 0.85, false);
        let (tw, th) = size_of(&l);
        let (lx, ly) = (cx + (r + 14.0) * a.cos(), cy + (r + 14.0) * a.sin());
        set_source(cr, &pal.muted(), 1.0);
        show(cr, &l, lx - tw / 2.0, ly - th / 2.0);
    }
    for (s, series) in d.values.iter().enumerate() {
        for (i, v) in series.iter().enumerate() {
            let rr = r * (v.max(0.0) / max);
            let (x, y) = (cx + rr * angle(i).cos(), cy + rr * angle(i).sin());
            if i == 0 { cr.move_to(x, y) } else { cr.line_to(x, y) }
        }
        cr.close_path();
        let c = pal.chart(s);
        set_source(cr, &c, 0.22);
        let _ = cr.fill_preserve();
        set_source(cr, &c, 1.0);
        cr.set_line_width(2.0);
        let _ = cr.stroke();
    }
}

fn draw_radial(area: &gtk::DrawingArea, cr: &cairo::Context, w: f64, h: f64, d: &Data, pal: &Palette) {
    let values = &d.values[0];
    let n = values.len();
    let (cx, cy) = (w / 2.0, h / 2.0);
    let r_out = (w.min(h) / 2.0 - 8.0).max(20.0);
    let ring = ((r_out * 0.62) / n as f64).min(16.0);
    let max = values.iter().copied().fold(0.0, f64::max).max(1e-9);
    cr.set_line_cap(cairo::LineCap::Round);
    for (i, v) in values.iter().enumerate() {
        let r = r_out - ring * 1.25 * i as f64 - ring / 2.0;
        cr.set_line_width(ring);
        cr.new_path();
        cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
        set_source(cr, &pal.ink, 0.06);
        let _ = cr.stroke();
        let share = (v.max(0.0) / max).clamp(0.0, 1.0);
        if share > 0.0 {
            let a0 = -std::f64::consts::FRAC_PI_2;
            cr.new_path();
            cr.arc(cx, cy, r, a0, a0 + std::f64::consts::TAU * share.min(0.9999));
            set_source(cr, &pal.chart(i), 1.0);
            let _ = cr.stroke();
        }
    }
    let total: f64 = values.iter().filter(|v| **v > 0.0).sum();
    let l = small(area, &format_grouped(total, 2), 1.5, true);
    let (tw, th) = size_of(&l);
    set_source(cr, &pal.ink, 1.0);
    show(cr, &l, cx - tw / 2.0, cy - th / 2.0);
}

fn draw_stacked(_area: &gtk::DrawingArea, cr: &cairo::Context, w: f64, h: f64, d: &Data, pal: &Palette) {
    let values = &d.values[0];
    let total: f64 = values.iter().filter(|v| **v > 0.0).sum();
    if total <= 0.0 {
        return;
    }
    let (x0, y0, bw, bh) = (2.0, (h - 22.0).max(0.0) / 2.0, w - 4.0, 22.0);
    cr.save().ok();
    rounded_rect(cr, x0, y0, bw, bh, 8.0);
    cr.clip();
    let mut x = x0;
    for (i, v) in values.iter().enumerate() {
        let share = v.max(0.0) / total;
        let ww = bw * share;
        set_source(cr, &pal.chart(i), 1.0);
        cr.rectangle(x, y0, ww, bh);
        let _ = cr.fill();
        // A thin gap in the card color between segments.
        if i + 1 < values.len() {
            set_source(cr, &pal.canvas(), 1.0);
            cr.rectangle(x + ww - 1.0, y0, 2.0, bh);
            let _ = cr.fill();
        }
        x += ww;
    }
    cr.restore().ok();
}

fn fill_legend(legend: &gtk::FlowBox, kind: Kind, d: &Data) {
    while let Some(c) = legend.first_child() {
        legend.remove(&c);
    }
    let entries: Vec<(String, Option<String>)> = match kind {
        Kind::Radial | Kind::Stacked1D => {
            let total: f64 = d.values[0].iter().filter(|v| **v > 0.0).sum();
            d.labels
                .iter()
                .zip(&d.values[0])
                .map(|(l, v)| {
                    (l.clone(), Some(if total > 0.0 { format_percent(v.max(0.0) / total) } else { "0%".into() }))
                })
                .collect()
        }
        _ => d.series.iter().map(|s| (s.clone(), None)).collect(),
    };
    for (i, (label, value)) in entries.into_iter().enumerate() {
        let chip = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        chip.add_css_class("openui-chart-legend-chip");
        let dot = gtk::DrawingArea::new();
        dot.set_content_width(10);
        dot.set_content_height(10);
        dot.set_valign(gtk::Align::Center);
        dot.set_draw_func(move |a, cr, w, h| {
            let pal = Palette::of(a);
            set_source(cr, &pal.chart(i), 1.0);
            cr.arc(w as f64 / 2.0, h as f64 / 2.0, 4.5, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        });
        chip.append(&dot);
        let l = gtk::Label::new(Some(&label));
        l.add_css_class("openui-chart-legend-label");
        chip.append(&l);
        if let Some(v) = value {
            let vl = gtk::Label::new(Some(&v));
            vl.add_css_class("openui-chart-legend-value");
            chip.append(&vl);
        }
        legend.append(&chip);
    }
}

fn height_for(kind: Kind, d: &Data) -> i32 {
    match kind {
        Kind::HBar => (d.labels.len() as i32 * if d.stacked { 34 } else { 22 * d.series.len().max(1) as i32 + 14 }
            + 30)
            .clamp(120, 900),
        Kind::Radar => 300,
        Kind::Radial => 240,
        Kind::Stacked1D => 40,
    }
}

impl DrawnChart {
    fn apply(&self, p: &DrawnParts, node: &RenderNode) {
        let d = data_of(self.kind, node);
        p.area.set_content_height(height_for(self.kind, &d));
        p.area.update_property(&[gtk::accessible::Property::Label(&summary(self.kind, &d))]);
        fill_legend(&p.legend, self.kind, &d);
        *p.data.borrow_mut() = d;
        p.area.queue_draw();
    }
}

impl ComponentFactory for DrawnChart {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        crate::widgets::data::ensure_css();
        let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
        b.add_css_class("openui-d-chart");
        b.add_css_class("openui-d-drawn-chart");
        let y = gtk::Label::new(None);
        y.set_xalign(0.0);
        y.add_css_class("openui-d-axis-title");
        let area: gtk::DrawingArea =
            gtk::glib::Object::builder().property("accessible-role", gtk::AccessibleRole::Img).build();
        area.set_hexpand(true);
        let x = gtk::Label::new(None);
        x.add_css_class("openui-d-axis-title");
        let legend = gtk::FlowBox::new();
        legend.set_selection_mode(gtk::SelectionMode::None);
        legend.set_max_children_per_line(12);
        legend.set_column_spacing(6);
        legend.set_row_spacing(6);
        legend.add_css_class("openui-chart-legend");
        let data = Rc::new(std::cell::RefCell::new(Data::default()));
        let kind = self.kind;
        let dd = data.clone();
        area.set_draw_func(move |a, cr, w, h| draw(a, cr, w as f64, h as f64, kind, &dd.borrow()));
        b.append(&y);
        b.append(&area);
        b.append(&x);
        b.append(&legend);
        let p = DrawnParts { area, legend, data };
        self.apply(&p, node);
        for (l, t) in [(&y, &p.data.borrow().y_title), (&x, &p.data.borrow().x_title)] {
            l.set_text(t.as_deref().unwrap_or(""));
            l.set_visible(t.is_some());
        }
        set_state(&b, (p, x, y));
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(st) = state::<(DrawnParts, gtk::Label, gtk::Label)>(widget) else { return UpdateOutcome::Replace };
        let st = st.borrow();
        self.apply(&st.0, new);
        for (l, t) in [(&st.2, &st.0.data.borrow().y_title), (&st.1, &st.0.data.borrow().x_title)] {
            l.set_text(t.as_deref().unwrap_or(""));
            l.set_visible(t.is_some());
        }
        UpdateOutcome::Updated
    }
}

/// (labels, series, `[series][label]` values) of a drawn chart.
pub type DrawnData = (Vec<String>, Vec<String>, Vec<Vec<f64>>);

/// Test hook: the data a drawn default-library chart shows.
pub fn drawn_chart_data(widget: &gtk::Widget) -> Option<DrawnData> {
    let st = state::<(DrawnParts, gtk::Label, gtk::Label)>(widget)?;
    let d = st.borrow().0.data.borrow().clone();
    Some((d.labels, d.series, d.values))
}
