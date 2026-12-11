//! `OpenUiLayout`: the SDK's own GTK container for `Col`, `Row`, `Box`, `Card`, `Grid` and the
//! `Carousel` track.
//!
//! `GtkBox` has no wrapping, no `justify: between`, no percentage widths and no grow factors;
//! `GtkFlowBox`/`GtkGrid` would need child wrappers or re-attaching children on resize (which
//! loses focus). This widget measures and allocates its children itself (height-for-width), so
//! a responsive change is only a new allocation: no child is ever removed or re-added.
//!
//! Modes:
//! - [`Mode::Flex`]: a CSS-flexbox subset. Main axis row or column, `gap` (or the upstream
//!   "article" flow spacing when no gap is given), cross-axis `align`, main-axis `justify`
//!   (`between` included), `wrap` for rows, grow factors (a child `Box`'s `flex`, a `Spacer`,
//!   or a child that computes `hexpand`), shrinking toward each child's minimum, and child
//!   widths in px or percent of the content box.
//! - [`Mode::Grid`]: equal columns (1-12); with `min_child` the column count drops so no
//!   column is narrower (upstream `repeat(auto-fill, minmax(...))`). Rows take the tallest
//!   cell; cells stretch.
//! - [`Mode::Track`]: a horizontal strip of fixed-width items (the Carousel).
//!
//! Padding is part of the layout (not CSS) so a prop can set it exactly; CSS borders and
//! backgrounds still come from the stylesheet.

use std::cell::{Cell, RefCell};

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use super::style::Length;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    #[default]
    Stretch,
}

impl Align {
    pub(crate) fn parse(s: Option<&str>) -> Option<Self> {
        Some(match s? {
            "start" => Align::Start,
            "center" => Align::Center,
            "end" => Align::End,
            "stretch" => Align::Stretch,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    Between,
}

impl Justify {
    pub(crate) fn parse(s: Option<&str>) -> Option<Self> {
        Some(match s? {
            "start" => Justify::Start,
            "center" => Justify::Center,
            "end" => Justify::End,
            "between" => Justify::Between,
            _ => return None,
        })
    }
}

/// Spacing between children when a flex container has no explicit gap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flow {
    /// Upstream "article" spacing: 24px between page-level blocks, 12px when nested in
    /// another flow container, tighter after titles (see `flow_gap`).
    #[default]
    Article,
    /// Inside a Card: 12px blocks, with the card-title/subtitle pairing.
    Card,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Flex {
    pub row: bool,
    /// `None` → flow spacing.
    pub gap: Option<f64>,
    pub flow: Flow,
    pub align: Align,
    pub justify: Justify,
    pub wrap: bool,
}

impl Default for Flex {
    fn default() -> Self {
        Self { row: false, gap: None, flow: Flow::Article, align: Align::Stretch, justify: Justify::Start, wrap: false }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    Flex(Flex),
    Grid { columns: u32, min_child: Option<f64>, gap: f64 },
    Track { item_width: f64, gap: f64 },
}

impl Default for Mode {
    fn default() -> Self {
        Mode::Flex(Flex::default())
    }
}

/// How this widget sizes itself inside a parent `OpenUiLayout` (a `Box`'s width, height and
/// flex props).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelfSize {
    pub flex: Option<f64>,
    pub width: Option<Length>,
    pub height: Option<Length>,
}

/// Padding: explicit, or the card default (20px, 16px for a card inside a card).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Padding {
    #[default]
    None,
    Px(f64),
    CardDefault,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct OpenUiLayout {
        pub mode: RefCell<Mode>,
        pub self_size: Cell<SelfSize>,
        pub padding: Cell<Padding>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for OpenUiLayout {
        const NAME: &'static str = "OpenUiLayout";
        type Type = super::OpenUiLayout;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("openui-layout");
            klass.set_accessible_role(gtk::AccessibleRole::Group);
        }
    }

    impl ObjectImpl for OpenUiLayout {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for OpenUiLayout {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn compute_expand(&self, hexpand: &mut bool, vexpand: &mut bool) {
            // Like a CSS box, children do not make this container grow; only its own flex does
            // (set explicitly with set_hexpand/set_vexpand).
            *hexpand = false;
            *vexpand = false;
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let (min, nat) = self.obj().measure_content(orientation, for_size);
            (min.max(0), nat.max(min).max(0), -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            self.obj().allocate_content(width, height);
        }
    }
}

glib::wrapper! {
    pub struct OpenUiLayout(ObjectSubclass<imp::OpenUiLayout>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

fn round(v: f64) -> i32 {
    v.round() as i32
}

/// Measured sizes of one child along one axis.
#[derive(Clone, Copy, Debug)]
struct Size {
    min: f64,
    nat: f64,
}

fn measure(w: &gtk::Widget, o: gtk::Orientation, for_size: i32) -> Size {
    let (min, nat, _, _) = w.measure(o, for_size);
    Size { min: min as f64, nat: nat.max(min) as f64 }
}

/// What kind of block a child is, for flow spacing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Title,
    SmallTitle,
    Text,
    Caption,
    Other,
}

fn kind_of(w: &gtk::Widget) -> Kind {
    if w.has_css_class("openui-title") {
        if w.has_css_class("openui-size-sm") || w.has_css_class("openui-size-md") {
            Kind::SmallTitle
        } else {
            Kind::Title
        }
    } else if w.has_css_class("openui-text") {
        Kind::Text
    } else if w.has_css_class("openui-caption") {
        Kind::Caption
    } else {
        Kind::Other
    }
}

impl OpenUiLayout {
    pub(crate) fn new(mode: Mode) -> Self {
        let w: Self = glib::Object::new();
        w.imp().mode.replace(mode);
        w
    }

    pub(crate) fn mode(&self) -> Mode {
        self.imp().mode.borrow().clone()
    }

    pub(crate) fn set_mode(&self, mode: Mode) {
        if *self.imp().mode.borrow() != mode {
            self.imp().mode.replace(mode);
            self.queue_resize();
        }
    }

    pub(crate) fn self_size(&self) -> SelfSize {
        self.imp().self_size.get()
    }

    pub(crate) fn set_self_size(&self, s: SelfSize) {
        if self.imp().self_size.get() != s {
            self.imp().self_size.set(s);
            if let Some(Length::Px(px)) = s.width {
                self.set_width_request(round(px));
            } else {
                self.set_width_request(-1);
            }
            if let Some(Length::Px(px)) = s.height {
                self.set_height_request(round(px));
            } else {
                self.set_height_request(-1);
            }
            if let Some(p) = self.parent() {
                p.queue_resize();
            }
            self.queue_resize();
        }
    }

    pub(crate) fn set_padding(&self, p: Padding) {
        if self.imp().padding.get() != p {
            self.imp().padding.set(p);
            self.queue_resize();
        }
    }

    pub(crate) fn padding_px(&self) -> f64 {
        match self.imp().padding.get() {
            Padding::None => 0.0,
            Padding::Px(p) => p,
            Padding::CardDefault => {
                if self.ancestor_has_class("openui-card") {
                    16.0
                } else {
                    20.0
                }
            }
        }
    }

    fn ancestor_has_class(&self, class: &str) -> bool {
        let mut p = self.parent();
        while let Some(w) = p {
            if w.has_css_class(class) {
                return true;
            }
            if w.has_css_class("openui-view") {
                return false;
            }
            p = w.parent();
        }
        false
    }

    /// Whether a flow ancestor exists (then article spacing tightens to 12px).
    fn nested_in_flow(&self) -> bool {
        let mut p = self.parent();
        while let Some(w) = p {
            if w.has_css_class("openui-view") {
                return false;
            }
            if let Some(l) = w.downcast_ref::<OpenUiLayout>()
                && matches!(&*l.imp().mode.borrow(), Mode::Flex(f) if f.gap.is_none() && !f.row)
            {
                return true;
            }
            p = w.parent();
        }
        false
    }

    fn visible_children(&self) -> Vec<gtk::Widget> {
        let mut out = Vec::new();
        let mut c = self.first_child();
        while let Some(w) = c {
            if w.is_visible() {
                out.push(w.clone());
            }
            c = w.next_sibling();
        }
        out
    }

    /// Gaps between consecutive children of a flex container.
    fn gaps(&self, f: &Flex, children: &[gtk::Widget]) -> Vec<f64> {
        if let Some(g) = f.gap {
            return vec![g; children.len().saturating_sub(1)];
        }
        if f.row {
            return vec![8.0; children.len().saturating_sub(1)];
        }
        let base = match f.flow {
            Flow::Card => 12.0,
            Flow::Article => {
                if self.nested_in_flow() || self.ancestor_has_class("openui-card") {
                    12.0
                } else {
                    24.0
                }
            }
        };
        children
            .windows(2)
            .enumerate()
            .map(|(i, pair)| {
                let (a, b) = (kind_of(&pair[0]), kind_of(&pair[1]));
                match (a, b) {
                    (Kind::SmallTitle, Kind::Text | Kind::Caption) if f.flow == Flow::Card && i == 0 => 2.0,
                    (Kind::Title | Kind::SmallTitle, Kind::Text | Kind::Caption) => 8.0,
                    (Kind::Caption, Kind::Title | Kind::SmallTitle) => 4.0,
                    (Kind::Title | Kind::SmallTitle, _) => 12.0,
                    (Kind::Text, Kind::Text) => 12.0,
                    _ => base,
                }
            })
            .collect()
    }

    /// Grow factor of a child along the main axis.
    fn grow(child: &gtk::Widget, row: bool) -> f64 {
        if child.has_css_class("openui-spacer") {
            return 1.0;
        }
        if let Some(l) = child.downcast_ref::<OpenUiLayout>() {
            if let Some(f) = l.self_size().flex {
                return f.max(0.0);
            }
            return 0.0;
        }
        let o = if row { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical };
        if child.compute_expand(o) { 1.0 } else { 0.0 }
    }

    /// Main-axis basis of a child in a row (`avail` = content width).
    fn basis(child: &gtk::Widget, size: Size, avail: f64) -> f64 {
        if child.has_css_class("openui-spacer") {
            return size.min;
        }
        if let Some(l) = child.downcast_ref::<OpenUiLayout>() {
            let s = l.self_size();
            if let Some(Length::Percent(p)) = s.width {
                return (p * avail).max(size.min);
            }
            if s.flex.is_some() {
                return size.min;
            }
        }
        size.nat
    }

    /// Distributes `avail` among children of one row line. Returns (x offsets, widths).
    fn distribute_row(&self, f: &Flex, line: &[gtk::Widget], gaps: &[f64], avail: f64) -> (Vec<f64>, Vec<f64>) {
        let sizes: Vec<Size> = line.iter().map(|c| measure(c, gtk::Orientation::Horizontal, -1)).collect();
        let mut widths: Vec<f64> = line.iter().zip(&sizes).map(|(c, s)| Self::basis(c, *s, avail)).collect();
        let gap_sum: f64 = gaps.iter().sum();
        let free = avail - widths.iter().sum::<f64>() - gap_sum;
        let mut lead = 0.0;
        let mut between_extra = 0.0;
        if free >= 0.0 {
            let grows: Vec<f64> = line.iter().map(|c| Self::grow(c, true)).collect();
            let total: f64 = grows.iter().sum();
            if total > 0.0 {
                for (w, g) in widths.iter_mut().zip(&grows) {
                    *w += free * g / total;
                }
            } else {
                match f.justify {
                    Justify::Start => {}
                    Justify::Center => lead = free / 2.0,
                    Justify::End => lead = free,
                    Justify::Between => {
                        if line.len() > 1 {
                            between_extra = free / (line.len() - 1) as f64;
                        } else {
                            lead = 0.0;
                        }
                    }
                }
            }
        } else {
            // Shrink toward minimums, in proportion to how far each can shrink.
            let room: Vec<f64> = widths.iter().zip(&sizes).map(|(w, s)| (w - s.min).max(0.0)).collect();
            let total: f64 = room.iter().sum();
            if total > 0.0 {
                let ratio = (-free / total).min(1.0);
                for (w, r) in widths.iter_mut().zip(&room) {
                    *w -= r * ratio;
                }
            }
        }
        let mut xs = Vec::with_capacity(line.len());
        let mut x = lead;
        for (i, w) in widths.iter().enumerate() {
            xs.push(x);
            x += w;
            if i < gaps.len() {
                x += gaps[i] + between_extra;
            }
        }
        (xs, widths)
    }

    /// Breaks children into lines for a wrapping row.
    fn lines(&self, children: &[gtk::Widget], gap: f64, avail: f64) -> Vec<Vec<gtk::Widget>> {
        let mut lines: Vec<Vec<gtk::Widget>> = Vec::new();
        let mut cur: Vec<gtk::Widget> = Vec::new();
        let mut used = 0.0;
        for c in children {
            let s = measure(c, gtk::Orientation::Horizontal, -1);
            let w = Self::basis(c, s, avail).min(avail.max(s.min));
            let need = if cur.is_empty() { w } else { used + gap + w };
            if !cur.is_empty() && need > avail + 0.5 {
                lines.push(std::mem::take(&mut cur));
                used = w;
            } else {
                used = need;
            }
            cur.push(c.clone());
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
        lines
    }

    fn row_line_height(line: &[gtk::Widget], widths: &[f64]) -> Size {
        let mut out = Size { min: 0.0, nat: 0.0 };
        for (c, w) in line.iter().zip(widths) {
            let s = measure(c, gtk::Orientation::Vertical, round(*w).max(0));
            out.min = out.min.max(s.min);
            out.nat = out.nat.max(s.nat);
        }
        out
    }

    /// Width a column gives a child.
    fn col_child_width(f: &Flex, child: &gtk::Widget, avail: f64) -> f64 {
        let s = measure(child, gtk::Orientation::Horizontal, -1);
        if let Some(l) = child.downcast_ref::<OpenUiLayout>()
            && let Some(Length::Percent(p)) = l.self_size().width
        {
            return (p * avail).max(s.min);
        }
        let stretch = f.align == Align::Stretch && child.halign() == gtk::Align::Fill;
        if stretch { avail.max(s.min) } else { s.nat.min(avail).max(s.min) }
    }

    fn grid_columns(columns: u32, min_child: Option<f64>, gap: f64, avail: f64) -> usize {
        let columns = columns.clamp(1, 12) as usize;
        match min_child {
            Some(m) if m > 0.0 => {
                let fit = ((avail + gap) / (m + gap)).floor().max(1.0) as usize;
                fit.min(columns)
            }
            _ => columns,
        }
    }

    pub(crate) fn measure_content(&self, o: gtk::Orientation, for_size: i32) -> (i32, i32) {
        let pad = self.padding_px();
        let children = self.visible_children();
        let mode = self.mode();
        let horizontal = o == gtk::Orientation::Horizontal;
        let inner_for = if for_size >= 0 { (for_size as f64 - 2.0 * pad).max(0.0) } else { -1.0 };
        let (min, nat) = match &mode {
            Mode::Flex(f) => {
                let gaps = self.gaps(f, &children);
                let gap_sum: f64 = gaps.iter().sum();
                match (f.row, horizontal) {
                    (true, true) => {
                        let sizes: Vec<Size> =
                            children.iter().map(|c| measure(c, gtk::Orientation::Horizontal, -1)).collect();
                        let nat = sizes.iter().map(|s| s.nat).sum::<f64>() + gap_sum;
                        let min = if f.wrap {
                            sizes.iter().map(|s| s.min).fold(0.0, f64::max)
                        } else {
                            sizes.iter().map(|s| s.min).sum::<f64>() + gap_sum
                        };
                        (min, nat)
                    }
                    (true, false) => {
                        if inner_for < 0.0 {
                            let sizes: Vec<Size> =
                                children.iter().map(|c| measure(c, gtk::Orientation::Vertical, -1)).collect();
                            (
                                sizes.iter().map(|s| s.min).fold(0.0, f64::max),
                                sizes.iter().map(|s| s.nat).fold(0.0, f64::max),
                            )
                        } else if f.wrap {
                            let gap = f.gap.unwrap_or(8.0);
                            let lines = self.lines(&children, gap, inner_for);
                            let mut total = Size { min: 0.0, nat: 0.0 };
                            for (i, line) in lines.iter().enumerate() {
                                let lg = vec![gap; line.len().saturating_sub(1)];
                                let (_, widths) = self.distribute_row(f, line, &lg, inner_for);
                                let h = Self::row_line_height(line, &widths);
                                let g = if i > 0 { gap } else { 0.0 };
                                total.min += h.min + g;
                                total.nat += h.nat + g;
                            }
                            (total.min, total.nat)
                        } else {
                            let (_, widths) = self.distribute_row(f, &children, &gaps, inner_for);
                            let h = Self::row_line_height(&children, &widths);
                            (h.min, h.nat)
                        }
                    }
                    (false, true) => {
                        let sizes: Vec<Size> =
                            children.iter().map(|c| measure(c, gtk::Orientation::Horizontal, -1)).collect();
                        (
                            sizes.iter().map(|s| s.min).fold(0.0, f64::max),
                            sizes.iter().map(|s| s.nat).fold(0.0, f64::max),
                        )
                    }
                    (false, false) => {
                        let mut min = gap_sum;
                        let mut nat = gap_sum;
                        for c in &children {
                            let w = if inner_for >= 0.0 { round(Self::col_child_width(f, c, inner_for)) } else { -1 };
                            let s = measure(c, gtk::Orientation::Vertical, w);
                            min += s.min;
                            nat += s.nat;
                        }
                        (min, nat)
                    }
                }
            }
            Mode::Grid { columns, min_child, gap } => {
                let sizes: Vec<Size> = children.iter().map(|c| measure(c, gtk::Orientation::Horizontal, -1)).collect();
                if horizontal {
                    let max_min = sizes.iter().map(|s| s.min).fold(0.0, f64::max);
                    let max_nat = sizes.iter().map(|s| s.nat).fold(0.0, f64::max);
                    let cols = (*columns).clamp(1, 12) as f64;
                    let min_cols = if min_child.is_some() { 1.0 } else { cols };
                    let min = max_min * min_cols + gap * (min_cols - 1.0);
                    let nat_cell = max_nat.max(min_child.unwrap_or(0.0));
                    (min, nat_cell * cols + gap * (cols - 1.0))
                } else {
                    let avail = if inner_for >= 0.0 {
                        inner_for
                    } else {
                        let cols = (*columns).clamp(1, 12) as f64;
                        sizes.iter().map(|s| s.nat).fold(0.0, f64::max) * cols + gap * (cols - 1.0)
                    };
                    let n = Self::grid_columns(*columns, *min_child, *gap, avail);
                    let col_w = ((avail - gap * (n as f64 - 1.0)) / n as f64).max(0.0);
                    let mut min = 0.0;
                    let mut nat = 0.0;
                    for (r, row) in children.chunks(n).enumerate() {
                        let h = Self::row_line_height(row, &vec![col_w; row.len()]);
                        let g = if r > 0 { *gap } else { 0.0 };
                        min += h.min + g;
                        nat += h.nat + g;
                    }
                    (min, nat)
                }
            }
            Mode::Track { item_width, gap } => {
                let n = children.len() as f64;
                if horizontal {
                    let w = n * item_width + gap * (n - 1.0).max(0.0);
                    (w, w)
                } else {
                    let h = Self::row_line_height(&children, &vec![*item_width; children.len()]);
                    (h.min, h.nat)
                }
            }
        };
        (round(min + 2.0 * pad), round(nat + 2.0 * pad))
    }

    pub(crate) fn allocate_content(&self, width: i32, height: i32) {
        let pad = self.padding_px();
        let (ox, oy) = (pad, pad);
        let avail_w = (width as f64 - 2.0 * pad).max(0.0);
        let avail_h = (height as f64 - 2.0 * pad).max(0.0);
        let children = self.visible_children();
        // Right-to-left locales mirror rows, alignment and grids (M5). The carousel track keeps
        // its order: its scrolling and snapping work in track coordinates.
        let rtl = self.direction() == gtk::TextDirection::Rtl && !matches!(self.mode(), Mode::Track { .. });
        let place = |c: &gtk::Widget, x: f64, y: f64, w: f64, h: f64| {
            let (mut x0, y0) = (round(ox + x), round(oy + y));
            let (mut x1, y1) = (round(ox + x + w), round(oy + y + h));
            if rtl {
                (x0, x1) = (width - x1, width - x0);
            }
            c.size_allocate(&gtk::Allocation::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0)), -1);
        };
        match self.mode() {
            Mode::Flex(f) if f.row => {
                let gap = f.gap.unwrap_or(8.0);
                let lines = if f.wrap { self.lines(&children, gap, avail_w) } else { vec![children.clone()] };
                let single = lines.len() == 1;
                let mut y = 0.0;
                for line in &lines {
                    let gaps = if f.wrap { vec![gap; line.len().saturating_sub(1)] } else { self.gaps(&f, line) };
                    let (xs, widths) = self.distribute_row(&f, line, &gaps, avail_w);
                    let lh = Self::row_line_height(line, &widths);
                    let line_h = if single { avail_h.max(lh.min) } else { lh.nat };
                    for ((c, x), w) in line.iter().zip(&xs).zip(&widths) {
                        let s = measure(c, gtk::Orientation::Vertical, round(*w).max(0));
                        let own = match c.valign() {
                            gtk::Align::Start => Some(Align::Start),
                            gtk::Align::Center => Some(Align::Center),
                            gtk::Align::End => Some(Align::End),
                            _ => None,
                        };
                        // A child's own alignment (a Badge is `align-self: start`) only
                        // applies where the container stretches.
                        let align = if f.align == Align::Stretch { own.unwrap_or(f.align) } else { f.align };
                        let h = if align == Align::Stretch { line_h } else { s.nat.min(line_h).max(s.min) };
                        let dy = match align {
                            Align::Start | Align::Stretch => 0.0,
                            Align::Center => ((line_h - h) / 2.0).max(0.0),
                            Align::End => (line_h - h).max(0.0),
                        };
                        place(c, *x, y + dy, *w, h);
                    }
                    y += line_h + gap;
                }
            }
            Mode::Flex(f) => {
                let gaps = self.gaps(&f, &children);
                let widths: Vec<f64> = children.iter().map(|c| Self::col_child_width(&f, c, avail_w)).collect();
                let sizes: Vec<Size> = children
                    .iter()
                    .zip(&widths)
                    .map(|(c, w)| measure(c, gtk::Orientation::Vertical, round(*w).max(0)))
                    .collect();
                let mut heights: Vec<f64> = sizes.iter().map(|s| s.nat).collect();
                let free = avail_h - heights.iter().sum::<f64>() - gaps.iter().sum::<f64>();
                let mut lead = 0.0;
                let mut between_extra = 0.0;
                if free > 0.0 {
                    let grows: Vec<f64> = children.iter().map(|c| Self::grow(c, false)).collect();
                    let total: f64 = grows.iter().sum();
                    if total > 0.0 {
                        for (h, g) in heights.iter_mut().zip(&grows) {
                            *h += free * g / total;
                        }
                    } else {
                        match f.justify {
                            Justify::Start => {}
                            Justify::Center => lead = free / 2.0,
                            Justify::End => lead = free,
                            Justify::Between if children.len() > 1 => {
                                between_extra = free / (children.len() - 1) as f64
                            }
                            Justify::Between => {}
                        }
                    }
                } else if free < 0.0 {
                    let room: Vec<f64> = heights.iter().zip(&sizes).map(|(h, s)| (h - s.min).max(0.0)).collect();
                    let total: f64 = room.iter().sum();
                    if total > 0.0 {
                        let ratio = (-free / total).min(1.0);
                        for (h, r) in heights.iter_mut().zip(&room) {
                            *h -= r * ratio;
                        }
                    }
                }
                let mut y = lead;
                for (i, c) in children.iter().enumerate() {
                    let w = widths[i];
                    let own = match c.halign() {
                        gtk::Align::Start => Some(Align::Start),
                        gtk::Align::Center => Some(Align::Center),
                        gtk::Align::End => Some(Align::End),
                        _ => None,
                    };
                    let align = if f.align == Align::Stretch { own.unwrap_or(f.align) } else { f.align };
                    let x = match align {
                        Align::Start | Align::Stretch => 0.0,
                        Align::Center => ((avail_w - w) / 2.0).max(0.0),
                        Align::End => (avail_w - w).max(0.0),
                    };
                    place(c, x, y, w, heights[i]);
                    y += heights[i];
                    if i < gaps.len() {
                        y += gaps[i] + between_extra;
                    }
                }
            }
            Mode::Grid { columns, min_child, gap } => {
                let n = Self::grid_columns(columns, min_child, gap, avail_w);
                let col_w = ((avail_w - gap * (n as f64 - 1.0)) / n as f64).max(0.0);
                let mut y = 0.0;
                for row in children.chunks(n) {
                    let h = Self::row_line_height(row, &vec![col_w; row.len()]).nat;
                    for (i, c) in row.iter().enumerate() {
                        place(c, i as f64 * (col_w + gap), y, col_w, h);
                    }
                    y += h + gap;
                }
            }
            Mode::Track { item_width, gap } => {
                for (i, c) in children.iter().enumerate() {
                    let s = measure(c, gtk::Orientation::Horizontal, -1);
                    place(c, i as f64 * (item_width + gap), 0.0, item_width.max(s.min), avail_h);
                }
            }
        }
    }
}
