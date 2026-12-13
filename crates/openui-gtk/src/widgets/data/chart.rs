//! `Chart(type, data, x?, series?, format?, stacked?, height?)`: bar, line, area, pie, donut
//! and scatter drawn with Cairo in one [`DataArea`]. The numbers come from
//! [`super::chart_math`]; this file maps them to pixels, draws value labels and hover
//! tooltips, and keeps the legend chips and an accessible data table as GTK widgets beside the
//! drawing. A data change updates the same widgets in place (no replacement).
//!
//! Look: rounded bar ends with value labels where they fit, smooth monotone lines (they
//! never overshoot a data point) with gradient area fills, a donut with its total in the
//! middle, quiet hairline grids with tabular tick labels, and a card-style tooltip.
//!
//! Motion: when data first arrives the marks grow in (bars and areas rise, pies sweep), and
//! a later update eases from the old values to the new ones. Both run on the frame clock
//! only while `gtk-enable-animations` is on; with it off the final frame draws at once, so
//! tests and screenshots are deterministic. Hit testing, the tooltip, the legend and the
//! accessible table always use the final values.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::cairo;
use gtk::glib;
use gtk::pango;
use gtk::prelude::*;

use super::area::DataArea;
use super::chart_math::{self as cm, ChartKind, ChartModel, LabelPlace, Linear};
use super::paint::{Palette, format_compact, format_grouped, rounded_rect, set_source};
use crate::node::RenderNode;
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};

const DEFAULT_HEIGHT: f64 = 260.0;
const RADIAL_HEIGHT: i32 = 260;
const EMPTY_HEIGHT: i32 = 120;
/// Grow-in when data first arrives, and the ease between two data sets (microseconds).
const GROW_US: i64 = 650_000;
const UPDATE_US: i64 = 420_000;

/// What the pointer (or keyboard) points at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hover {
    Category(usize),
    Point { series: usize, row: usize },
    Slice(usize),
}

/// Pixel layout of the last draw, for hit testing.
#[derive(Clone, Copy, Debug, Default)]
struct Frame {
    plot_x: f64,
    plot_y: f64,
    plot_w: f64,
    plot_h: f64,
    cx: f64,
    cy: f64,
    r_in: f64,
    r_out: f64,
}

/// A running grow-in or update ease.
#[derive(Default)]
struct Motion {
    /// Values the ease starts from (same shape as the model's values where known).
    from: Vec<Vec<Option<f64>>>,
    /// A grow-in (from nothing) rather than an ease between two data sets. Pies and donuts
    /// sweep in from 12 o'clock instead of easing values.
    grow: bool,
    duration_us: i64,
    start_us: Option<i64>,
    tick: Option<gtk::TickCallbackId>,
}

pub struct ChartState {
    pub model: RefCell<ChartModel>,
    pub hover: Cell<Option<Hover>>,
    pointer: Cell<Option<(f64, f64)>>,
    frame: Cell<Frame>,
    /// Motion progress, 0 to 1 (1 = settled; the final values are drawn).
    progress: Cell<f64>,
    motion: RefCell<Motion>,
}

impl ChartState {
    /// The eased progress of the current motion (1 when settled).
    fn eased(&self) -> f64 {
        cm::ease_out(self.progress.get())
    }

    /// The values to draw now: the model's, or between the motion's start and them.
    fn shown_values(&self, m: &ChartModel) -> Vec<Vec<Option<f64>>> {
        let p = self.progress.get();
        let mo = self.motion.borrow();
        if p >= 1.0 || (mo.grow && m.kind.is_radial()) {
            return m.values.clone();
        }
        cm::lerp_values(&mo.from, &m.values, self.eased())
    }

    /// Motion progress (1 = settled), for tests.
    pub fn motion_progress(&self) -> f64 {
        self.progress.get()
    }
}

fn model_of(node: &RenderNode) -> ChartModel {
    let kind = ChartKind::parse(node.str_prop("type"));
    let rows = cm::rows_of(node.prop("data"));
    let series = match node.prop("series") {
        Some(crate::node::PropValue::List(items)) => {
            Some(items.iter().filter_map(|i| i.as_str().map(str::to_string)).collect::<Vec<_>>())
        }
        _ => None,
    };
    let mut m = ChartModel::new(
        kind,
        &rows,
        node.str_prop("x"),
        series,
        node.str_prop("format") == Some("percent"),
        node.bool_prop("stacked").unwrap_or(false),
        node.f64_prop("height"),
    );
    // Not an Intelligent UI prop: set by the default library's `LineChart`/`AreaChart`.
    m.curve = cm::Curve::parse(node.str_prop("curve"));
    m
}

fn plot_height(m: &ChartModel) -> i32 {
    if m.is_empty() {
        EMPTY_HEIGHT
    } else if m.kind.is_radial() {
        RADIAL_HEIGHT
    } else {
        m.height.unwrap_or(DEFAULT_HEIGHT).round().max(40.0) as i32
    }
}

/// A Pango layout in the widget's font at `scale`, with tabular figures so numbers line up.
fn small_layout(widget: &impl IsA<gtk::Widget>, text: &str, scale: f64, weight: pango::Weight) -> pango::Layout {
    let layout = widget.as_ref().create_pango_layout(Some(text));
    let mut fd = widget.as_ref().pango_context().font_description().unwrap_or_default();
    let base = if fd.size() > 0 { fd.size() as f64 } else { 11.0 * pango::SCALE as f64 };
    if fd.is_size_absolute() {
        fd.set_absolute_size(base * scale);
    } else {
        fd.set_size((base * scale) as i32);
    }
    fd.set_weight(weight);
    layout.set_font_description(Some(&fd));
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFontFeatures::new("tnum"));
    layout.set_attributes(Some(&attrs));
    layout
}

fn text_size(l: &pango::Layout) -> (f64, f64) {
    let (_, r) = l.pixel_extents();
    (r.width() as f64, r.height() as f64)
}

fn show(cr: &cairo::Context, l: &pango::Layout, x: f64, y: f64) {
    cr.move_to(x, y);
    pangocairo::functions::show_layout(cr, l);
}

fn series_color(pal: &Palette, i: usize) -> gtk::gdk::RGBA {
    pal.chart(i)
}

/// A value label: compact (`8.1K`, `12K`) on a chart whose largest value reaches 10,000, so
/// neighbouring labels share a unit; else grouped with at most one decimal.
pub(crate) fn value_label(v: f64, chart_max: f64) -> String {
    if chart_max >= 10_000.0 { format_compact(v) } else { format_grouped(v, 1) }
}

/// Black or white, whichever reads better on `c`.
fn on_color(c: &gtk::gdk::RGBA) -> gtk::gdk::RGBA {
    let lum = 0.2126 * c.red() + 0.7152 * c.green() + 0.0722 * c.blue();
    if lum > 0.6 { gtk::gdk::RGBA::new(0.08, 0.08, 0.1, 0.9) } else { gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 0.96) }
}

/// Draws the whole chart into `w`×`h`.
fn draw(area: &DataArea, cr: &cairo::Context, w: f64, h: f64, st: &ChartState) {
    let pal = Palette::of(area);
    let m = st.model.borrow();
    if m.is_empty() {
        rounded_rect(cr, 1.0, 1.0, w - 2.0, h - 2.0, 12.0);
        set_source(cr, &pal.border(), 1.0);
        cr.set_line_width(1.0);
        cr.set_dash(&[4.0, 4.0], 0.0);
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
        let l = small_layout(area, "No data to chart", 1.0, pango::Weight::Normal);
        let (tw, th) = text_size(&l);
        set_source(cr, &pal.muted(), 1.0);
        show(cr, &l, (w - tw) / 2.0, (h - th) / 2.0);
        return;
    }
    let shown = st.shown_values(&m);
    match m.kind {
        ChartKind::Pie | ChartKind::Donut => draw_radial(area, cr, w, h, st, &m, &shown, &pal),
        _ => draw_cartesian(area, cr, w, h, st, &m, &shown, &pal),
    }
}

/// Appends the monotone curve through `pts` to the current path (`move_to` the first point
/// when `start`, else `line_to` it).
fn curve_through(cr: &cairo::Context, pts: &[(f64, f64)], start: bool, curve: cm::Curve) {
    let Some(first) = pts.first() else { return };
    if start {
        cr.move_to(first.0, first.1);
    } else {
        cr.line_to(first.0, first.1);
    }
    match curve {
        cm::Curve::Monotone => {
            for [c1, c2, p] in cm::monotone_segments(pts) {
                cr.curve_to(c1.0, c1.1, c2.0, c2.1, p.0, p.1);
            }
        }
        cm::Curve::Linear => {
            for p in &pts[1..] {
                cr.line_to(p.0, p.1);
            }
        }
        cm::Curve::Step => {
            for w in pts.windows(2) {
                cr.line_to(w[1].0, w[0].1);
                cr.line_to(w[1].0, w[1].1);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cartesian(
    area: &DataArea,
    cr: &cairo::Context,
    w: f64,
    h: f64,
    st: &ChartState,
    m: &ChartModel,
    shown: &[Vec<Option<f64>>],
    pal: &Palette,
) {
    let scatter = m.kind == ChartKind::Scatter;
    // The axis always fits the final values, so it stays still while marks move.
    let (lo, hi) = if scatter { m.y_extent_data() } else { m.value_extent() };
    let target = ((h / 48.0).round() as usize).clamp(2, 8);
    let yt = cm::nice_ticks(lo, hi, target);
    let tick_scale = 0.9;
    let y_labels: Vec<pango::Layout> = yt
        .values
        .iter()
        .map(|v| {
            small_layout(
                area,
                &cm::tick_label(*v, yt.step, yt.min.abs().max(yt.max.abs())),
                tick_scale,
                pango::Weight::Normal,
            )
        })
        .collect();
    let y_label_w = y_labels.iter().map(|l| text_size(l).0).fold(0.0, f64::max);
    let x_label_h = text_size(&small_layout(area, "Ag", tick_scale, pango::Weight::Normal)).1;
    let value_h = text_size(&small_layout(area, "0", 0.92, pango::Weight::Semibold)).1;
    let bars = m.kind == ChartKind::Bar;
    let plot_x = y_label_w + 12.0;
    // Bars keep a label's height free above the tallest bar for its value.
    let plot_y = if bars { 8.0 + value_h } else { 12.0 };
    let plot_w = (w - plot_x - 8.0).max(10.0);
    let plot_h = (h - plot_y - x_label_h - 12.0).max(10.0);
    st.frame.set(Frame { plot_x, plot_y, plot_w, plot_h, ..Frame::default() });
    let ys = Linear { d0: yt.min, d1: yt.max, r0: plot_y + plot_h, r1: plot_y };

    // Grid: quiet hairlines, a stronger zero line, right-aligned tabular tick labels.
    cr.set_line_width(1.0);
    for (v, l) in yt.values.iter().zip(&y_labels) {
        let y = ys.map(*v).round() + 0.5;
        if *v == 0.0 {
            set_source(cr, &pal.ink, 0.22);
            cr.set_dash(&[], 0.0);
        } else {
            set_source(cr, &pal.ink, 0.09);
            cr.set_dash(&[2.0, 4.0], 0.0);
        }
        cr.move_to(plot_x, y);
        cr.line_to(plot_x + plot_w, y);
        let _ = cr.stroke();
        let (tw, th) = text_size(l);
        set_source(cr, &pal.muted(), 1.0);
        show(cr, l, plot_x - 10.0 - tw, y - th / 2.0);
    }
    cr.set_dash(&[], 0.0);

    let n = m.rows();
    let hover = st.hover.get();
    let label_y = plot_y + plot_h + 8.0;
    let k_eased = st.eased();

    if scatter {
        let (xa, xb) = m.x_extent();
        let xt = cm::nice_ticks(xa, xb, ((plot_w / 90.0).round() as usize).clamp(2, 8));
        let xs = Linear { d0: xt.min, d1: xt.max, r0: plot_x + 6.0, r1: plot_x + plot_w - 6.0 };
        for v in &xt.values {
            let l = small_layout(
                area,
                &cm::tick_label(*v, xt.step, xt.min.abs().max(xt.max.abs())),
                tick_scale,
                pango::Weight::Normal,
            );
            let (tw, _) = text_size(&l);
            set_source(cr, &pal.muted(), 1.0);
            show(cr, &l, (xs.map(*v) - tw / 2.0).clamp(0.0, w - tw), label_y);
        }
        for (s, series) in shown.iter().enumerate() {
            let c = series_color(pal, s);
            for (r, v) in series.iter().enumerate() {
                let (Some(x), Some(y)) = (m.xs[r], *v) else { continue };
                let hovered = hover == Some(Hover::Point { series: s, row: r });
                let rad = (if hovered { 7.0 } else { 5.0 }) * k_eased.max(0.05);
                cr.new_path();
                cr.arc(xs.map(x), ys.map(y), rad, 0.0, std::f64::consts::TAU);
                set_source(cr, &c, if hovered { 1.0 } else { 0.78 });
                let _ = cr.fill_preserve();
                set_source(cr, &pal.canvas(), 1.0);
                cr.set_line_width(1.5);
                let _ = cr.stroke();
            }
        }
        if let Some(Hover::Point { series, row }) = hover
            && let (Some(x), Some(y)) =
                (m.xs.get(row).copied().flatten(), m.values.get(series).and_then(|v| v.get(row)).copied().flatten())
        {
            let title = format!("{} {}", m.category, format_grouped(x, 2));
            let lines = vec![(series_color(pal, series), m.series[series].clone(), format_grouped(y, 2))];
            tooltip(area, cr, pal, w, h, (xs.map(x), ys.map(y)), &title, &lines);
        }
        return;
    }

    // Category labels, thinned so they never overlap.
    let points = matches!(m.kind, ChartKind::Line | ChartKind::Area);
    let slot = if points && n > 1 {
        (plot_w - 2.0 * (plot_w / n as f64 / 2.0).min(24.0)) / (n - 1) as f64
    } else {
        plot_w / n as f64
    };
    let label_layouts: Vec<pango::Layout> =
        m.labels.iter().map(|t| small_layout(area, t, tick_scale, pango::Weight::Normal)).collect();
    let max_label = label_layouts.iter().map(|l| text_size(l).0).fold(0.0, f64::max).min(140.0);
    let stride = cm::label_stride(slot, max_label);
    let center = |i: usize| {
        if points {
            cm::point_x(plot_x, plot_w, n, i)
        } else {
            let (x, bw) = cm::band(plot_x, plot_w, n, i);
            x + bw / 2.0
        }
    };
    let hovered_cat = match hover {
        Some(Hover::Category(i)) if i < n => Some(i),
        _ => None,
    };
    for (i, l) in label_layouts.iter().enumerate() {
        if i % stride != 0 {
            continue;
        }
        l.set_width(((slot * stride as f64 - 6.0).max(12.0) * pango::SCALE as f64) as i32);
        l.set_ellipsize(pango::EllipsizeMode::End);
        l.set_alignment(pango::Alignment::Center);
        let lw = l.width() as f64 / pango::SCALE as f64;
        if hovered_cat == Some(i) {
            set_source(cr, &pal.ink, 1.0);
        } else {
            set_source(cr, &pal.muted(), 1.0);
        }
        // Centered under its point or band; the text (not the wider layout box) is kept inside
        // the drawing, so the first and last labels are never cut nor pushed off their point.
        let pad = ((lw - text_size(l).0) / 2.0).max(0.0);
        let x = (center(i) - lw / 2.0).clamp(-pad, (w - lw + pad).max(-pad));
        show(cr, l, x, label_y);
    }

    if let Some(i) = hovered_cat {
        if points {
            let x = center(i).round() + 0.5;
            set_source(cr, &pal.ink, 0.28);
            cr.set_line_width(1.0);
            cr.set_dash(&[3.0, 3.0], 0.0);
            cr.move_to(x, plot_y);
            cr.line_to(x, plot_y + plot_h);
            let _ = cr.stroke();
            cr.set_dash(&[], 0.0);
        } else {
            let (x, bw) = cm::band(plot_x, plot_w, n, i);
            rounded_rect(cr, x + 3.0, plot_y - value_h - 4.0, bw - 6.0, plot_h + value_h + 4.0, 8.0);
            set_source(cr, &pal.ink, 0.045);
            let _ = cr.fill();
        }
    }

    let zero = ys.map(0.0f64.clamp(yt.min, yt.max));
    match m.kind {
        ChartKind::Bar => {
            // During the grow-in, value labels fade in over its last third.
            let reveal = if st.motion.borrow().grow { ((k_eased - 0.66) / 0.34).clamp(0.0, 1.0) } else { 1.0 };
            draw_bars(area, cr, m, shown, pal, &ys, zero, hovered_cat, (plot_x, plot_y, plot_w, plot_h), reveal)
        }
        ChartKind::Line | ChartKind::Area => {
            let stacks = cm::stack(shown);
            // The edge away from zero (`outer`) and the edge toward it (`inner`) of a series.
            let outer = |s: usize, i: usize| {
                let v = shown[s][i].unwrap_or(0.0);
                if !m.stacked {
                    v
                } else if v < 0.0 {
                    stacks[s][i].0
                } else {
                    stacks[s][i].1
                }
            };
            let inner = |s: usize, i: usize| {
                let v = shown[s][i].unwrap_or(0.0);
                if !m.stacked {
                    0.0
                } else if v < 0.0 {
                    stacks[s][i].1
                } else {
                    stacks[s][i].0
                }
            };
            // Areas first, so every line sits on top. The fill fades out toward zero.
            if m.kind == ChartKind::Area {
                for (s, series) in shown.iter().enumerate().rev() {
                    let c = series_color(pal, s);
                    for run in runs(series) {
                        cr.new_path();
                        let top: Vec<(f64, f64)> = run.clone().map(|i| (center(i), ys.map(outer(s, i)))).collect();
                        let bottom: Vec<(f64, f64)> =
                            run.clone().rev().map(|i| (center(i), ys.map(inner(s, i)))).collect();
                        curve_through(cr, &top, true, m.curve);
                        if m.stacked {
                            curve_through(cr, &bottom, false, m.curve);
                        } else {
                            for p in &bottom {
                                cr.line_to(p.0, p.1);
                            }
                        }
                        cr.close_path();
                        let peak = top.iter().map(|p| p.1).fold(f64::INFINITY, f64::min).min(zero);
                        let grad = cairo::LinearGradient::new(0.0, peak, 0.0, zero.max(peak + 1.0));
                        let (r, g, b) = (c.red() as f64, c.green() as f64, c.blue() as f64);
                        // Overlapping (unstacked) areas stay light so the lower one shows through.
                        let base = if m.stacked {
                            0.5
                        } else if shown.len() > 1 {
                            0.2
                        } else {
                            0.34
                        };
                        grad.add_color_stop_rgba(0.0, r, g, b, base);
                        grad.add_color_stop_rgba(1.0, r, g, b, if m.stacked { 0.22 } else { 0.02 });
                        let _ = cr.set_source(&grad);
                        let _ = cr.fill();
                    }
                }
            }
            for (s, series) in shown.iter().enumerate() {
                let c = series_color(pal, s);
                set_source(cr, &c, 1.0);
                cr.set_line_width(if m.kind == ChartKind::Area { 2.25 } else { 2.75 });
                cr.set_line_join(cairo::LineJoin::Round);
                cr.set_line_cap(cairo::LineCap::Round);
                for run in runs(series) {
                    cr.new_path();
                    let pts: Vec<(f64, f64)> = run.map(|i| (center(i), ys.map(outer(s, i)))).collect();
                    curve_through(cr, &pts, true, m.curve);
                    if pts.len() == 1 {
                        cr.new_sub_path();
                        cr.arc(pts[0].0, pts[0].1, 2.5, 0.0, std::f64::consts::TAU);
                    }
                    let _ = cr.stroke();
                }
                // Points: every one on short series, else the last and the hovered one.
                let last = series.iter().rposition(Option::is_some);
                for (i, v) in series.iter().enumerate() {
                    let wanted = n <= 12 || hovered_cat == Some(i) || last == Some(i);
                    if v.is_none() || !wanted {
                        continue;
                    }
                    let big = hovered_cat == Some(i);
                    cr.new_path();
                    cr.arc(center(i), ys.map(outer(s, i)), if big { 5.5 } else { 3.75 }, 0.0, std::f64::consts::TAU);
                    set_source(cr, &pal.canvas(), 1.0);
                    let _ = cr.fill_preserve();
                    set_source(cr, &c, 1.0);
                    cr.set_line_width(if big { 3.0 } else { 2.25 });
                    let _ = cr.stroke();
                }
            }
        }
        _ => {}
    }

    if let Some(i) = hovered_cat {
        let lines: Vec<_> = m
            .series
            .iter()
            .enumerate()
            .map(|(s, name)| {
                (
                    series_color(pal, s),
                    name.clone(),
                    m.values[s][i].map_or_else(|| "–".into(), |v| format_grouped(v, 2)),
                )
            })
            .collect();
        let anchor = (center(i), plot_y + plot_h * 0.3);
        tooltip(area, cr, pal, w, h, anchor, &m.labels[i], &lines);
    }
}

/// A bar's value label before placement.
struct BarLabel {
    text: String,
    /// Bar center x and its extent in pixels.
    cx: f64,
    top: f64,
    bottom: f64,
    bar_w: f64,
    negative: bool,
    /// Text color when the label sits inside the bar.
    inside: gtk::gdk::RGBA,
    category: usize,
}

/// Bars: rounded value ends, a soft top-to-bottom shade, value labels where every one fits
/// (outside the value end, else inside), the hovered category in full color and the rest
/// dimmed.
#[allow(clippy::too_many_arguments)]
fn draw_bars(
    area: &DataArea,
    cr: &cairo::Context,
    m: &ChartModel,
    shown: &[Vec<Option<f64>>],
    pal: &Palette,
    ys: &Linear,
    zero: f64,
    hovered: Option<usize>,
    (plot_x, plot_y, plot_w, plot_h): (f64, f64, f64, f64),
    reveal: f64,
) {
    let n = m.rows();
    let k = m.series.len().max(1);
    let fill_bar = |x: f64, top: f64, bw: f64, height: f64, r: f64, negative: bool, c: &gtk::gdk::RGBA, a: f64| {
        bar_path(cr, x, top, bw, height, r, negative);
        let grad = cairo::LinearGradient::new(0.0, top, 0.0, top + height.max(1.0));
        let (cr_, cg, cb) = (c.red() as f64, c.green() as f64, c.blue() as f64);
        let (near, far) = if negative { (0.82, 1.0) } else { (1.0, 0.82) };
        grad.add_color_stop_rgba(0.0, cr_, cg, cb, a * near);
        grad.add_color_stop_rgba(1.0, cr_, cg, cb, a * far);
        let _ = cr.set_source(&grad);
        let _ = cr.fill();
    };
    let dim = |i: usize| if hovered.is_some() && hovered != Some(i) { 0.45 } else { 1.0 };
    let mut labels: Vec<BarLabel> = Vec::new();
    let slot_w = plot_w / n.max(1) as f64;
    let label_max = ys.d0.abs().max(ys.d1.abs());
    if m.stacked {
        let stacks = cm::stack(shown);
        for i in 0..n {
            let (bx, bw) = cm::band(plot_x, plot_w, n, i);
            let bar_w = (bw * 0.6).clamp(2.0, 64.0);
            let x = bx + (bw - bar_w) / 2.0;
            let top_pos = (0..k).rev().find(|s| shown[*s][i].is_some_and(|v| v > 0.0));
            let bottom_neg = (0..k).rev().find(|s| shown[*s][i].is_some_and(|v| v < 0.0));
            for (s, st_s) in stacks.iter().enumerate() {
                let (y0, y1) = st_s[i];
                if (y1 - y0).abs() < 1e-12 {
                    continue;
                }
                let (py0, py1) = (ys.map(y1), ys.map(y0));
                let r = if Some(s) == top_pos || Some(s) == bottom_neg { (bar_w / 3.0).min(6.0) } else { 0.0 };
                fill_bar(x, py0, bar_w, py1 - py0, r, y0 < 0.0, &series_color(pal, s), dim(i));
                // A hairline between segments.
                set_source(cr, &pal.canvas(), 1.0);
                cr.set_line_width(1.5);
                cr.move_to(x, ys.map(if y0 < 0.0 { y1 } else { y0 }));
                cr.line_to(x + bar_w, ys.map(if y0 < 0.0 { y1 } else { y0 }));
                let _ = cr.stroke();
            }
            // The stack's total above it (final values, so the label never counts up).
            let total: f64 = m.values.iter().filter_map(|s| s[i]).filter(|v| *v > 0.0).sum();
            let top = stacks.iter().map(|s| s[i].1).fold(0.0, f64::max);
            if total > 0.0 {
                labels.push(BarLabel {
                    text: value_label(total, label_max),
                    cx: x + bar_w / 2.0,
                    top: ys.map(top),
                    bottom: zero,
                    bar_w,
                    negative: false,
                    inside: pal.ink,
                    category: i,
                });
            }
        }
    } else {
        for i in 0..n {
            let (bx, bw) = cm::band(plot_x, plot_w, n, i);
            let inner = (bw * 0.72).min(64.0 * k as f64);
            let gap = if k > 1 { (inner * 0.08).min(5.0) } else { 0.0 };
            let bar_w = ((inner - gap * (k - 1) as f64) / k as f64).max(1.0);
            let x0 = bx + (bw - inner) / 2.0;
            for (s, series) in shown.iter().enumerate() {
                let Some(v) = series[i] else { continue };
                let x = x0 + s as f64 * (bar_w + gap);
                let y = ys.map(v);
                let (top, height) = if v >= 0.0 { (y, zero - y) } else { (zero, y - zero) };
                let c = series_color(pal, s);
                if height > 0.0 {
                    fill_bar(x, top, bar_w, height, (bar_w / 3.0).min(6.0), v < 0.0, &c, dim(i));
                }
                if let Some(final_v) = m.values[s][i] {
                    labels.push(BarLabel {
                        text: value_label(final_v, label_max),
                        cx: x + bar_w / 2.0,
                        top,
                        bottom: top + height,
                        bar_w,
                        negative: v < 0.0,
                        inside: on_color(&c),
                        category: i,
                    });
                }
            }
        }
    }
    // Labels only when every one has a place (a half-labelled chart reads as broken), and
    // not on dense charts.
    let layouts: Vec<pango::Layout> =
        labels.iter().map(|l| small_layout(area, &l.text, 0.92, pango::Weight::Semibold)).collect();
    let label_slot = if m.stacked { slot_w } else { slot_w / k as f64 };
    let places: Vec<LabelPlace> = labels
        .iter()
        .zip(&layouts)
        .map(|(b, l)| {
            let (lw, lh) = text_size(l);
            cm::bar_label_place(
                lw,
                lh,
                b.bar_w,
                label_slot,
                b.top,
                b.bottom,
                b.negative,
                plot_y - lh - 4.0,
                plot_y + plot_h,
            )
        })
        .collect();
    if labels.is_empty() || places.contains(&LabelPlace::Hidden) || labels.len() > 40 {
        return;
    }
    for ((b, l), place) in labels.iter().zip(&layouts).zip(&places) {
        let (lw, _) = text_size(l);
        let (color, y) = match place {
            LabelPlace::Outside(y) => (pal.ink_alpha(0.86), *y),
            LabelPlace::Inside(y) => (b.inside, *y),
            LabelPlace::Hidden => continue,
        };
        set_source(cr, &color, dim(b.category) * reveal);
        show(cr, l, b.cx - lw / 2.0, y);
    }
}

/// Contiguous index runs of present values (a missing value breaks a line).
fn runs(series: &[Option<f64>]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, v) in series.iter().enumerate() {
        match (v.is_some(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(s..series.len());
    }
    out
}

/// A bar with its value end rounded (the bottom end for negative values).
fn bar_path(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64, negative: bool) {
    let r = r.min(w / 2.0).min(h).max(0.0);
    let pi = std::f64::consts::PI;
    cr.new_path();
    if r == 0.0 {
        cr.rectangle(x, y, w, h);
    } else if negative {
        cr.move_to(x, y);
        cr.line_to(x + w, y);
        cr.line_to(x + w, y + h - r);
        cr.arc(x + w - r, y + h - r, r, 0.0, pi / 2.0);
        cr.arc(x + r, y + h - r, r, pi / 2.0, pi);
        cr.close_path();
    } else {
        cr.move_to(x, y + h);
        cr.line_to(x, y + r);
        cr.arc(x + r, y + r, r, pi, 1.5 * pi);
        cr.arc(x + w - r, y + r, r, 1.5 * pi, 2.0 * pi);
        cr.line_to(x + w, y + h);
        cr.close_path();
    }
}

/// The donut's center number: grouped below a million (`2,797`), then one decimal in
/// millions or billions (`14.5M`).
pub(crate) fn center_total(total: f64) -> String {
    let a = total.abs();
    let short = |v: f64, unit: &str| {
        let t = format!("{v:.1}");
        format!("{}{unit}", t.strip_suffix(".0").unwrap_or(&t))
    };
    if a >= 1e9 {
        short(total / 1e9, "B")
    } else if a >= 1e6 {
        short(total / 1e6, "M")
    } else {
        format_grouped(total, if a >= 100.0 { 0 } else { 1 })
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_radial(
    area: &DataArea,
    cr: &cairo::Context,
    w: f64,
    h: f64,
    st: &ChartState,
    m: &ChartModel,
    shown: &[Vec<Option<f64>>],
    pal: &Palette,
) {
    let values = shown.first().cloned().unwrap_or_default();
    let mut slices = cm::pie_slices(&values);
    let sweep = if st.motion.borrow().grow && st.progress.get() < 1.0 { st.eased() } else { 1.0 };
    if sweep < 1.0 {
        let a0 = -std::f64::consts::FRAC_PI_2;
        for s in &mut slices {
            s.start = a0 + (s.start - a0) * sweep;
            s.end = a0 + (s.end - a0) * sweep;
        }
    }
    let r_out = ((w.min(h) / 2.0) - 12.0).clamp(10.0, 120.0);
    let r_in = if m.kind == ChartKind::Donut { r_out * 0.66 } else { 0.0 };
    let (cx, cy) = (w / 2.0, h / 2.0);
    st.frame.set(Frame { cx, cy, r_in, r_out, ..Frame::default() });
    let hover = match st.hover.get() {
        Some(Hover::Slice(i)) => Some(i),
        _ => None,
    };
    // The empty track under a sweeping or empty chart.
    if slices.is_empty() || sweep < 1.0 {
        cr.new_path();
        cr.arc(cx, cy, r_out, 0.0, std::f64::consts::TAU);
        if r_in > 0.0 {
            cr.new_sub_path();
            cr.arc_negative(cx, cy, r_in, std::f64::consts::TAU, 0.0);
        }
        set_source(cr, &pal.ink, 0.05);
        let _ = cr.fill();
    }
    for (k, s) in slices.iter().enumerate() {
        let grow = if hover == Some(k) { 6.0 } else { 0.0 };
        let (ro, ri) = (r_out + grow, r_in);
        cr.new_path();
        if slices.len() == 1 && sweep >= 1.0 {
            cr.arc(cx, cy, ro, 0.0, std::f64::consts::TAU);
            if ri > 0.0 {
                cr.new_sub_path();
                cr.arc_negative(cx, cy, ri, std::f64::consts::TAU, 0.0);
            }
        } else {
            cr.arc(cx, cy, ro, s.start, s.end);
            if ri > 0.0 {
                cr.arc_negative(cx, cy, ri, s.end, s.start);
            } else {
                cr.line_to(cx, cy);
            }
            cr.close_path();
        }
        set_source(cr, &pal.chart(s.row), if hover.is_some() && hover != Some(k) { 0.45 } else { 1.0 });
        let _ = cr.fill_preserve();
        // A gap between slices in the card's color.
        set_source(cr, &pal.canvas(), 1.0);
        cr.set_line_width(if slices.len() > 1 { 3.0 } else { 0.0 });
        cr.set_line_join(cairo::LineJoin::Round);
        let _ = cr.stroke();
    }
    if m.kind == ChartKind::Donut {
        // The total of the final values, big in the middle, with the series name under it.
        let total: f64 = m.values.first().map(|v| v.iter().flatten().filter(|v| **v > 0.0).sum()).unwrap_or(0.0);
        let mut big = small_layout(area, &center_total(total), 2.1, pango::Weight::Bold);
        if text_size(&big).0 > 2.0 * r_in - 18.0 {
            big = small_layout(area, &format_compact(total), 2.1, pango::Weight::Bold);
        }
        let (bw, bh) = text_size(&big);
        let caption = match m.series.first() {
            Some(s) if m.series.len() == 1 => format!("Total {}", s.to_lowercase()),
            _ => "Total".into(),
        };
        let cap = small_layout(area, &caption, 0.92, pango::Weight::Normal);
        cap.set_width(((2.0 * r_in - 20.0).max(20.0) * pango::SCALE as f64) as i32);
        cap.set_ellipsize(pango::EllipsizeMode::End);
        cap.set_alignment(pango::Alignment::Center);
        let (_, th) = text_size(&cap);
        let cw = cap.width() as f64 / pango::SCALE as f64;
        let top = cy - (bh + th + 2.0) / 2.0;
        set_source(cr, &pal.ink, 1.0);
        show(cr, &big, cx - bw / 2.0, top);
        set_source(cr, &pal.muted(), 1.0);
        show(cr, &cap, cx - cw / 2.0, top + bh + 2.0);
    }
    if let Some(k) = hover
        && sweep >= 1.0
    {
        let s = slices[k];
        let mid = (s.start + s.end) / 2.0;
        let anchor = (cx + mid.cos() * (r_in + r_out) / 2.0, cy + mid.sin() * (r_in + r_out) / 2.0);
        let value = if m.percent {
            cm::format_percent(s.share)
        } else {
            format!("{} · {}", format_grouped(s.value, 2), cm::format_percent(s.share))
        };
        let lines = vec![(pal.chart(s.row), m.series.first().cloned().unwrap_or_default(), value)];
        tooltip(area, cr, pal, w, h, anchor, &m.labels[s.row], &lines);
    }
}

/// A tooltip card near `anchor`, kept inside the drawing: a soft two-layer shadow, the
/// category as a heading, one row per series with a color dot and a right-aligned value.
#[allow(clippy::too_many_arguments)]
fn tooltip(
    area: &DataArea,
    cr: &cairo::Context,
    pal: &Palette,
    w: f64,
    h: f64,
    anchor: (f64, f64),
    title: &str,
    lines: &[(gtk::gdk::RGBA, String, String)],
) {
    let t = small_layout(area, title, 0.95, pango::Weight::Bold);
    let rows: Vec<(pango::Layout, pango::Layout)> = lines
        .iter()
        .map(|(_, name, value)| {
            (
                small_layout(area, name, 0.9, pango::Weight::Normal),
                small_layout(area, value, 0.92, pango::Weight::Semibold),
            )
        })
        .collect();
    let (tw, th) = text_size(&t);
    let row_h = rows.iter().map(|(a, b)| text_size(a).1.max(text_size(b).1)).fold(0.0, f64::max).max(14.0);
    let name_w = rows.iter().map(|(a, _)| text_size(a).0).fold(0.0, f64::max);
    let val_w = rows.iter().map(|(_, b)| text_size(b).0).fold(0.0, f64::max);
    let pad = 12.0;
    let row_gap = 4.0;
    let box_w = (tw.max(16.0 + name_w + 20.0 + val_w) + 2.0 * pad).min(w - 4.0);
    let box_h = th + 8.0 + rows.len() as f64 * (row_h + row_gap) - row_gap + 2.0 * pad;
    let mut x = anchor.0 + 16.0;
    if x + box_w > w - 2.0 {
        x = anchor.0 - 16.0 - box_w;
    }
    let x = x.clamp(2.0, (w - box_w - 2.0).max(2.0));
    let y = (anchor.1 - box_h / 2.0).clamp(2.0, (h - box_h - 2.0).max(2.0));
    let shadow = if pal.dark { 0.32 } else { 0.07 };
    for (dy, spread, a) in [(6.0, 3.0, shadow * 0.6), (2.0, 0.5, shadow)] {
        rounded_rect(cr, x - spread, y + dy - spread, box_w + 2.0 * spread, box_h + 2.0 * spread, 12.0 + spread);
        cr.set_source_rgba(0.0, 0.0, 0.0, a);
        let _ = cr.fill();
    }
    rounded_rect(cr, x, y, box_w, box_h, 10.0);
    set_source(cr, &pal.canvas(), 1.0);
    let _ = cr.fill_preserve();
    set_source(cr, &pal.ink, if pal.dark { 0.16 } else { 0.1 });
    cr.set_line_width(1.0);
    let _ = cr.stroke();
    set_source(cr, &pal.ink, 1.0);
    show(cr, &t, x + pad, y + pad);
    let mut ry = y + pad + th + 8.0;
    for ((color, _, _), (name, value)) in lines.iter().zip(&rows) {
        cr.new_path();
        cr.arc(x + pad + 4.5, ry + row_h / 2.0, 4.5, 0.0, std::f64::consts::TAU);
        set_source(cr, color, 1.0);
        let _ = cr.fill();
        set_source(cr, &pal.muted(), 1.0);
        show(cr, name, x + pad + 16.0, ry);
        set_source(cr, &pal.ink, 1.0);
        show(cr, value, x + box_w - pad - text_size(value).0, ry);
        ry += row_h + row_gap;
    }
}

/// The hover target under a pointer position (pure apart from the stored frame).
fn hit(st: &ChartState, x: f64, y: f64) -> Option<Hover> {
    let m = st.model.borrow();
    if m.is_empty() {
        return None;
    }
    let f = st.frame.get();
    match m.kind {
        ChartKind::Pie | ChartKind::Donut => {
            let slices = cm::pie_slices(m.values.first().map(Vec::as_slice).unwrap_or(&[]));
            cm::slice_at(&slices, x - f.cx, y - f.cy, f.r_in, f.r_out + 5.0).map(Hover::Slice)
        }
        ChartKind::Scatter => {
            let (lo, hi) = m.y_extent_data();
            let h = f.plot_h + f.plot_y + 30.0;
            let yt = cm::nice_ticks(lo, hi, ((h / 48.0).round() as usize).clamp(2, 8));
            let (xa, xb) = m.x_extent();
            let xt = cm::nice_ticks(xa, xb, ((f.plot_w / 90.0).round() as usize).clamp(2, 8));
            let xs = Linear { d0: xt.min, d1: xt.max, r0: f.plot_x + 6.0, r1: f.plot_x + f.plot_w - 6.0 };
            let ys = Linear { d0: yt.min, d1: yt.max, r0: f.plot_y + f.plot_h, r1: f.plot_y };
            let mut pts = Vec::new();
            for (s, series) in m.values.iter().enumerate() {
                for (r, v) in series.iter().enumerate() {
                    if let (Some(px), Some(py)) = (m.xs[r], v) {
                        pts.push((s * 1_000_000 + r, xs.map(px), ys.map(*py)));
                    }
                }
            }
            cm::nearest(&pts, x, y, 14.0).map(|id| Hover::Point { series: id / 1_000_000, row: id % 1_000_000 })
        }
        kind => {
            if y < f.plot_y - 4.0 || y > f.plot_y + f.plot_h + 4.0 {
                return None;
            }
            let points = matches!(kind, ChartKind::Line | ChartKind::Area);
            cm::category_at(x, f.plot_x, f.plot_w, m.rows(), points).map(Hover::Category)
        }
    }
}

/// Moves the keyboard highlight by `delta` (wrapping).
fn step_hover(st: &ChartState, delta: i32) {
    let m = st.model.borrow();
    if m.is_empty() {
        return;
    }
    let (count, make): (usize, Box<dyn Fn(usize) -> Hover>) = match m.kind {
        ChartKind::Pie | ChartKind::Donut => {
            (cm::pie_slices(m.values.first().map(Vec::as_slice).unwrap_or(&[])).len(), Box::new(Hover::Slice))
        }
        ChartKind::Scatter => (m.rows(), Box::new(|r| Hover::Point { series: 0, row: r })),
        _ => (m.rows(), Box::new(Hover::Category)),
    };
    if count == 0 {
        return;
    }
    let cur = match st.hover.get() {
        Some(Hover::Category(i) | Hover::Slice(i) | Hover::Point { row: i, .. }) => i as i32,
        None => {
            if delta > 0 {
                -1
            } else {
                count as i32
            }
        }
    };
    let next = (cur + delta).rem_euclid(count as i32) as usize;
    st.hover.set(Some(make(next)));
}

/// `Chart` factory.
pub struct ChartFactory;

struct Parts {
    area: DataArea,
    legend: gtk::FlowBox,
    toggle: gtk::ToggleButton,
    revealer: gtk::Revealer,
}

fn parts(widget: &gtk::Widget) -> Option<Parts> {
    let area = widget.first_child()?.downcast::<DataArea>().ok()?;
    let footer = area.next_sibling()?;
    let legend = footer.first_child()?.downcast::<gtk::FlowBox>().ok()?;
    let toggle = legend.next_sibling()?.downcast::<gtk::ToggleButton>().ok()?;
    let revealer = footer.next_sibling()?.downcast::<gtk::Revealer>().ok()?;
    Some(Parts { area, legend, toggle, revealer })
}

/// A round color dot. The color is read from the view's palette at draw time, so the legend
/// follows theme switches like the drawing does.
fn swatch(index: usize) -> gtk::Widget {
    let d = gtk::DrawingArea::new();
    d.set_content_width(10);
    d.set_content_height(10);
    d.set_valign(gtk::Align::Center);
    d.set_draw_func(move |d, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        cr.arc(w / 2.0, h / 2.0, w.min(h) / 2.0, 0.0, std::f64::consts::TAU);
        set_source(cr, &Palette::of(d).chart(index), 1.0);
        let _ = cr.fill();
    });
    d.upcast()
}

/// Legend chips: a dot, the series (or slice) name and, for pies and donuts, the value.
fn fill_legend(legend: &gtk::FlowBox, m: &ChartModel) {
    while let Some(c) = legend.first_child() {
        legend.remove(&c);
    }
    let items: Vec<(usize, String, Option<String>)> = if m.kind.is_radial() {
        let values = m.values.first().cloned().unwrap_or_default();
        let total: f64 = values.iter().flatten().filter(|v| **v > 0.0).sum();
        (0..m.rows())
            .map(|r| {
                let value = match values[r] {
                    Some(v) if m.percent && total > 0.0 && v > 0.0 => cm::format_percent(v / total),
                    Some(v) => format_grouped(v, 2),
                    None => "–".into(),
                };
                (r, m.labels[r].clone(), Some(value))
            })
            .collect()
    } else if m.series.len() > 1 {
        m.series.iter().enumerate().map(|(i, s)| (i, s.clone(), None)).collect()
    } else {
        Vec::new()
    };
    legend.set_visible(!items.is_empty() && !m.is_empty());
    for (index, name, value) in items.into_iter().take(200) {
        let chip = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        chip.add_css_class("openui-chart-legend-chip");
        chip.set_halign(gtk::Align::Start);
        chip.append(&swatch(index));
        let l = gtk::Label::new(Some(&name));
        l.add_css_class("openui-chart-legend-label");
        l.set_ellipsize(pango::EllipsizeMode::End);
        l.set_max_width_chars(28);
        chip.append(&l);
        if let Some(v) = value {
            let vl = gtk::Label::new(Some(&v));
            vl.add_css_class("openui-chart-legend-value");
            chip.append(&vl);
        }
        legend.append(&chip);
    }
}

fn fill_table(revealer: &gtk::Revealer, m: &ChartModel) {
    let (head, rows) = m.table();
    let grid = gtk::Grid::new();
    grid.add_css_class("openui-chart-table");
    grid.set_column_spacing(16);
    grid.set_row_spacing(4);
    for (c, h) in head.iter().enumerate() {
        let l = gtk::Label::new(Some(h));
        l.add_css_class("openui-chart-table-head");
        l.set_xalign(if c == 0 { 0.0 } else { 1.0 });
        grid.attach(&l, c as i32, 0, 1, 1);
    }
    for (r, row) in rows.iter().enumerate().take(1_000) {
        for (c, v) in row.iter().enumerate() {
            let l = gtk::Label::new(Some(v));
            l.set_xalign(if c == 0 { 0.0 } else { 1.0 });
            crate::widgets::set_selectable(&l, false);
            grid.attach(&l, c as i32, r as i32 + 1, 1, 1);
        }
    }
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
    scroller.set_propagate_natural_height(true);
    scroller.set_child(Some(&grid));
    revealer.set_child(Some(&scroller));
}

/// Whether chart motion runs for `widget`: the desktop's `gtk-enable-animations`.
fn motion_enabled(widget: &impl IsA<gtk::Widget>) -> bool {
    widget.as_ref().settings().is_gtk_enable_animations()
}

/// Starts (or restarts) the motion toward the current model: a grow-in from nothing when the
/// chart had no data, an ease from what is on screen when only the values changed, and no
/// motion when the shape changed or animations are off.
fn start_motion(area: &DataArea, st: &Rc<ChartState>, old: &ChartModel, on_screen: Vec<Vec<Option<f64>>>) {
    let mut mo = st.motion.borrow_mut();
    if let Some(id) = mo.tick.take() {
        id.remove();
    }
    let new = st.model.borrow();
    let same_shape = !old.is_empty()
        && old.kind == new.kind
        && old.values.len() == new.values.len()
        && old.values.iter().zip(&new.values).all(|(a, b)| a.len() == b.len());
    let grow = old.is_empty() && !new.is_empty();
    if !motion_enabled(area) || !(grow || same_shape) {
        st.progress.set(1.0);
        return;
    }
    mo.grow = grow;
    mo.from =
        if grow { new.values.iter().map(|s| s.iter().map(|v| v.map(|_| 0.0)).collect()).collect() } else { on_screen };
    mo.duration_us = if grow { GROW_US } else { UPDATE_US };
    mo.start_us = None;
    st.progress.set(0.0);
    let weak = Rc::downgrade(st);
    mo.tick = Some(area.add_tick_callback(move |a, clock| {
        let Some(st) = weak.upgrade() else { return glib::ControlFlow::Break };
        let now = clock.frame_time();
        let (start, duration) = {
            let mut mo = st.motion.borrow_mut();
            (*mo.start_us.get_or_insert(now), mo.duration_us.max(1))
        };
        let p = if motion_enabled(a) { ((now - start) as f64 / duration as f64).clamp(0.0, 1.0) } else { 1.0 };
        st.progress.set(p);
        a.queue_draw();
        if p >= 1.0 {
            st.motion.borrow_mut().tick = None;
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    }));
}

fn apply(p: &Parts, st: &Rc<ChartState>, model: ChartModel) {
    let changed = *st.model.borrow() != model;
    p.area.set_content_height(plot_height(&model));
    p.area.update_property(&[gtk::accessible::Property::Label(&model.summary())]);
    let (head, rows) = model.table();
    let mut desc = head.join(", ");
    for r in rows.iter().take(50) {
        desc.push_str("; ");
        desc.push_str(&r.join(", "));
    }
    p.area.update_property(&[gtk::accessible::Property::Description(&desc)]);
    if changed {
        fill_legend(&p.legend, &model);
        // The data toggle takes the free width only when there is no legend to give it to.
        p.toggle.set_hexpand(!p.legend.is_visible());
        fill_table(&p.revealer, &model);
        p.toggle.set_visible(!model.is_empty());
        if st.hover.get().is_some() {
            st.hover.set(None);
        }
        let on_screen = st.shown_values(&st.model.borrow());
        let old = std::mem::replace(&mut *st.model.borrow_mut(), model);
        start_motion(&p.area, st, &old, on_screen);
    }
    p.area.queue_draw();
}

impl ComponentFactory for ChartFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let outer = gtk::Box::new(gtk::Orientation::Vertical, 6);
        outer.add_css_class("openui-chart");
        let area = DataArea::new(gtk::AccessibleRole::Img);
        area.set_hexpand(true);
        area.set_content_width(200);
        area.set_focusable(true);
        let st = Rc::new(ChartState {
            model: RefCell::new(ChartModel::new(ChartKind::Bar, &[], None, None, false, false, None)),
            hover: Cell::new(None),
            pointer: Cell::new(None),
            frame: Cell::new(Frame::default()),
            progress: Cell::new(1.0),
            motion: RefCell::new(Motion::default()),
        });
        area.set_state(st.clone());
        let weak = Rc::downgrade(&st);
        area.set_draw_func(move |a, cr, w, h| {
            if let (Some(st), Some(a)) = (weak.upgrade(), a.downcast_ref::<DataArea>()) {
                draw(a, cr, w as f64, h as f64, &st);
            }
        });
        let motion = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(&st);
        motion.connect_motion(move |c, x, y| {
            let Some(st) = weak.upgrade() else { return };
            st.pointer.set(Some((x, y)));
            let h = hit(&st, x, y);
            if st.hover.get() != h {
                st.hover.set(h);
                if let Some(w) = c.widget() {
                    w.queue_draw();
                }
            }
        });
        let weak = Rc::downgrade(&st);
        motion.connect_leave(move |c| {
            if let Some(st) = weak.upgrade() {
                st.pointer.set(None);
                if st.hover.replace(None).is_some()
                    && let Some(w) = c.widget()
                {
                    w.queue_draw();
                }
            }
        });
        area.add_controller(motion);
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(&st);
        keys.connect_key_pressed(move |c, key, _, _| {
            let Some(st) = weak.upgrade() else { return glib::Propagation::Proceed };
            let handled = match key {
                gtk::gdk::Key::Right | gtk::gdk::Key::Down => {
                    step_hover(&st, 1);
                    true
                }
                gtk::gdk::Key::Left | gtk::gdk::Key::Up => {
                    step_hover(&st, -1);
                    true
                }
                gtk::gdk::Key::Escape => st.hover.replace(None).is_some(),
                _ => false,
            };
            if handled {
                if let Some(w) = c.widget() {
                    w.queue_draw();
                }
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        area.add_controller(keys);
        outer.append(&area);

        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let legend = gtk::FlowBox::new();
        legend.set_selection_mode(gtk::SelectionMode::None);
        legend.set_hexpand(true);
        legend.set_max_children_per_line(12);
        legend.set_row_spacing(6);
        legend.set_column_spacing(8);
        legend.set_homogeneous(false);
        legend.set_valign(gtk::Align::Start);
        legend.add_css_class("openui-chart-legend");
        footer.append(&legend);
        let toggle = gtk::ToggleButton::with_label("Show data");
        toggle.set_hexpand(true);
        toggle.add_css_class("flat");
        toggle.add_css_class("openui-chart-data-toggle");
        toggle.set_valign(gtk::Align::Start);
        toggle.set_halign(gtk::Align::End);
        footer.append(&toggle);
        outer.append(&footer);
        let revealer = gtk::Revealer::new();
        revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
        outer.append(&revealer);
        let rv = revealer.clone();
        toggle.connect_toggled(move |t| {
            rv.set_reveal_child(t.is_active());
            t.set_label(if t.is_active() { "Hide data" } else { "Show data" });
        });
        let p = Parts { area, legend, toggle, revealer };
        // Force the first fill even though the empty default model may equal the new one.
        fill_legend(&p.legend, &st.model.borrow());
        fill_table(&p.revealer, &st.model.borrow());
        apply(&p, &st, model_of(node));
        p.toggle.set_visible(!st.model.borrow().is_empty());
        outer.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(p) = parts(widget) else { return UpdateOutcome::Replace };
        let Some(st) = p.area.state::<ChartState>() else { return UpdateOutcome::Replace };
        apply(&p, &st, model_of(new));
        UpdateOutcome::Updated
    }
}

/// Test hooks: the state behind a chart widget.
pub fn chart_state(widget: &gtk::Widget) -> Option<Rc<ChartState>> {
    parts(widget)?.area.state::<ChartState>()
}

/// Test hook: hover the target under (x, y) in the drawing's coordinates.
pub fn hover_at(widget: &gtk::Widget, x: f64, y: f64) -> Option<Hover> {
    let p = parts(widget)?;
    let st = p.area.state::<ChartState>()?;
    let h = hit(&st, x, y);
    st.hover.set(h);
    p.area.queue_draw();
    h
}

/// Test hook: jumps any running chart motion to its end (the final frame draws next).
pub fn finish_motion(widget: &gtk::Widget) -> Option<f64> {
    let p = parts(widget)?;
    let st = p.area.state::<ChartState>()?;
    if let Some(id) = st.motion.borrow_mut().tick.take() {
        id.remove();
    }
    let before = st.progress.replace(1.0);
    p.area.queue_draw();
    Some(before)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn donut_center_and_value_labels() {
        assert_eq!(center_total(2797.0), "2,797");
        assert_eq!(center_total(14_478_735.0), "14.5M");
        assert_eq!(center_total(3_000_000.0), "3M");
        assert_eq!(center_total(2.4e9), "2.4B");
        assert_eq!(center_total(42.26), "42.3");
        assert_eq!(value_label(8100.0, 25_000.0), "8.1K");
        assert_eq!(value_label(12_400.0, 25_000.0), "12K");
        assert_eq!(value_label(912.0, 1000.0), "912");
        assert_eq!(value_label(-3.12, 7.5), "-3.1");
    }
}
