//! `Timer(seconds, label?)`: a countdown with Start/Pause/Resume and Reset (upstream `Timer`).
//!
//! It counts the bound seconds down to 0 once a second, writing each value, so other
//! statements can react (`$left == 0`). Reset goes back to the value when the countdown first
//! started. The ticking source belongs to the widget: it stops when the countdown ends, on
//! pause/reset, when the node leaves the tree (`dispose`) and when the view is dropped.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;

use super::css;
use crate::bindings::{STREAMING_PROP, clock, timer_seconds};
use crate::node::{PropValue, RenderNode, WidgetKey};
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};
use crate::session::NodeHandle;

/// How often a running timer ticks. One second, as upstream.
const TICK: Duration = Duration::from_secs(1);

#[derive(Default)]
struct TimerState {
    running: Cell<bool>,
    /// The value when the countdown first started (Reset's target).
    started_at: Cell<Option<u64>>,
    /// The seconds last shown.
    left: Cell<u64>,
    streaming: Cell<bool>,
    source: RefCell<Option<glib::SourceId>>,
}

impl TimerState {
    fn stop_source(&self) {
        if let Some(src) = self.source.borrow_mut().take() {
            src.remove();
            crate::instrumentation::timer_source(-1);
        }
    }
}

impl Drop for TimerState {
    /// A state dropped without `dispose` (its view went away) still stops its source.
    fn drop(&mut self) {
        self.stop_source();
    }
}

#[derive(Default)]
pub(super) struct TimerFactory {
    states: RefCell<HashMap<WidgetKey, Rc<TimerState>>>,
}

struct Parts {
    label: gtk::Label,
    time: gtk::Label,
    toggle: gtk::Button,
    reset: gtk::Button,
}

fn parts(root: &gtk::Widget) -> Option<Parts> {
    let read = root.first_child()?;
    let label = read.first_child()?.downcast::<gtk::Label>().ok()?;
    let time = label.next_sibling()?.downcast::<gtk::Label>().ok()?;
    let actions = read.next_sibling()?;
    let toggle = actions.first_child()?.downcast::<gtk::Button>().ok()?;
    let reset = toggle.next_sibling()?.downcast::<gtk::Button>().ok()?;
    Some(Parts { label, time, toggle, reset })
}

fn button_content(b: &gtk::Button, icon: &str, text: &str) {
    let content = match b.child().and_downcast::<gtk::Box>() {
        Some(c) => c,
        None => {
            let c = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let img: gtk::Image = crate::widgets::decorative();
            c.append(&img);
            c.append(&gtk::Label::new(None));
            b.set_child(Some(&c));
            c
        }
    };
    if let Some(img) = content.first_child().and_downcast::<gtk::Image>() {
        crate::widgets::data::icon::set_image_if_known(&img, Some(icon));
    }
    if let Some(l) = content.last_child().and_downcast::<gtk::Label>()
        && l.text() != text
    {
        l.set_text(text);
    }
}

/// Redraws the timer from its state.
fn refresh(root: &gtk::Widget, st: &TimerState) {
    let Some(p) = parts(root) else { return };
    let left = st.left.get();
    let text = clock(left);
    if p.time.text() != text {
        p.time.set_text(&text);
    }
    let running = st.running.get();
    let started = st.started_at.get().is_some();
    let (icon, label) = if running {
        ("pause", "Pause")
    } else if !started || left == 0 {
        ("play", "Start")
    } else {
        ("play", "Resume")
    };
    button_content(&p.toggle, icon, label);
    button_content(&p.reset, "rotate-ccw", "Reset");
    p.toggle.set_sensitive(!st.streaming.get() && left > 0);
    p.reset.set_sensitive(!st.streaming.get() && started);
    css::toggle_class(root, "openui-timer-running", running);
    css::toggle_class(root, "openui-timer-done", left == 0 && started);
    root.update_property(&[gtk::accessible::Property::ValueText(&text)]);
}

fn model_seconds(handle: &NodeHandle) -> Option<u64> {
    handle.value("seconds").map(|v| timer_seconds(&v))
}

fn start_ticking(root: &gtk::Widget, st: &Rc<TimerState>, handle: &NodeHandle) {
    st.stop_source();
    let weak_root = root.downgrade();
    let weak_st = Rc::downgrade(st);
    let handle = handle.clone();
    let src = glib::timeout_add_local(TICK, move || {
        let (Some(root), Some(st)) = (weak_root.upgrade(), weak_st.upgrade()) else {
            return glib::ControlFlow::Break;
        };
        if !handle.is_alive() || !st.running.get() {
            st.running.set(false);
            if st.source.borrow_mut().take().is_some() {
                crate::instrumentation::timer_source(-1);
            }
            return glib::ControlFlow::Break;
        }
        let left = model_seconds(&handle).unwrap_or(st.left.get());
        let next = left.saturating_sub(1);
        st.left.set(next);
        handle.user_input("seconds", "timer", serde_json::json!(next));
        let done = next == 0;
        if done {
            st.running.set(false);
            if st.source.borrow_mut().take().is_some() {
                crate::instrumentation::timer_source(-1);
            }
        }
        refresh(&root, &st);
        if done { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
    });
    *st.source.borrow_mut() = Some(src);
    crate::instrumentation::timer_source(1);
}

impl TimerFactory {
    fn state(&self, key: &WidgetKey) -> Option<Rc<TimerState>> {
        self.states.borrow().get(key).cloned()
    }

    fn apply(root: &gtk::Widget, node: &RenderNode, st: &TimerState) {
        let Some(p) = parts(root) else { return };
        let label = node.prop("label").and_then(PropValue::to_display_text).unwrap_or_default();
        if p.label.text() != label {
            p.label.set_text(&label);
        }
        p.label.set_visible(!label.is_empty());
        let name = if label.is_empty() { "Timer".to_string() } else { label };
        root.update_property(&[gtk::accessible::Property::Label(&name)]);
        let seconds = node.prop("seconds").map(crate::bindings::prop_json).map_or(0, |v| timer_seconds(&v));
        st.left.set(seconds);
        st.streaming.set(node.bool_prop(STREAMING_PROP).unwrap_or(false));
        refresh(root, st);
    }
}

impl ComponentFactory for TimerFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        css::ensure();
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(16)
            .accessible_role(gtk::AccessibleRole::Timer)
            .build();
        root.add_css_class("openui-timer");
        let read = gtk::Box::new(gtk::Orientation::Vertical, 2);
        read.set_hexpand(true);
        let label = gtk::Label::new(None);
        label.set_use_markup(false);
        label.set_xalign(0.0);
        label.add_css_class("openui-field-label");
        let time = gtk::Label::new(None);
        time.set_xalign(0.0);
        time.add_css_class("openui-timer-clock");
        read.append(&label);
        read.append(&time);
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        actions.set_valign(gtk::Align::Center);
        let toggle = gtk::Button::new();
        toggle.add_css_class("suggested-action");
        toggle.add_css_class("openui-size-sm");
        let reset = gtk::Button::new();
        reset.add_css_class("flat");
        reset.add_css_class("openui-size-sm");
        actions.append(&toggle);
        actions.append(&reset);
        root.append(&read);
        root.append(&actions);
        let root: gtk::Widget = root.upcast();

        let st: Rc<TimerState> = Rc::default();
        self.states.borrow_mut().insert(ctx.handle().key().clone(), st.clone());
        Self::apply(&root, node, &st);

        let handle = ctx.handle().clone();
        let weak_root = root.downgrade();
        let s = st.clone();
        toggle.connect_clicked(move |_| {
            let Some(root) = weak_root.upgrade() else { return };
            if handle.is_applying() || s.streaming.get() {
                return;
            }
            let left = model_seconds(&handle).unwrap_or(s.left.get());
            s.left.set(left);
            if s.running.get() {
                s.running.set(false);
                s.stop_source();
            } else if left > 0 {
                if s.started_at.get().is_none() {
                    s.started_at.set(Some(left));
                }
                s.running.set(true);
                start_ticking(&root, &s, &handle);
            }
            refresh(&root, &s);
        });
        let handle = ctx.handle().clone();
        let weak_root = root.downgrade();
        let s = st.clone();
        reset.connect_clicked(move |_| {
            let Some(root) = weak_root.upgrade() else { return };
            if handle.is_applying() || s.streaming.get() {
                return;
            }
            s.running.set(false);
            s.stop_source();
            if let Some(start) = s.started_at.take() {
                s.left.set(start);
                handle.user_input("seconds", "timer", serde_json::json!(start));
            }
            refresh(&root, &s);
        });
        root
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        match (parts(widget), self.state(ctx.handle().key())) {
            (Some(_), Some(st)) => {
                Self::apply(widget, new, &st);
                UpdateOutcome::Updated
            }
            _ => UpdateOutcome::Replace,
        }
    }

    fn dispose(&self, _widget: &gtk::Widget, ctx: &NodeContext) {
        if let Some(st) = self.states.borrow_mut().remove(ctx.handle().key()) {
            st.running.set(false);
            st.stop_source();
        }
    }
}
