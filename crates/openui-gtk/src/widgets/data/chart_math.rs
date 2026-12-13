//! Pure chart math (no GTK): the data model upstream `lib/Chart` derives from rows (category
//! key, series keys), scales and nice ticks, diverging stacks, pie slices, label thinning,
//! number formats, hit testing and the accessible text/table alternative. The Cairo drawing in
//! `chart.rs` only maps these numbers to pixels.

use indexmap::IndexMap;

use super::paint::format_grouped;
use crate::node::PropValue;

/// `Chart(type, ...)`. An unknown type draws a bar chart, as upstream's fallthrough does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Area,
    Pie,
    Donut,
    Scatter,
}

impl ChartKind {
    pub fn parse(s: Option<&str>) -> ChartKind {
        match s {
            Some("line") => ChartKind::Line,
            Some("area") => ChartKind::Area,
            Some("pie") => ChartKind::Pie,
            Some("donut") => ChartKind::Donut,
            Some("scatter") => ChartKind::Scatter,
            _ => ChartKind::Bar,
        }
    }

    pub fn is_radial(self) -> bool {
        matches!(self, ChartKind::Pie | ChartKind::Donut)
    }

    pub fn name(self) -> &'static str {
        match self {
            ChartKind::Bar => "Bar chart",
            ChartKind::Line => "Line chart",
            ChartKind::Area => "Area chart",
            ChartKind::Pie => "Pie chart",
            ChartKind::Donut => "Donut chart",
            ChartKind::Scatter => "Scatter chart",
        }
    }
}

/// One data cell.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Num(f64),
    Text(String),
    Missing,
}

impl Cell {
    fn of(v: &PropValue) -> Cell {
        match v {
            PropValue::Number(n) if n.is_finite() => Cell::Num(*n),
            PropValue::String(s) => Cell::Text(s.clone()),
            PropValue::Bool(b) => Cell::Text(b.to_string()),
            PropValue::Binding { value, .. } => match value {
                serde_json::Value::Number(n) => n.as_f64().map_or(Cell::Missing, Cell::Num),
                serde_json::Value::String(s) => Cell::Text(s.clone()),
                _ => Cell::Missing,
            },
            _ => Cell::Missing,
        }
    }

    fn label(&self) -> String {
        match self {
            Cell::Num(n) => crate::node::format_number(*n),
            Cell::Text(s) => s.clone(),
            Cell::Missing => String::new(),
        }
    }
}

/// Rows of a `data` prop: objects only (upstream `rowsOf`), keys in order.
pub fn rows_of(data: Option<&PropValue>) -> Vec<IndexMap<String, Cell>> {
    let Some(PropValue::List(items)) = data else { return Vec::new() };
    items
        .iter()
        .filter_map(|r| match r {
            PropValue::Map(m) => Some(m.iter().map(|(k, v)| (k.clone(), Cell::of(v))).collect()),
            _ => None,
        })
        .collect()
}

/// How a line or area joins its points. Intelligent UI charts are always `Monotone`; the
/// default library's `LineChart`/`AreaChart` `variant` picks one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Curve {
    /// Monotone cubic (upstream `natural`/`monotone`): smooth, never overshoots.
    #[default]
    Monotone,
    /// Straight segments.
    Linear,
    /// Horizontal then vertical steps (step after).
    Step,
}

impl Curve {
    pub fn parse(s: Option<&str>) -> Curve {
        match s {
            Some("linear") => Curve::Linear,
            Some("step") => Curve::Step,
            _ => Curve::Monotone,
        }
    }
}

/// Everything a chart draws, derived from its props.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartModel {
    pub kind: ChartKind,
    pub category: String,
    pub series: Vec<String>,
    /// The category label of each row.
    pub labels: Vec<String>,
    /// `[series][row]`; `None` where the row has no number for that series (missing data).
    pub values: Vec<Vec<Option<f64>>>,
    /// The numeric category of each row (scatter x).
    pub xs: Vec<Option<f64>>,
    pub stacked: bool,
    pub percent: bool,
    pub height: Option<f64>,
    pub curve: Curve,
}

impl ChartModel {
    /// Builds the model like upstream: `x` defaults to the first text column of the first row
    /// (else its first key); `series` to every other number column of the first row.
    pub fn new(
        kind: ChartKind,
        rows: &[IndexMap<String, Cell>],
        x: Option<&str>,
        series: Option<Vec<String>>,
        percent: bool,
        stacked: bool,
        height: Option<f64>,
    ) -> ChartModel {
        let first = rows.first();
        let category = match x.filter(|x| !x.is_empty()) {
            Some(x) => x.to_string(),
            None => first
                .and_then(|r| {
                    r.iter()
                        .find(|(_, v)| matches!(v, Cell::Text(_)))
                        .map(|(k, _)| k.clone())
                        .or_else(|| r.keys().next().cloned())
                })
                .unwrap_or_default(),
        };
        let series = match series.filter(|s| !s.is_empty()) {
            Some(s) => s,
            None => first
                .map(|r| {
                    r.iter()
                        .filter(|(k, v)| *k != &category && matches!(v, Cell::Num(_)))
                        .map(|(k, _)| k.clone())
                        .collect()
                })
                .unwrap_or_default(),
        };
        let labels = rows.iter().map(|r| r.get(&category).map(Cell::label).unwrap_or_default()).collect();
        let values = series
            .iter()
            .map(|s| rows.iter().map(|r| if let Some(Cell::Num(n)) = r.get(s) { Some(*n) } else { None }).collect())
            .collect();
        let xs = rows
            .iter()
            .map(|r| match r.get(&category) {
                Some(Cell::Num(n)) => Some(*n),
                Some(Cell::Text(t)) => t.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
                _ => None,
            })
            .collect();
        ChartModel {
            kind,
            category,
            series,
            labels,
            values,
            xs,
            stacked: stacked && matches!(kind, ChartKind::Bar | ChartKind::Area),
            percent,
            height: height.filter(|h| h.is_finite() && *h > 0.0).map(|h| h.min(2_000.0)),
            curve: Curve::Monotone,
        }
    }

    pub fn rows(&self) -> usize {
        self.labels.len()
    }

    /// Nothing to plot: no rows, no category or no series with a number.
    pub fn is_empty(&self) -> bool {
        self.rows() == 0 || self.category.is_empty() || !self.values.iter().flatten().any(Option::is_some)
    }

    /// Lowest and highest value the y axis must show: zero baseline included, stacks summed
    /// per sign (diverging), missing values ignored.
    pub fn value_extent(&self) -> (f64, f64) {
        let (mut lo, mut hi) = (0.0f64, 0.0f64);
        if self.stacked {
            for (y0, y1) in stack(&self.values).iter().flatten() {
                lo = lo.min(*y0);
                hi = hi.max(*y1);
            }
        } else {
            for v in self.values.iter().flatten().flatten() {
                lo = lo.min(*v);
                hi = hi.max(*v);
            }
        }
        (lo, hi)
    }

    /// Scatter x extent (data only, no forced zero).
    pub fn x_extent(&self) -> (f64, f64) {
        let xs: Vec<f64> = self.xs.iter().flatten().copied().collect();
        let lo = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if lo.is_finite() { (lo, hi) } else { (0.0, 1.0) }
    }

    /// Scatter y extent (data only).
    pub fn y_extent_data(&self) -> (f64, f64) {
        let ys: Vec<f64> = self.values.iter().flatten().flatten().copied().collect();
        let lo = ys.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if lo.is_finite() { (lo, hi) } else { (0.0, 1.0) }
    }

    /// Text for screen readers.
    pub fn summary(&self) -> String {
        if self.is_empty() {
            return format!("{}: no data", self.kind.name());
        }
        let n = self.rows();
        let what = if self.kind.is_radial() {
            format!("{} slices of {}", n, self.series.first().cloned().unwrap_or_default())
        } else {
            format!(
                "{} series ({}) over {} {}",
                self.series.len(),
                self.series.join(", "),
                n,
                if n == 1 { "point" } else { "points" }
            )
        };
        let vals: Vec<f64> = self.values.iter().flatten().flatten().copied().collect();
        let lo = vals.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let stacked = if self.stacked { ", stacked" } else { "" };
        format!(
            "{}{stacked}: {what}; values from {} to {}",
            self.kind.name(),
            format_grouped(lo, 2),
            format_grouped(hi, 2)
        )
    }

    /// The data as a table: header, then one row per data row (the accessible alternative).
    pub fn table(&self) -> (Vec<String>, Vec<Vec<String>>) {
        let mut head = vec![self.category.clone()];
        head.extend(self.series.iter().cloned());
        let total = self.values.first().map(|v| v.iter().flatten().filter(|v| **v > 0.0).sum::<f64>()).unwrap_or(0.0);
        if self.kind.is_radial() {
            head.push("Share".into());
        }
        let rows = (0..self.rows())
            .map(|r| {
                let mut row = vec![self.labels[r].clone()];
                for s in &self.values {
                    row.push(s[r].map_or_else(|| "–".to_string(), |v| format_grouped(v, 2)));
                }
                if self.kind.is_radial() {
                    let v = self.values.first().and_then(|s| s[r]).unwrap_or(0.0);
                    row.push(if total > 0.0 && v > 0.0 { format_percent(v / total) } else { "–".into() });
                }
                row
            })
            .collect();
        (head, rows)
    }
}

/// Diverging stack: positive values pile up from zero, negative ones down from zero.
/// Returns `[series][row] (y0, y1)` with `y0 <= y1`; missing values are empty (0 height).
pub fn stack(values: &[Vec<Option<f64>>]) -> Vec<Vec<(f64, f64)>> {
    let rows = values.first().map_or(0, Vec::len);
    let mut out = vec![Vec::with_capacity(rows); values.len()];
    for r in 0..rows {
        let (mut pos, mut neg) = (0.0, 0.0);
        for (s, series) in values.iter().enumerate() {
            let v = series.get(r).copied().flatten().unwrap_or(0.0);
            if v >= 0.0 {
                out[s].push((pos, pos + v));
                pos += v;
            } else {
                out[s].push((neg + v, neg));
                neg += v;
            }
        }
    }
    out
}

/// Nice axis ticks covering `lo..hi`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ticks {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub values: Vec<f64>,
}

/// About `target` ticks on 1/2/2.5/5 × 10^k steps; the domain is widened to whole steps.
pub fn nice_ticks(lo: f64, hi: f64, target: usize) -> Ticks {
    let (mut lo, mut hi) = (lo.min(hi), lo.max(hi));
    if !lo.is_finite() || !hi.is_finite() {
        (lo, hi) = (0.0, 1.0);
    }
    if (hi - lo).abs() < 1e-12 {
        if lo == 0.0 {
            hi = 1.0;
        } else {
            let pad = lo.abs() * 0.1;
            lo -= pad;
            hi += pad;
        }
    }
    let raw = (hi - lo) / target.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let step = mag
        * if norm <= 1.0 {
            1.0
        } else if norm <= 2.0 {
            2.0
        } else if norm <= 2.5 {
            2.5
        } else if norm <= 5.0 {
            5.0
        } else {
            10.0
        };
    let min = (lo / step + 1e-9).floor() * step;
    let max = (hi / step - 1e-9).ceil() * step;
    let n = ((max - min) / step).round() as usize;
    let decimals = decimals_for(step) + 2;
    let values = (0..=n.min(1_000)).map(|i| round_dp(min + i as f64 * step, decimals)).collect();
    Ticks { min: round_dp(min, decimals), max: round_dp(max, decimals), step, values }
}

fn round_dp(v: f64, dp: usize) -> f64 {
    let p = 10f64.powi(dp.min(15) as i32);
    let r = (v * p).round() / p;
    if r == 0.0 { 0.0 } else { r }
}

/// Fraction digits needed to print multiples of `step`.
pub fn decimals_for(step: f64) -> usize {
    if step <= 0.0 || !step.is_finite() {
        return 0;
    }
    let mut d = 0;
    while d < 10 && ((step * 10f64.powi(d as i32)).round() - step * 10f64.powi(d as i32)).abs() > 1e-9 {
        d += 1;
    }
    d
}

/// An axis tick label. When the axis reaches 10,000 every tick is compact (`12.5K`), with as
/// many decimals as the step needs so neighbouring ticks never print the same; else plain
/// en-US grouping with the step's decimals.
pub fn tick_label(v: f64, step: f64, axis_max: f64) -> String {
    if axis_max >= 10_000.0 {
        let (unit, suffix) = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")]
            .into_iter()
            .find(|(u, _)| axis_max >= *u)
            .unwrap_or((1e3, "K"));
        if v == 0.0 {
            return "0".into();
        }
        let d = decimals_for(step / unit).min(3);
        return format!("{}{suffix}", format_grouped(v / unit, d));
    }
    format_grouped(v, decimals_for(step))
}

/// A share as a percent with at most one decimal ("33.3%").
pub fn format_percent(share: f64) -> String {
    format!("{}%", format_grouped(share * 100.0, 1))
}

/// A linear map from a domain to a pixel range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Linear {
    pub d0: f64,
    pub d1: f64,
    pub r0: f64,
    pub r1: f64,
}

impl Linear {
    pub fn map(&self, v: f64) -> f64 {
        if (self.d1 - self.d0).abs() < 1e-300 {
            return (self.r0 + self.r1) / 2.0;
        }
        self.r0 + (v - self.d0) / (self.d1 - self.d0) * (self.r1 - self.r0)
    }
}

/// Band layout of `n` categories across `width` px from `x0` (bars).
pub fn band(x0: f64, width: f64, n: usize, i: usize) -> (f64, f64) {
    let w = width / n.max(1) as f64;
    (x0 + w * i as f64, w)
}

/// Point layout of `n` categories (lines, areas): first and last at the edges' insets.
pub fn point_x(x0: f64, width: f64, n: usize, i: usize) -> f64 {
    if n <= 1 {
        return x0 + width / 2.0;
    }
    let inset = (width / n as f64 / 2.0).min(24.0);
    x0 + inset + (width - 2.0 * inset) * i as f64 / (n - 1) as f64
}

/// The category under `x` for a band or point layout.
pub fn category_at(x: f64, x0: f64, width: f64, n: usize, points: bool) -> Option<usize> {
    if n == 0 || x < x0 - 1.0 || x > x0 + width + 1.0 {
        return None;
    }
    if points {
        (0..n).min_by(|a, b| {
            let da = (point_x(x0, width, n, *a) - x).abs();
            let db = (point_x(x0, width, n, *b) - x).abs();
            da.total_cmp(&db)
        })
    } else {
        Some((((x - x0) / width * n as f64).floor().max(0.0) as usize).min(n - 1))
    }
}

/// Show every k-th category label so labels of `max_label` px never overlap in `slot` px.
pub fn label_stride(slot: f64, max_label: f64) -> usize {
    if slot <= 0.0 {
        return 1;
    }
    ((max_label + 6.0) / slot).ceil().max(1.0) as usize
}

/// A pie slice: angles in radians from 12 o'clock, clockwise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    pub row: usize,
    pub start: f64,
    pub end: f64,
    pub value: f64,
    pub share: f64,
}

/// Slices of the positive values (zero, negative and missing values get none).
pub fn pie_slices(values: &[Option<f64>]) -> Vec<Slice> {
    let total: f64 = values.iter().flatten().filter(|v| **v > 0.0).sum();
    if total <= 0.0 {
        return Vec::new();
    }
    let mut a = -std::f64::consts::FRAC_PI_2;
    let mut out = Vec::new();
    for (row, v) in values.iter().enumerate() {
        let Some(v) = v.filter(|v| *v > 0.0) else { continue };
        let share = v / total;
        let end = a + share * std::f64::consts::TAU;
        out.push(Slice { row, start: a, end, value: v, share });
        a = end;
    }
    out
}

/// The slice under a point at (`dx`, `dy`) from the center.
pub fn slice_at(slices: &[Slice], dx: f64, dy: f64, r_in: f64, r_out: f64) -> Option<usize> {
    let d = (dx * dx + dy * dy).sqrt();
    if d < r_in || d > r_out {
        return None;
    }
    let tau = std::f64::consts::TAU;
    let mut ang = dy.atan2(dx);
    while ang < -std::f64::consts::FRAC_PI_2 {
        ang += tau;
    }
    slices.iter().position(|s| ang >= s.start && ang < s.end)
}

/// The nearest point within `max` px.
pub fn nearest(points: &[(usize, f64, f64)], x: f64, y: f64, max: f64) -> Option<usize> {
    points
        .iter()
        .map(|(i, px, py)| (*i, ((px - x).powi(2) + (py - y).powi(2)).sqrt()))
        .filter(|(_, d)| *d <= max)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Tangents of a monotone cubic through `pts` (sorted by x), as d3's `curveMonotoneX`
/// (Steffen's method): the curve never overshoots a data point, so a value series that only
/// rises (or holds) is drawn rising (or flat) between its points too.
pub fn monotone_tangents(pts: &[(f64, f64)]) -> Vec<f64> {
    let n = pts.len();
    if n < 2 {
        return vec![0.0; n];
    }
    let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
    let secant = |i: usize| {
        let h = pts[i + 1].0 - pts[i].0;
        if h.abs() < 1e-12 { 0.0 } else { (pts[i + 1].1 - pts[i].1) / h }
    };
    let mut t = vec![0.0; n];
    for (i, ti) in t.iter_mut().enumerate().take(n - 1).skip(1) {
        let (h0, h1) = (pts[i].0 - pts[i - 1].0, pts[i + 1].0 - pts[i].0);
        let (s0, s1) = (secant(i - 1), secant(i));
        let p = if h0 + h1 > 1e-12 { (s0 * h1 + s1 * h0) / (h0 + h1) } else { 0.0 };
        let v = (sign(s0) + sign(s1)) * s0.abs().min(s1.abs()).min(0.5 * p.abs());
        *ti = if v.is_finite() { v } else { 0.0 };
    }
    // Ends: the one-sided three-point estimate, as d3 does.
    let end = |h: f64, s: f64, inner: f64| if h.abs() < 1e-12 { inner } else { (3.0 * s - inner) / 2.0 };
    t[0] = if n == 2 { secant(0) } else { end(pts[1].0 - pts[0].0, secant(0), t[1]) };
    t[n - 1] = if n == 2 { secant(0) } else { end(pts[n - 1].0 - pts[n - 2].0, secant(n - 2), t[n - 2]) };
    t
}

/// Cubic Bézier segments `(c1, c2, end)` of the monotone curve through `pts` (the curve
/// starts at `pts[0]`). Two points give a straight segment.
pub fn monotone_segments(pts: &[(f64, f64)]) -> Vec<[(f64, f64); 3]> {
    let t = monotone_tangents(pts);
    pts.windows(2)
        .enumerate()
        .map(|(i, w)| {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            let dx = (x1 - x0) / 3.0;
            [(x0 + dx, y0 + dx * t[i]), (x1 - dx, y1 - dx * t[i + 1]), (x1, y1)]
        })
        .collect()
}

/// A point on a cubic Bézier at `u` in 0..=1.
#[cfg(test)]
pub fn bezier_at(p0: (f64, f64), seg: &[(f64, f64); 3], u: f64) -> (f64, f64) {
    let v = 1.0 - u;
    let (a, b, c, d) = (v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u);
    (a * p0.0 + b * seg[0].0 + c * seg[1].0 + d * seg[2].0, a * p0.1 + b * seg[0].1 + c * seg[1].1 + d * seg[2].1)
}

/// Where a bar's value label goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LabelPlace {
    /// Above the bar's value end (below it for a negative bar), label top at `y`.
    Outside(f64),
    /// Inside the bar near its value end, label top at `y` (drawn in a contrasting color).
    Inside(f64),
    /// No room: no label.
    Hidden,
}

/// Places a `lw`×`lh` value label on a bar spanning `bar_top`..`bar_bottom` (pixels, top <
/// bottom) of width `bar_w` in a slot `slot_w` wide, inside a plot from `plot_top` to
/// `plot_bottom`. The label goes outside the bar's value end when it fits there and is no
/// wider than the slot, else inside when the bar is big enough, else nowhere.
#[allow(clippy::too_many_arguments)]
pub fn bar_label_place(
    lw: f64,
    lh: f64,
    bar_w: f64,
    slot_w: f64,
    bar_top: f64,
    bar_bottom: f64,
    negative: bool,
    plot_top: f64,
    plot_bottom: f64,
) -> LabelPlace {
    const GAP: f64 = 4.0;
    if lw > slot_w - 2.0 || lh <= 0.0 {
        return LabelPlace::Hidden;
    }
    if negative {
        if bar_bottom + GAP + lh <= plot_bottom {
            return LabelPlace::Outside(bar_bottom + GAP);
        }
    } else if bar_top - GAP - lh >= plot_top {
        return LabelPlace::Outside(bar_top - GAP - lh);
    }
    if lw <= bar_w - 6.0 && bar_bottom - bar_top >= lh + 2.0 * GAP {
        return LabelPlace::Inside(if negative { bar_bottom - GAP - lh } else { bar_top + GAP });
    }
    LabelPlace::Hidden
}

/// Ease-out cubic for chart motion (`p` clamped to 0..=1).
pub fn ease_out(p: f64) -> f64 {
    let p = p.clamp(0.0, 1.0);
    1.0 - (1.0 - p).powi(3)
}

/// Values between `from` and `to` at progress `k` (0..=1). Shapes that differ, and values
/// missing on either side, take `to` directly.
pub fn lerp_values(from: &[Vec<Option<f64>>], to: &[Vec<Option<f64>>], k: f64) -> Vec<Vec<Option<f64>>> {
    to.iter()
        .enumerate()
        .map(|(s, series)| {
            series
                .iter()
                .enumerate()
                .map(|(i, v)| match (from.get(s).and_then(|f| f.get(i)).copied().flatten(), v) {
                    (Some(a), Some(b)) => Some(a + (b - a) * k),
                    (_, b) => *b,
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(json: serde_json::Value) -> Vec<IndexMap<String, Cell>> {
        fn pv(v: &serde_json::Value) -> PropValue {
            match v {
                serde_json::Value::Number(n) => PropValue::Number(n.as_f64().unwrap()),
                serde_json::Value::String(s) => PropValue::String(s.clone()),
                serde_json::Value::Object(m) => PropValue::Map(m.iter().map(|(k, v)| (k.clone(), pv(v))).collect()),
                serde_json::Value::Array(a) => PropValue::List(a.iter().map(pv).collect()),
                serde_json::Value::Bool(b) => PropValue::Bool(*b),
                serde_json::Value::Null => PropValue::Null,
            }
        }
        rows_of(Some(&pv(&json)))
    }

    #[test]
    fn defaults_follow_upstream_category_and_series() {
        let r = rows(serde_json::json!([
            {"month": "Jan", "revenue": 10, "cost": 4, "note": "x"},
            {"month": "Feb", "revenue": 12, "cost": "n/a"},
            "not a row",
        ]));
        let m = ChartModel::new(ChartKind::Bar, &r, None, None, false, false, None);
        assert_eq!(m.category, "month");
        assert_eq!(m.series, vec!["revenue", "cost"]);
        assert_eq!(m.labels, vec!["Jan", "Feb"]);
        assert_eq!(m.values[1], vec![Some(4.0), None], "a non-number is missing, not zero");
        // Only numbers: the first key is the category.
        let r = rows(serde_json::json!([{"x": 1, "y": 2}, {"x": 2, "y": 4}]));
        let m = ChartModel::new(ChartKind::Scatter, &r, None, None, false, false, None);
        assert_eq!((m.category.as_str(), m.series.clone()), ("x", vec!["y".to_string()]));
        assert_eq!(m.xs, vec![Some(1.0), Some(2.0)]);
        // Explicit x/series win; stacked only for bar and area.
        let m = ChartModel::new(ChartKind::Line, &r, Some("y"), Some(vec!["x".into()]), false, true, Some(-5.0));
        assert_eq!((m.category.as_str(), m.series.len(), m.stacked, m.height), ("y", 1, false, None));
        assert!(ChartModel::new(ChartKind::Bar, &[], None, None, false, false, None).is_empty());
        assert_eq!(ChartKind::parse(Some("radar")), ChartKind::Bar);
    }

    #[test]
    fn extents_include_zero_and_stack_by_sign() {
        let r = rows(serde_json::json!([
            {"k": "a", "p": 5, "q": -3},
            {"k": "b", "p": 2, "q": 4},
        ]));
        let m = ChartModel::new(ChartKind::Bar, &r, None, None, false, false, None);
        assert_eq!(m.value_extent(), (-3.0, 5.0));
        let m = ChartModel::new(ChartKind::Bar, &r, None, None, false, true, None);
        assert_eq!(m.value_extent(), (-3.0, 6.0));
        assert_eq!(stack(&m.values), vec![vec![(0.0, 5.0), (0.0, 2.0)], vec![(-3.0, 0.0), (2.0, 6.0)]]);
        let all_pos = rows(serde_json::json!([{"k": "a", "v": 50}, {"k": "b", "v": 70}]));
        let m = ChartModel::new(ChartKind::Line, &all_pos, None, None, false, false, None);
        assert_eq!(m.value_extent(), (0.0, 70.0), "zero baseline");
    }

    #[test]
    fn nice_ticks_cover_the_domain() {
        let t = nice_ticks(0.0, 70.0, 5);
        assert_eq!((t.min, t.max, t.step), (0.0, 80.0, 20.0));
        assert_eq!(t.values, vec![0.0, 20.0, 40.0, 60.0, 80.0]);
        let t = nice_ticks(-3.0, 6.0, 5);
        assert_eq!((t.min, t.max, t.step), (-4.0, 6.0, 2.0));
        let t = nice_ticks(0.0, 0.0, 5);
        assert_eq!((t.min, t.max), (0.0, 1.0));
        let t = nice_ticks(0.1, 0.35, 5);
        assert_eq!(t.step, 0.05);
        assert_eq!(t.values.first(), Some(&0.1));
        assert_eq!(t.values.last(), Some(&0.35));
        let t = nice_ticks(0.0, 1_234_567.0, 4);
        assert_eq!(t.step, 500_000.0);
        assert_eq!(tick_label(1_000_000.0, t.step, 1_500_000.0), "1M");
        assert_eq!(tick_label(500_000.0, t.step, 1_500_000.0), "0.5M");
        assert_eq!(tick_label(0.25, 0.05, 0.35), "0.25");
        assert_eq!(tick_label(1500.0, 500.0, 2000.0), "1,500");
        assert_eq!(tick_label(5000.0, 5000.0, 25_000.0), "5K");
        assert_eq!(tick_label(12_500.0, 2500.0, 25_000.0), "12.5K");
        assert_eq!(tick_label(-7500.0, 2500.0, 10_000.0), "-7.5K");
        assert_eq!(tick_label(0.0, 2500.0, 10_000.0), "0");
        let t = nice_ticks(5.0, 5.0, 5);
        assert!(t.min <= 4.5 && t.max >= 5.5);
    }

    #[test]
    fn pie_slices_skip_non_positive_and_hit_test() {
        let s = pie_slices(&[Some(1.0), Some(0.0), None, Some(-2.0), Some(3.0)]);
        assert_eq!(s.len(), 2);
        assert_eq!((s[0].row, s[1].row), (0, 4));
        assert!((s[0].share - 0.25).abs() < 1e-12);
        assert!((s[1].end - (1.5 * std::f64::consts::PI)).abs() < 1e-9, "ends back at 12 o'clock");
        // A point straight right (3 o'clock) is in the first quarter → slice 0.
        assert_eq!(slice_at(&s, 50.0, -1.0, 0.0, 100.0), Some(0));
        // Straight left (9 o'clock) is in slice 1.
        assert_eq!(slice_at(&s, -50.0, 0.0, 0.0, 100.0), Some(1));
        assert_eq!(slice_at(&s, 5.0, 0.0, 30.0, 100.0), None, "donut hole");
        assert_eq!(format_percent(1.0 / 3.0), "33.3%");
        assert!(pie_slices(&[Some(0.0)]).is_empty());
    }

    #[test]
    fn layout_helpers() {
        assert_eq!(band(10.0, 100.0, 4, 1), (35.0, 25.0));
        assert_eq!(point_x(0.0, 100.0, 1, 0), 50.0);
        assert_eq!(point_x(0.0, 100.0, 2, 0), 24.0);
        assert_eq!(point_x(0.0, 100.0, 2, 1), 76.0);
        assert_eq!(category_at(36.0, 10.0, 100.0, 4, false), Some(1));
        assert_eq!(category_at(500.0, 10.0, 100.0, 4, false), None);
        assert_eq!(category_at(70.0, 0.0, 100.0, 2, true), Some(1));
        assert_eq!(label_stride(20.0, 50.0), 3);
        assert_eq!(label_stride(100.0, 50.0), 1);
        assert_eq!(nearest(&[(0, 0.0, 0.0), (1, 10.0, 0.0)], 8.0, 1.0, 5.0), Some(1));
        assert_eq!(nearest(&[(0, 0.0, 0.0)], 80.0, 1.0, 5.0), None);
        let lin = Linear { d0: -4.0, d1: 6.0, r0: 100.0, r1: 0.0 };
        assert_eq!(lin.map(0.0), 60.0);
    }

    #[test]
    fn accessible_summary_and_table() {
        let r = rows(serde_json::json!([{"m": "Jan", "v": 1200.5}, {"m": "Feb"}]));
        let m = ChartModel::new(ChartKind::Line, &r, None, None, false, false, None);
        assert_eq!(m.summary(), "Line chart: 1 series (v) over 2 points; values from 1,200.5 to 1,200.5");
        let (head, body) = m.table();
        assert_eq!(head, vec!["m", "v"]);
        assert_eq!(body, vec![vec!["Jan", "1,200.5"], vec!["Feb", "–"]]);
        let r = rows(serde_json::json!([{"f": "A", "n": 1}, {"f": "B", "n": 3}]));
        let m = ChartModel::new(ChartKind::Pie, &r, None, None, true, false, None);
        assert_eq!(m.table().1[1], vec!["B", "3", "75%"]);
        assert_eq!(ChartModel::new(ChartKind::Pie, &[], None, None, true, false, None).summary(), "Pie chart: no data");
    }

    #[test]
    fn monotone_curves_never_overshoot() {
        // Rising data with a plateau and a sharp jump: every segment stays inside its
        // endpoints' y range, and a rising (or flat) run is drawn rising (or flat).
        let pts: Vec<(f64, f64)> = [10.0, 12.0, 12.0, 40.0, 41.0, 90.0, 20.0, 20.0, 5.0]
            .iter()
            .enumerate()
            .map(|(i, y)| (i as f64 * 30.0, *y))
            .collect();
        let segs = monotone_segments(&pts);
        assert_eq!(segs.len(), pts.len() - 1);
        for (i, seg) in segs.iter().enumerate() {
            let (p0, p1) = (pts[i], pts[i + 1]);
            let (lo, hi) = (p0.1.min(p1.1), p0.1.max(p1.1));
            let mut prev = p0;
            for k in 1..=64 {
                let p = bezier_at(p0, seg, k as f64 / 64.0);
                assert!(p.1 >= lo - 1e-9 && p.1 <= hi + 1e-9, "segment {i} leaves [{lo}, {hi}] at {p:?}");
                assert!(p.0 >= prev.0 - 1e-9, "x goes backwards in segment {i}");
                if p1.1 > p0.1 {
                    assert!(p.1 >= prev.1 - 1e-9, "rising segment {i} dips at {p:?}");
                } else if p1.1 < p0.1 {
                    assert!(p.1 <= prev.1 + 1e-9, "falling segment {i} rises at {p:?}");
                } else {
                    assert!((p.1 - p0.1).abs() < 1e-9, "flat segment {i} bends at {p:?}");
                }
                prev = p;
            }
            assert_eq!(bezier_at(p0, seg, 1.0), p1);
        }
        // Local extremes get a flat tangent; two points are a straight line.
        let t = monotone_tangents(&pts);
        assert_eq!(t[5], 0.0);
        assert_eq!(monotone_tangents(&[(0.0, 0.0), (10.0, 5.0)]), vec![0.5, 0.5]);
        assert!(monotone_segments(&[(0.0, 1.0)]).is_empty());
    }

    #[test]
    fn bar_value_labels_go_outside_inside_or_nowhere() {
        // Room above a short bar: outside, 4 px above its top.
        assert_eq!(
            bar_label_place(30.0, 14.0, 40.0, 60.0, 100.0, 200.0, false, 10.0, 200.0),
            LabelPlace::Outside(82.0)
        );
        // A bar touching the plot top: inside, 4 px below its top.
        assert_eq!(bar_label_place(30.0, 14.0, 40.0, 60.0, 12.0, 200.0, false, 10.0, 200.0), LabelPlace::Inside(16.0));
        // Too narrow for the label inside and no room above: hidden.
        assert_eq!(bar_label_place(30.0, 14.0, 20.0, 60.0, 12.0, 200.0, false, 10.0, 200.0), LabelPlace::Hidden);
        // A label wider than its slot never shows (it would overlap the neighbour).
        assert_eq!(bar_label_place(70.0, 14.0, 40.0, 60.0, 100.0, 200.0, false, 10.0, 200.0), LabelPlace::Hidden);
        // Negative bars label below their end.
        assert_eq!(
            bar_label_place(30.0, 14.0, 40.0, 60.0, 100.0, 150.0, true, 10.0, 200.0),
            LabelPlace::Outside(154.0)
        );
        assert_eq!(bar_label_place(30.0, 14.0, 40.0, 60.0, 100.0, 195.0, true, 10.0, 200.0), LabelPlace::Inside(177.0));
        // A bar too short for an inside label at the top: hidden.
        assert_eq!(bar_label_place(30.0, 14.0, 40.0, 60.0, 12.0, 25.0, false, 10.0, 200.0), LabelPlace::Hidden);
    }

    #[test]
    fn motion_interpolates_and_settles() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert_eq!(ease_out(7.0), 1.0);
        assert!(ease_out(0.5) > 0.5);
        let from = vec![vec![Some(0.0), Some(10.0), None]];
        let to = vec![vec![Some(100.0), Some(20.0), Some(5.0)], vec![Some(1.0)]];
        assert_eq!(lerp_values(&from, &to, 0.5), vec![vec![Some(50.0), Some(15.0), Some(5.0)], vec![Some(1.0)]]);
        assert_eq!(lerp_values(&from, &to, 1.0), to);
    }
}
