//! `DatePicker(value, label?, min?, max?, rules?)`: a framed `gtk::MenuButton` showing the
//! date, with a `gtk::Calendar` in its popover.
//!
//! Values are `YYYY-MM-DD` strings in local time (upstream converts through local midnight
//! for the same reason). An invalid stored value (`2026-02-30`) shows as no date. A pick
//! outside `min..max` is refused with upstream's message ("Choose Feb 29, 2028 or later"),
//! since a calendar cannot grey days out; the message clears on the next valid pick.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use super::field;
use crate::bindings::{date_out_of_range, format_date, parse_date, spoken_date};
use crate::node::{PropValue, RenderNode, WidgetKey};
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};

/// Range errors shown by each mounted picker (UI-only state, not program state).
#[derive(Default)]
pub(super) struct DatePickerFactory {
    range_errors: RefCell<HashMap<WidgetKey, Rc<RefCell<Option<String>>>>>,
}

struct Parts {
    button: gtk::MenuButton,
    text: gtk::Label,
    calendar: gtk::Calendar,
}

fn date_text(node: &RenderNode) -> String {
    match node.prop("value") {
        Some(PropValue::Binding { value: serde_json::Value::String(s), .. }) => s.clone(),
        Some(PropValue::String(s)) => s.clone(),
        _ => String::new(),
    }
}

fn local_date(y: i32, m: u32, d: u32) -> Option<glib::DateTime> {
    glib::DateTime::from_local(y, m as i32, d as i32, 12, 0, 0.0).ok()
}

impl DatePickerFactory {
    fn parts(root: &gtk::Widget) -> Option<Parts> {
        let button = field::control(root)?.downcast::<gtk::MenuButton>().ok()?;
        let content = button.child()?.downcast::<gtk::Box>().ok()?;
        let text = content.last_child()?.downcast::<gtk::Label>().ok()?;
        let calendar = button.popover()?.child()?.downcast::<gtk::Calendar>().ok()?;
        Some(Parts { button, text, calendar })
    }

    fn apply(root: &gtk::Widget, node: &RenderNode, range_error: Option<&str>) {
        let Some(p) = Self::parts(root) else { return };
        let label = node.prop("label").and_then(PropValue::to_display_text).filter(|s| !s.is_empty());
        field::apply(root, node, label.as_deref(), p.button.upcast_ref(), range_error);
        let value = date_text(node);
        let shown = match parse_date(&value) {
            Some(_) => spoken_date(&value),
            None => "Pick a date".to_string(),
        };
        if p.text.text() != shown {
            p.text.set_text(&shown);
        }
        super::css::toggle_class(&p.text, "openui-placeholder", parse_date(&value).is_none());
        if let Some((y, m, d)) = parse_date(&value) {
            let c = p.calendar.date();
            if (c.year(), c.month() as u32, c.day_of_month() as u32) != (y, m, d)
                && let Some(dt) = local_date(y, m, d)
            {
                p.calendar.select_day(&dt);
            }
        }
        if label.is_none() {
            p.button.update_property(&[gtk::accessible::Property::Label("Date")]);
        }
        p.button.update_property(&[gtk::accessible::Property::Description(&shown)]);
        // The focusable part of a GtkMenuButton is its inner toggle button; name it as well.
        if let Some(inner) = p.button.first_child() {
            inner.update_property(&[
                gtk::accessible::Property::Label(label.as_deref().unwrap_or("Date")),
                gtk::accessible::Property::Description(&shown),
            ]);
        }
    }
}

impl ComponentFactory for DatePickerFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let calendar = gtk::Calendar::new();
        let popover = gtk::Popover::new();
        popover.set_child(Some(&calendar));
        let button = gtk::MenuButton::new();
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let icon: gtk::Image = crate::widgets::decorative();
        icon.set_icon_name(Some("x-office-calendar-symbolic"));
        let text = gtk::Label::new(None);
        text.set_use_markup(false);
        text.set_xalign(0.0);
        content.append(&icon);
        content.append(&text);
        button.set_child(Some(&content));
        button.set_popover(Some(&popover));
        button.set_halign(gtk::Align::Start);
        let root: gtk::Widget = field::new(&button).upcast();
        root.add_css_class("openui-date-picker");
        let range_error: Rc<RefCell<Option<String>>> = Rc::default();
        self.range_errors.borrow_mut().insert(ctx.handle().key().clone(), range_error.clone());
        Self::apply(&root, node, None);

        let handle = ctx.handle().clone();
        let weak_root = root.downgrade();
        let weak_pop = popover.downgrade();
        calendar.connect_day_selected(move |cal| {
            if handle.is_applying() {
                return;
            }
            let d = cal.date();
            let text = format_date(d.year(), d.month() as u32, d.day_of_month() as u32);
            let bounds =
                handle.node(|n| (n.str_prop("min").map(str::to_string), n.str_prop("max").map(str::to_string)));
            let (min, max) = bounds.unwrap_or_default();
            let problem = date_out_of_range(&text, min.as_deref(), max.as_deref());
            *range_error.borrow_mut() = problem.clone();
            if let Some(root) = weak_root.upgrade()
                && let Some(p) = field::parts(&root)
            {
                p.error.set_text(problem.as_deref().unwrap_or(""));
                p.error.set_visible(problem.is_some());
            }
            if problem.is_some() {
                return;
            }
            if handle.value("value").as_ref().and_then(|v| v.as_str()) != Some(text.as_str()) {
                handle.user_input("value", "date-picker", serde_json::Value::String(text));
            }
            if let Some(p) = weak_pop.upgrade() {
                p.popdown();
            }
        });
        root
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        if Self::parts(widget).is_none() {
            return UpdateOutcome::Replace;
        }
        let range_error = self.range_errors.borrow().get(ctx.handle().key()).and_then(|e| e.borrow().clone());
        Self::apply(widget, new, range_error.as_deref());
        UpdateOutcome::Updated
    }

    fn dispose(&self, _widget: &gtk::Widget, ctx: &NodeContext) {
        self.range_errors.borrow_mut().remove(ctx.handle().key());
    }
}
