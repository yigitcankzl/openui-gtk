//! `Table(columns, rows)`: a virtualized `GtkColumnView` over a `gio::ListStore` of row
//! objects. Number columns align right (upstream's detection, amounts like `$1.2k` and `45%`
//! included); every column sorts by type (numbers numerically, text case-insensitively, empty
//! cells last in both directions); rows are selectable; text cells render inline Markdown
//! with host-policed links; a cell may be any component, rendered through the registry.
//!
//! Recycling: a cell factory's `setup` builds a box and a label once; `bind` fills it from the
//! row (attaching a component cell's widget, which the reconciler owns); `unbind` detaches that
//! widget and clears the label, so a recycled cell never keeps another row's widget or text;
//! `teardown` drops the box. Component widgets carry their own signal handlers, which act on
//! the node's current props (`NodeHandle`), so a button follows its row through sorting and
//! data reorders. Rows are keyed by the statement key of their first component cell (else
//! their position); a data update whose keys are unchanged edits rows in place and refreshes
//! only the bound cells of changed rows, so focus inside a cell survives.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use super::area::DataBox;
use super::markdown::{inline_markup, web_url};
use super::paint::format_grouped;
use crate::node::{PropValue, RenderNode, WidgetKey};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, UpdateOutcome};
use crate::session::NodeHandle;

/// Most rows a table keeps (the model stays virtualized; this bounds memory).
pub const MAX_ROWS: usize = 100_000;
/// Most columns.
pub const MAX_COLUMNS: usize = 64;

/// One cell's value.
#[derive(Clone, Debug, PartialEq)]
pub enum CellValue {
    Empty,
    Num(f64),
    Text(String),
    Node(WidgetKey),
}

impl CellValue {
    fn of(v: &PropValue) -> CellValue {
        match v {
            PropValue::Null => CellValue::Empty,
            PropValue::Number(n) if n.is_finite() => CellValue::Num(*n),
            PropValue::Number(_) => CellValue::Text(crate::node::format_number(f64::NAN)),
            PropValue::String(s) if s.is_empty() => CellValue::Empty,
            PropValue::String(s) => CellValue::Text(s.clone()),
            PropValue::Bool(b) => CellValue::Text(b.to_string()),
            PropValue::Node(n) => CellValue::Node(n.key.clone()),
            PropValue::Binding { value, .. } => match value {
                serde_json::Value::Null => CellValue::Empty,
                serde_json::Value::Number(n) => n.as_f64().map_or(CellValue::Empty, CellValue::Num),
                serde_json::Value::String(s) if s.is_empty() => CellValue::Empty,
                serde_json::Value::String(s) => CellValue::Text(s.clone()),
                other => CellValue::Text(other.to_string()),
            },
            PropValue::List(items) => {
                CellValue::Text(items.iter().filter_map(PropValue::to_display_text).collect::<Vec<_>>().join(", "))
            }
            PropValue::Map(_) => CellValue::Text("{…}".into()),
            PropValue::Action(_) => CellValue::Empty,
        }
    }
}

/// Upstream `NUMERIC`: numbers and amounts such as "$1,200", "45%", "1.2k", "3bn".
static NUMERIC: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^[-+−]?[$€£¥₹]?\s?\d[\d,]*(\.\d+)?\s?(%|[kKmMbB]|bn)?$").expect("valid regex")
});
static PLACEHOLDER: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)^(n/a|—|–|-)$").expect("valid regex"));

/// Whether a column is numeric: every non-empty cell is a number or an amount.
pub fn numeric_column(cells: &[&CellValue]) -> bool {
    let filled: Vec<&&CellValue> = cells
        .iter()
        .filter(|c| match c {
            CellValue::Empty => false,
            CellValue::Text(t) => !PLACEHOLDER.is_match(t.trim()),
            _ => true,
        })
        .collect();
    !filled.is_empty()
        && filled.iter().all(|c| match c {
            CellValue::Num(_) => true,
            CellValue::Text(t) => NUMERIC.is_match(t.trim()),
            _ => false,
        })
}

/// A cell's sort key: a number when it reads as one (amounts scaled: k, m, b/bn), else text.
#[derive(Clone, Debug, PartialEq)]
pub enum SortKey {
    Num(f64),
    Text(String),
    Empty,
}

pub fn sort_key(v: &CellValue) -> SortKey {
    match v {
        CellValue::Num(n) => SortKey::Num(*n),
        CellValue::Empty => SortKey::Empty,
        CellValue::Node(_) => SortKey::Empty,
        CellValue::Text(t) => {
            let t = t.trim();
            if PLACEHOLDER.is_match(t) {
                return SortKey::Empty;
            }
            if NUMERIC.is_match(t) {
                let neg = t.starts_with('-') || t.starts_with('−');
                let lower = t.to_ascii_lowercase();
                let scale = if lower.ends_with("bn") || lower.ends_with('b') {
                    1e9
                } else if lower.ends_with('m') {
                    1e6
                } else if lower.ends_with('k') {
                    1e3
                } else {
                    1.0
                };
                let digits: String = t.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
                if let Ok(n) = digits.parse::<f64>() {
                    return SortKey::Num(if neg { -n * scale } else { n * scale });
                }
            }
            SortKey::Text(t.to_lowercase())
        }
    }
}

/// Ascending order of two keys; empty cells sort last whatever the direction (`descending`
/// flips the empties back because GTK inverts the whole comparison).
pub fn compare(a: &SortKey, b: &SortKey, descending: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let empty_last = if descending { Less } else { Greater };
    match (a, b) {
        (SortKey::Empty, SortKey::Empty) => Equal,
        (SortKey::Empty, _) => empty_last,
        (_, SortKey::Empty) => empty_last.reverse(),
        (SortKey::Num(x), SortKey::Num(y)) => x.total_cmp(y),
        (SortKey::Num(_), SortKey::Text(_)) => Less,
        (SortKey::Text(_), SortKey::Num(_)) => Greater,
        (SortKey::Text(x), SortKey::Text(y)) => x.cmp(y),
    }
}

/// A row: its stable key and cells.
#[derive(Clone, Debug, PartialEq)]
pub struct RowData {
    pub key: String,
    pub cells: Vec<CellValue>,
}

/// Rows of a `rows` prop (lists only, as upstream filters `Array.isArray`).
pub fn rows_of(node: &RenderNode, columns: usize) -> Vec<RowData> {
    let Some(PropValue::List(rows)) = node.prop("rows") else { return Vec::new() };
    let mut seen: HashMap<String, usize> = HashMap::new();
    rows.iter()
        .filter_map(|r| match r {
            PropValue::List(cells) => Some(cells),
            _ => None,
        })
        .take(MAX_ROWS)
        .enumerate()
        .map(|(i, cells)| {
            let cells: Vec<CellValue> =
                (0..columns).map(|c| cells.get(c).map_or(CellValue::Empty, CellValue::of)).collect();
            let key = cells
                .iter()
                .find_map(|c| match c {
                    CellValue::Node(k) if k.as_str().contains("/@") => Some(k.to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| format!("#{i}"));
            // Never two rows with one key.
            let n = seen.entry(key.clone()).or_insert(0);
            *n += 1;
            let key = if *n > 1 { format!("{key}~{n}") } else { key };
            RowData { key, cells }
        })
        .collect()
}

fn columns_of(node: &RenderNode) -> Vec<String> {
    match node.prop("columns") {
        Some(PropValue::List(c)) => {
            c.iter().take(MAX_COLUMNS).map(|v| v.to_display_text().unwrap_or_default()).collect()
        }
        _ => Vec::new(),
    }
}

/// A bound cell, so data changes refresh it without rebinding the row.
struct Bound {
    row: glib::WeakRef<glib::BoxedAnyObject>,
    col: usize,
    cell: glib::WeakRef<gtk::Box>,
}

pub struct TableState {
    columns: RefCell<Vec<String>>,
    numeric: RefCell<Vec<bool>>,
    store: gio::ListStore,
    view: gtk::ColumnView,
    empty: gtk::Label,
    widgets: RefCell<HashMap<WidgetKey, gtk::Widget>>,
    bound: RefCell<Vec<Bound>>,
    handle: NodeHandle,
    /// Cells built by `setup` (the virtualization evidence).
    pub setups: Cell<usize>,
    pub binds: Cell<usize>,
}

fn row_of(obj: &glib::Object) -> Option<RowData> {
    obj.downcast_ref::<glib::BoxedAnyObject>().map(|b| b.borrow::<RowData>().clone())
}

/// Shows a value in a cell box (label + optional component widget).
fn render_cell(st: &TableState, cell: &gtk::Box, value: &CellValue, numeric: bool) {
    let label = cell.first_child().and_downcast::<gtk::Label>().expect("cell label");
    let current = label.next_sibling();
    match value {
        CellValue::Node(key) => {
            label.set_visible(false);
            let w = st.widgets.borrow().get(key).cloned();
            if current.as_ref() != w.as_ref() {
                if let Some(c) = &current {
                    cell.remove(c);
                }
                if let Some(w) = w {
                    if let Some(p) = w.parent()
                        && let Some(b) = p.downcast_ref::<gtk::Box>()
                    {
                        b.remove(&w); // still attached to a cell that was recycled
                    }
                    cell.append(&w);
                }
            }
            cell.set_halign(if numeric { gtk::Align::End } else { gtk::Align::Fill });
        }
        other => {
            if let Some(c) = current {
                cell.remove(&c);
            }
            label.set_visible(true);
            label.remove_css_class("openui-table-empty");
            match other {
                CellValue::Num(n) => label.set_text(&format_grouped(*n, 2)),
                CellValue::Text(t) => label.set_markup(&inline_markup(t)),
                _ => {
                    label.set_text("—");
                    label.add_css_class("openui-table-empty");
                    label.update_property(&[gtk::accessible::Property::Label("empty")]);
                }
            }
            label.set_xalign(if numeric { 1.0 } else { 0.0 });
            cell.set_halign(gtk::Align::Fill);
        }
    }
}

fn column_factory(st: &Rc<TableState>, col: usize) -> gtk::SignalListItemFactory {
    let f = gtk::SignalListItemFactory::new();
    let weak = Rc::downgrade(st);
    f.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let cell = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        cell.add_css_class("openui-table-cell");
        let label = gtk::Label::new(None);
        label.set_wrap(true);
        label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        label.set_max_width_chars(42);
        label.set_hexpand(true);
        label.set_xalign(0.0);
        let st_weak = weak.clone();
        label.connect_activate_link(move |_, uri| {
            if let (Some(st), Some(u)) = (st_weak.upgrade(), web_url(uri)) {
                st.handle.open_url(u);
            }
            glib::Propagation::Stop
        });
        cell.append(&label);
        item.set_child(Some(&cell));
        if let Some(st) = weak.upgrade() {
            st.setups.set(st.setups.get() + 1);
        }
    });
    let weak = Rc::downgrade(st);
    f.connect_bind(move |_, item| {
        let (Some(st), Some(item)) = (weak.upgrade(), item.downcast_ref::<gtk::ListItem>()) else { return };
        let (Some(cell), Some(obj)) = (item.child().and_downcast::<gtk::Box>(), item.item()) else { return };
        let Some(row) = row_of(&obj) else { return };
        let numeric = st.numeric.borrow().get(col).copied().unwrap_or(false);
        render_cell(&st, &cell, row.cells.get(col).unwrap_or(&CellValue::Empty), numeric);
        st.binds.set(st.binds.get() + 1);
        if let Some(b) = obj.downcast_ref::<glib::BoxedAnyObject>() {
            st.bound.borrow_mut().push(Bound { row: b.downgrade(), col, cell: cell.downgrade() });
        }
    });
    let weak = Rc::downgrade(st);
    f.connect_unbind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let Some(cell) = item.child().and_downcast::<gtk::Box>() else { return };
        // Detach a component widget (the reconciler owns it) and forget the text.
        if let Some(label) = cell.first_child().and_downcast::<gtk::Label>() {
            if let Some(w) = label.next_sibling() {
                cell.remove(&w);
            }
            label.set_text("");
        }
        if let Some(st) = weak.upgrade() {
            st.bound.borrow_mut().retain(|b| b.cell.upgrade().is_some_and(|c| c != cell));
        }
    });
    f.connect_teardown(|_, item| {
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(None::<&gtk::Widget>);
        }
    });
    f
}

fn column_sorter(st: &Rc<TableState>, col: usize) -> gtk::CustomSorter {
    let weak = Rc::downgrade(st);
    gtk::CustomSorter::new(move |a, b| {
        let (Some(ra), Some(rb)) = (row_of(a), row_of(b)) else { return gtk::Ordering::Equal };
        let descending = weak
            .upgrade()
            .and_then(|st| st.view.sorter().and_downcast::<gtk::ColumnViewSorter>())
            .is_some_and(|s| s.primary_sort_order() == gtk::SortType::Descending);
        let ka = sort_key(ra.cells.get(col).unwrap_or(&CellValue::Empty));
        let kb = sort_key(rb.cells.get(col).unwrap_or(&CellValue::Empty));
        compare(&ka, &kb, descending).into()
    })
}

fn rebuild_columns(st: &Rc<TableState>, columns: &[String]) {
    while let Some(c) = st.view.columns().item(0).and_downcast::<gtk::ColumnViewColumn>() {
        st.view.remove_column(&c);
    }
    for (i, title) in columns.iter().enumerate() {
        let col = gtk::ColumnViewColumn::new(Some(title), Some(column_factory(st, i)));
        col.set_expand(true);
        col.set_resizable(true);
        col.set_sorter(Some(&column_sorter(st, i)));
        st.view.append_column(&col);
    }
    *st.columns.borrow_mut() = columns.to_vec();
}

/// Right-aligns the header titles of number columns (best effort: GTK 4.14 has no header
/// factory, so the title label inside each header button is adjusted).
fn align_headers(st: &TableState) {
    let numeric = st.numeric.borrow().clone();
    let Some(header) = st.view.first_child() else { return };
    let mut i = 0;
    let mut title = header.first_child();
    while let Some(t) = title {
        if let Some(b) = t.first_child() {
            b.set_halign(if numeric.get(i).copied().unwrap_or(false) { gtk::Align::End } else { gtk::Align::Start });
            b.set_hexpand(true);
        }
        i += 1;
        title = t.next_sibling();
    }
}

fn apply(st: &Rc<TableState>, node: &RenderNode) {
    let columns = columns_of(node);
    let rows = rows_of(node, columns.len());
    let numeric: Vec<bool> =
        (0..columns.len()).map(|c| numeric_column(&rows.iter().map(|r| &r.cells[c]).collect::<Vec<_>>())).collect();
    let numeric_changed = *st.numeric.borrow() != numeric;
    *st.numeric.borrow_mut() = numeric;
    if *st.columns.borrow() != columns {
        rebuild_columns(st, &columns);
    }
    // Rows: same keys in the same order → edit in place and refresh bound cells.
    let n = st.store.n_items() as usize;
    let old: Vec<glib::BoxedAnyObject> = (0..n).filter_map(|i| st.store.item(i as u32).and_downcast()).collect();
    let same_keys = old.len() == rows.len() && old.iter().zip(&rows).all(|(o, r)| o.borrow::<RowData>().key == r.key);
    if same_keys {
        for (o, r) in old.iter().zip(rows) {
            if *o.borrow::<RowData>() != r || numeric_changed {
                *o.borrow_mut::<RowData>() = r;
                refresh_row(st, o);
            }
        }
    } else {
        let mut by_key: HashMap<String, glib::BoxedAnyObject> = old
            .into_iter()
            .map(|o| {
                let k = o.borrow::<RowData>().key.clone();
                (k, o)
            })
            .collect();
        let objs: Vec<glib::Object> = rows
            .into_iter()
            .map(|r| match by_key.remove(&r.key) {
                Some(o) => {
                    if *o.borrow::<RowData>() != r {
                        *o.borrow_mut::<RowData>() = r;
                        refresh_row(st, &o);
                    }
                    o.upcast()
                }
                None => glib::BoxedAnyObject::new(r).upcast(),
            })
            .collect();
        st.store.splice(0, n as u32, &objs);
    }
    let rows = st.store.n_items();
    st.empty.set_visible(rows == 0);
    // The visible height when a container offers only the minimum (a page in a scrolled
    // window). Up to six rows never scroll vertically: the minimum is then the header and
    // every row as GTK measures them, so it follows the text size and the content (a fixed
    // 40 px per row cut off the last row at 200% text). Longer tables scroll, with a floor of
    // about six one-line rows; the natural height still shows every row up to the 480 px cap.
    if let Some(sc) = st.view.parent().and_downcast::<gtk::ScrolledWindow>() {
        if rows <= 6 {
            sc.set_vscrollbar_policy(gtk::PolicyType::Never);
            sc.set_min_content_height(-1);
        } else {
            sc.set_vscrollbar_policy(gtk::PolicyType::Automatic);
            sc.set_min_content_height(6 * 40 + 40);
        }
    }
    st.view.update_property(&[gtk::accessible::Property::Label(&format!(
        "Table, {} columns, {rows} rows",
        st.columns.borrow().len()
    ))]);
    align_headers(st);
}

fn refresh_row(st: &TableState, obj: &glib::BoxedAnyObject) {
    let row = obj.borrow::<RowData>().clone();
    let numeric = st.numeric.borrow().clone();
    let cells: Vec<(usize, gtk::Box)> = st
        .bound
        .borrow()
        .iter()
        .filter(|b| b.row.upgrade().is_some_and(|r| &r == obj))
        .filter_map(|b| Some((b.col, b.cell.upgrade()?)))
        .collect();
    for (col, cell) in cells {
        render_cell(
            st,
            &cell,
            row.cells.get(col).unwrap_or(&CellValue::Empty),
            numeric.get(col).copied().unwrap_or(false),
        );
    }
}

/// `Table` factory.
pub struct TableFactory;

impl ComponentFactory for TableFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let outer = DataBox::new(gtk::Orientation::Vertical, 0, gtk::AccessibleRole::Group);
        outer.add_css_class("openui-table");
        outer.set_overflow(gtk::Overflow::Hidden);
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let view = gtk::ColumnView::new(None::<gtk::SingleSelection>);
        let sorted = gtk::SortListModel::new(Some(store.clone()), view.sorter());
        let selection = gtk::SingleSelection::new(Some(sorted));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);
        selection.set_selected(gtk::INVALID_LIST_POSITION);
        view.set_model(Some(&selection));
        view.set_show_row_separators(true);
        view.set_reorderable(false);
        view.add_css_class("openui-table-view");
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        scroller.set_propagate_natural_height(true);
        scroller.set_max_content_height(480);
        scroller.set_child(Some(&view));
        outer.append(&scroller);
        let empty = gtk::Label::new(Some("No rows"));
        empty.add_css_class("openui-table-no-rows");
        outer.append(&empty);
        let st = Rc::new(TableState {
            columns: RefCell::new(Vec::new()),
            numeric: RefCell::new(Vec::new()),
            store,
            view,
            empty,
            widgets: RefCell::new(HashMap::new()),
            bound: RefCell::new(Vec::new()),
            handle: ctx.handle().clone(),
            setups: Cell::new(0),
            binds: Cell::new(0),
        });
        outer.set_state(st.clone());
        apply(&st, node);
        outer.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(st) = DataBox::state_of::<TableState>(widget) else { return UpdateOutcome::Replace };
        apply(&st, new);
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(st) = DataBox::state_of::<TableState>(widget) else { return };
        let map: HashMap<WidgetKey, gtk::Widget> =
            children.iter().filter(|c| c.slot == "rows").map(|c| (c.key.clone(), c.widget.clone())).collect();
        let changed = {
            let old = st.widgets.borrow();
            old.len() != map.len() || map.iter().any(|(k, w)| old.get(k) != Some(w))
        };
        if !changed {
            return;
        }
        *st.widgets.borrow_mut() = map;
        // Put new or replaced component widgets into the cells showing them.
        let bound: Vec<(glib::BoxedAnyObject, usize, gtk::Box)> =
            st.bound.borrow().iter().filter_map(|b| Some((b.row.upgrade()?, b.col, b.cell.upgrade()?))).collect();
        let numeric = st.numeric.borrow().clone();
        for (row, col, cell) in bound {
            let v = row.borrow::<RowData>().cells.get(col).cloned().unwrap_or(CellValue::Empty);
            if matches!(v, CellValue::Node(_)) {
                render_cell(&st, &cell, &v, numeric.get(col).copied().unwrap_or(false));
            }
        }
    }
}

/// Test hook: (setup count, bind count, rows in the model).
pub fn stats(widget: &gtk::Widget) -> Option<(usize, usize, u32)> {
    let st = DataBox::state_of::<TableState>(widget)?;
    Some((st.setups.get(), st.binds.get(), st.store.n_items()))
}

/// Test hook: the column view.
pub fn column_view(widget: &gtk::Widget) -> Option<gtk::ColumnView> {
    DataBox::state_of::<TableState>(widget).map(|s| s.view.clone())
}

/// Test hook: whether column `c` is numeric.
pub fn is_numeric(widget: &gtk::Widget, c: usize) -> Option<bool> {
    DataBox::state_of::<TableState>(widget)?.numeric.borrow().get(c).copied()
}

/// Test hook: the text of column `col` for each row, in displayed (sorted) order.
pub fn column_texts(widget: &gtk::Widget, col: usize) -> Option<Vec<String>> {
    let st = DataBox::state_of::<TableState>(widget)?;
    let model = st.view.model()?;
    Some(
        (0..model.n_items())
            .filter_map(|i| model.item(i))
            .filter_map(|o| row_of(&o))
            .map(|r| match r.cells.get(col) {
                Some(CellValue::Num(n)) => format_grouped(*n, 2),
                Some(CellValue::Text(t)) => t.clone(),
                Some(CellValue::Node(k)) => format!("<{k}>"),
                _ => String::new(),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> CellValue {
        CellValue::Text(s.into())
    }

    #[test]
    fn numeric_detection_matches_upstream() {
        let col =
            [t("$1,200"), t("45%"), CellValue::Num(3.0), t("1.2k"), t("n/a"), CellValue::Empty, t("−4"), t("3bn")];
        assert!(numeric_column(&col.iter().collect::<Vec<_>>()));
        assert!(!numeric_column(&[&t("12"), &t("twelve")]));
        assert!(!numeric_column(&[&t("n/a"), &CellValue::Empty]), "no filled cells");
        assert!(!numeric_column(&[&CellValue::Node(WidgetKey::new("k"))]));
    }

    #[test]
    fn sorting_is_type_aware_with_empties_last() {
        use std::cmp::Ordering::*;
        assert_eq!(sort_key(&t("$1,200")), SortKey::Num(1200.0));
        assert_eq!(sort_key(&t("1.5k")), SortKey::Num(1500.0));
        assert_eq!(sort_key(&t("-2M")), SortKey::Num(-2e6));
        assert_eq!(sort_key(&t("3bn")), SortKey::Num(3e9));
        assert_eq!(sort_key(&t("—")), SortKey::Empty);
        assert_eq!(sort_key(&t("Banana")), SortKey::Text("banana".into()));
        // 9 < 10 numerically even when written as text.
        assert_eq!(compare(&sort_key(&t("9")), &sort_key(&t("10")), false), Less);
        assert_eq!(compare(&SortKey::Text("apple".into()), &SortKey::Text("banana".into()), false), Less);
        assert_eq!(compare(&SortKey::Num(1.0), &SortKey::Text("a".into()), false), Less);
        // Empties: after everything ascending; GTK inverts descending, so they compare "less".
        assert_eq!(compare(&SortKey::Empty, &SortKey::Num(1.0), false), Greater);
        assert_eq!(compare(&SortKey::Empty, &SortKey::Num(1.0), true), Less);
        assert_eq!(compare(&SortKey::Num(1.0), &SortKey::Empty, true), Greater);
    }

    #[test]
    fn rows_are_keyed_by_statement_cells_else_position() {
        use indexmap::IndexMap;
        let child = |key: &str| {
            PropValue::Node(Box::new(RenderNode {
                key: WidgetKey::new(key),
                component: "Button".into(),
                statement: None,
                props: IndexMap::new(),
                partial: false,
            }))
        };
        let mut props = IndexMap::new();
        props.insert(
            "columns".into(),
            PropValue::List(vec![PropValue::String("a".into()), PropValue::String("b".into())]),
        );
        props.insert(
            "rows".into(),
            PropValue::List(vec![
                PropValue::List(vec![PropValue::String("x".into()), child("@t/rows/@buy")]),
                PropValue::List(vec![PropValue::Number(2.0)]),
                PropValue::String("not a row".into()),
                PropValue::List(vec![PropValue::Null, child("@t/rows.2.1")]),
                PropValue::List(vec![PropValue::Null, child("@t/rows/@buy")]),
            ]),
        );
        let node =
            RenderNode { key: WidgetKey::new("@t"), component: "Table".into(), statement: None, props, partial: false };
        let rows = rows_of(&node, 2);
        let keys: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, vec!["@t/rows/@buy", "#1", "#2", "@t/rows/@buy~2"]);
        assert_eq!(rows[1].cells, vec![CellValue::Num(2.0), CellValue::Empty], "short rows pad with empty cells");
    }
}
