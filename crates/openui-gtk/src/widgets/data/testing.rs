//! Hooks the GTK integration tests use to reach widget internals (not a stable API; exported
//! as `openui_gtk::__data_testing`, hidden from the docs).

use super::area::DataArea;
use super::chart;
use super::svg::{SvgItem, SvgRoot};

/// Hovers the chart target under (`x`, `y`) in the drawing's coordinates and describes it.
pub fn chart_hover_at(widget: &gtk::Widget, x: f64, y: f64) -> Option<String> {
    chart::hover_at(widget, x, y).map(|h| format!("{h:?}"))
}

/// The accessible summary of a chart widget.
pub fn chart_summary(widget: &gtk::Widget) -> Option<String> {
    chart::chart_state(widget).map(|s| s.model.borrow().summary())
}

/// Category labels and series of a chart widget.
pub fn chart_model(widget: &gtk::Widget) -> Option<(Vec<String>, Vec<String>)> {
    chart::chart_state(widget).map(|s| {
        let m = s.model.borrow();
        (m.labels.clone(), m.series.clone())
    })
}

/// Chart motion progress (1 = settled, the final values are drawn).
pub fn chart_motion_progress(widget: &gtk::Widget) -> Option<f64> {
    chart::chart_state(widget).map(|s| s.motion_progress())
}

/// Jumps a chart's grow-in or update ease to its end; returns the progress it had.
pub fn chart_finish_motion(widget: &gtk::Widget) -> Option<f64> {
    chart::finish_motion(widget)
}

/// The drawing area of a chart widget.
pub fn chart_area(widget: &gtk::Widget) -> Option<gtk::Widget> {
    use gtk::prelude::*;
    widget.first_child().filter(|c| c.is::<DataArea>())
}

/// How many shape widgets an `Svg` (or `G`) widget draws directly.
pub fn svg_items(widget: &gtk::Widget) -> usize {
    use gtk::prelude::*;
    if let Some(area) = widget.first_child()
        && let Some(root) = DataArea::state_of::<SvgRoot>(&area)
    {
        return root.children.borrow().len();
    }
    DataArea::state_of::<SvgItem>(widget).map_or(0, |i| i.children.borrow().len())
}

/// Table internals: (cells built by `setup`, `bind` calls, rows in the model).
pub fn table_stats(widget: &gtk::Widget) -> Option<(usize, usize, u32)> {
    super::table::stats(widget)
}

/// The column view inside a `Table` widget.
pub fn table_view(widget: &gtk::Widget) -> Option<gtk::ColumnView> {
    super::table::column_view(widget)
}

/// Whether table column `c` aligns as numbers.
pub fn table_numeric(widget: &gtk::Widget, c: usize) -> Option<bool> {
    super::table::is_numeric(widget, c)
}

/// Column `col` texts of a table in displayed order.
pub fn table_column(widget: &gtk::Widget, col: usize) -> Option<Vec<String>> {
    super::table::column_texts(widget, col)
}

/// Math internals: (unsupported commands, fallback to source, width, height in px).
pub fn math_info(widget: &gtk::Widget) -> Option<(Vec<String>, bool, f64, f64)> {
    super::math::info(widget)
}

/// Icon: (resolved Lucide name, whether the requested name matched).
pub fn icon_info(widget: &gtk::Widget) -> Option<(&'static str, bool)> {
    super::icon::info(widget)
}

/// Image: (phase as text, decoded size, aspect ratio).
#[allow(clippy::type_complexity)]
pub fn image_info(widget: &gtk::Widget) -> Option<(String, Option<(i32, i32)>, f64)> {
    super::image::info(widget).map(|(p, s, r)| (format!("{p:?}"), s, r))
}

/// Image: the shimmer's frame time (`Some` while it animates) and the brightness (0-255) along
/// the middle row of a `w` x `h` paint, left to right.
pub fn image_shimmer(widget: &gtk::Widget, w: i32, h: i32) -> Option<(Option<i64>, Vec<u8>)> {
    use gtk::prelude::*;
    let area = widget.downcast_ref::<DataArea>()?;
    let st = DataArea::state_of::<super::image::ImageState>(widget)?;
    let mut surface = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, w, h).ok()?;
    {
        let cr = gtk::cairo::Context::new(&surface).ok()?;
        cr.set_source_rgb(0.5, 0.5, 0.5);
        let _ = cr.paint();
        super::image::paint(area, &cr, w as f64, h as f64, &st);
    }
    let stride = surface.stride() as usize;
    let data = surface.data().ok()?;
    let row = &data[stride * (h as usize / 2)..];
    let bright =
        (0..w as usize).map(|x| ((row[x * 4] as u16 + row[x * 4 + 1] as u16 + row[x * 4 + 2] as u16) / 3) as u8);
    Some((st.shimmer_at.get(), bright.collect()))
}

/// Flashcard: (showing the back, front word, back word, hint).
pub fn flashcard_info(widget: &gtk::Widget) -> Option<(bool, String, String, String)> {
    super::play::flashcard_info(widget)
}

/// Celebration: (bursts requested, animating now).
pub fn celebration_info(widget: &gtk::Widget) -> Option<(u32, bool)> {
    let c = gtk::prelude::Cast::downcast_ref::<super::play::Confetti>(widget)?;
    Some((c.bursts(), c.is_bursting()))
}

/// Celebration: count the user as having acted (a click or key press in the window).
pub fn celebration_mark_acted(widget: &gtk::Widget) {
    if let Some(c) = gtk::prelude::Cast::downcast_ref::<super::play::Confetti>(widget) {
        c.mark_acted();
    }
}
