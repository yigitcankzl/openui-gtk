//! Layout components of the Intelligent UI library: `Col`, `Row`, `Box`, `Card`, `Grid`,
//! `Spacer`, `Divider`, `Carousel` and `Popover`.
//!
//! Containers are [`OpenUiLayout`] widgets that own their children through `set_parent` and
//! place them with [`sync_parented_children`] (never remove-and-re-add a child that stays).
//! `Carousel` wraps each item in a focusable frame kept per child key; `Popover` mounts its
//! `trigger` and `content` slots into a `GtkMenuButton` and its `GtkPopover`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk::glib;
use gtk::prelude::*;

use super::layout_widget::{Align, Flex, Flow, Justify, Mode, OpenUiLayout, Padding, SelfSize};
use super::style::{
    self, BG_TOKENS, ColorValue, Length, color, length, set_class_group, set_state, slot_widgets, space, state,
    sync_parented_children, toggle_class,
};
use crate::node::{PropValue, RenderNode, WidgetKey};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome};
use crate::theme::{RawRule, raw_class};

pub(crate) fn register(r: &mut Registry) {
    r.insert("Col", Rc::new(FlexFactory { kind: FlexKind::Col }));
    r.insert("Row", Rc::new(FlexFactory { kind: FlexKind::Row }));
    r.insert("Box", Rc::new(FlexFactory { kind: FlexKind::Box }));
    r.insert("Card", Rc::new(FlexFactory { kind: FlexKind::Card }));
    r.insert("Grid", Rc::new(GridFactory));
    r.insert("Spacer", Rc::new(SpacerFactory));
    r.insert("Divider", Rc::new(DividerFactory));
    r.insert("Carousel", Rc::new(CarouselFactory));
    r.insert("Popover", Rc::new(PopoverFactory));
}

fn as_layout(w: &gtk::Widget) -> Option<&OpenUiLayout> {
    w.downcast_ref::<OpenUiLayout>()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlexKind {
    Col,
    Row,
    Box,
    Card,
}

/// `Col`, `Row`, `Box` and `Card`: one flex container each.
struct FlexFactory {
    kind: FlexKind,
}

impl FlexFactory {
    fn flex(&self, node: &RenderNode) -> Flex {
        let gap = space(node, "gap");
        let align = Align::parse(node.str_prop("align"));
        let justify = Justify::parse(node.str_prop("justify")).unwrap_or_default();
        let wrap = node.bool_prop("wrap").unwrap_or(false);
        match self.kind {
            FlexKind::Col => Flex {
                row: false,
                gap,
                flow: Flow::Article,
                align: align.unwrap_or(Align::Stretch),
                justify,
                wrap: false,
            },
            // Rows center their items vertically and keep 8px between them by default.
            FlexKind::Row => Flex {
                row: true,
                gap: gap.or(Some(8.0)),
                flow: Flow::Article,
                align: align.unwrap_or(Align::Center),
                justify,
                wrap,
            },
            FlexKind::Box => {
                let row = node.str_prop("direction") == Some("row");
                Flex {
                    row,
                    gap: if row { gap.or(Some(8.0)) } else { gap },
                    flow: Flow::Article,
                    align: align.unwrap_or(if row { Align::Center } else { Align::Stretch }),
                    justify,
                    wrap: row && wrap,
                }
            }
            FlexKind::Card => {
                Flex { row: false, gap, flow: Flow::Card, align: Align::Stretch, justify: Justify::Start, wrap: false }
            }
        }
    }

    fn apply(&self, w: &OpenUiLayout, node: &RenderNode) {
        w.set_mode(Mode::Flex(self.flex(node)));
        match self.kind {
            FlexKind::Card => {
                let variant = if node.str_prop("variant") == Some("soft") { "soft" } else { "outline" };
                set_class_group(w, "openui-variant-", Some(&format!("openui-variant-{variant}")));
                w.set_padding(space(node, "padding").map_or(Padding::CardDefault, Padding::Px));
                // Upstream cards are `width: 100%`: full width in a column, equal shares in a row.
                w.set_self_size(SelfSize { flex: None, width: Some(Length::Percent(1.0)), height: None });
            }
            FlexKind::Box => self.apply_box(w, node),
            _ => {}
        }
        let wrap = matches!(self.kind, FlexKind::Row | FlexKind::Box) && node.bool_prop("wrap") == Some(true);
        toggle_class(w, "openui-wrap", wrap);
    }

    fn apply_box(&self, w: &OpenUiLayout, node: &RenderNode) {
        toggle_class(w, "openui-row", node.str_prop("direction") == Some("row"));
        w.set_padding(space(node, "padding").map_or(Padding::None, Padding::Px));
        let radius = apply_background_and_radius(w.upcast_ref(), node);
        // "radius also clips the content".
        w.set_overflow(if radius.is_some() { gtk::Overflow::Hidden } else { gtk::Overflow::Visible });
        toggle_class(w, "openui-bordered", node.bool_prop("border") == Some(true));
        let flex = node.f64_prop("flex").filter(|f| f.is_finite()).map(|f| f.max(0.0));
        w.set_self_size(SelfSize { flex, width: length(node.prop("width")), height: length(node.prop("height")) });
        // Outside the SDK's own containers (a host GtkBox), flex maps to GTK expand.
        w.set_hexpand(flex.is_some_and(|f| f > 0.0));
    }
}

impl ComponentFactory for FlexFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let w = OpenUiLayout::new(Mode::Flex(self.flex(node)));
        w.add_css_class(match self.kind {
            FlexKind::Col => "openui-col",
            FlexKind::Row => "openui-row",
            FlexKind::Box => "openui-box",
            FlexKind::Card => "openui-card",
        });
        if self.kind == FlexKind::Card {
            w.set_accessible_role_label("Card");
        }
        self.apply(&w, node);
        w.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match as_layout(widget) {
            Some(w) => {
                self.apply(w, new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let list: Vec<gtk::Widget> = children.iter().map(|c| c.widget.clone()).collect();
        sync_parented_children(widget, &list);
    }
}

trait AccessibleLabel {
    fn set_accessible_role_label(&self, label: &str);
}

impl<T: IsA<gtk::Accessible>> AccessibleLabel for T {
    fn set_accessible_role_label(&self, label: &str) {
        self.update_property(&[gtk::accessible::Property::RoleDescription(label)]);
    }
}

/// `Grid`: equal columns that drop on narrow widths when `minChildWidth` is set.
struct GridFactory;

impl GridFactory {
    fn mode(node: &RenderNode) -> Mode {
        let columns =
            node.f64_prop("columns").filter(|c| c.is_finite()).map_or(2, |c| c.round().clamp(1.0, 12.0) as u32);
        let min_child = node.f64_prop("minChildWidth").filter(|m| m.is_finite() && *m > 0.0);
        Mode::Grid { columns, min_child, gap: space(node, "gap").unwrap_or(12.0) }
    }
}

impl ComponentFactory for GridFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let w = OpenUiLayout::new(Self::mode(node));
        w.add_css_class("openui-grid");
        w.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match as_layout(widget) {
            Some(w) => {
                w.set_mode(Self::mode(new));
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let list: Vec<gtk::Widget> = children.iter().map(|c| c.widget.clone()).collect();
        sync_parented_children(widget, &list);
    }
}

/// `Spacer`: takes the free space of a Row (grow factor 1, basis 0).
struct SpacerFactory;

impl ComponentFactory for SpacerFactory {
    fn create(&self, _node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        b.add_css_class("openui-spacer");
        b.set_hexpand(true);
        b.set_accessible_role_label("Spacer");
        b.upcast()
    }

    fn update(&self, _w: &gtk::Widget, _old: &RenderNode, _new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        UpdateOutcome::Updated
    }
}

/// `Divider`: a native horizontal `GtkSeparator`.
struct DividerFactory;

impl ComponentFactory for DividerFactory {
    fn create(&self, _node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let s = gtk::Separator::new(gtk::Orientation::Horizontal);
        s.add_css_class("openui-divider");
        s.upcast()
    }

    fn update(&self, _w: &gtk::Widget, _old: &RenderNode, _new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        UpdateOutcome::Updated
    }
}

// ---------------------------------------------------------------------------------------------
// Carousel

/// Default and bounds of `itemWidth` (upstream: 80 to 640, default 240).
fn item_width(node: &RenderNode) -> f64 {
    node.f64_prop("itemWidth").filter(|w| w.is_finite()).unwrap_or(240.0).clamp(80.0, 640.0)
}

pub(crate) struct CarouselState {
    track: OpenUiLayout,
    scroller: gtk::ScrolledWindow,
    prev: gtk::Button,
    next: gtk::Button,
    /// Item frames by child key, in order.
    frames: Vec<(WidgetKey, gtk::Box)>,
    item_width: f64,
    gap: f64,
    animating: Rc<Cell<bool>>,
    /// Bumped by every scroll; an older animation stops when it sees a newer one.
    generation: Rc<Cell<u64>>,
    snap: Option<glib::SourceId>,
}

impl CarouselState {
    fn step(&self) -> f64 {
        self.item_width + self.gap
    }

    fn index_at(&self, value: f64) -> usize {
        let n = self.frames.len().max(1);
        ((value / self.step()).round().max(0.0) as usize).min(n - 1)
    }
}

/// `Carousel`: a horizontal `GtkScrolledWindow` of fixed-width, focusable item frames, with
/// previous/next buttons, arrow/Home/End keys and snapping to the nearest item.
struct CarouselFactory;

impl CarouselFactory {
    fn st(widget: &gtk::Widget) -> Option<Rc<RefCell<CarouselState>>> {
        state::<CarouselState>(widget)
    }

    /// Scrolls so item `index` starts at the left edge (clamped), animated unless the
    /// desktop disabled animations.
    fn scroll_to(st: &Rc<RefCell<CarouselState>>, index: usize) {
        let (scroller, target, animating, generation) = {
            let s = st.borrow();
            let adj = s.scroller.hadjustment();
            let max = (adj.upper() - adj.page_size()).max(0.0);
            (s.scroller.clone(), (index as f64 * s.step()).clamp(0.0, max), s.animating.clone(), s.generation.clone())
        };
        let id = generation.get() + 1;
        generation.set(id);
        let adj = scroller.hadjustment();
        let from = adj.value();
        if (from - target).abs() < 0.5 {
            animating.set(false);
            return;
        }
        let animate = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()) && scroller.is_mapped();
        if !animate {
            animating.set(true);
            adj.set_value(target);
            animating.set(false);
            return;
        }
        animating.set(true);
        let start = Cell::new(None::<i64>);
        scroller.add_tick_callback(move |w, clock| {
            if generation.get() != id {
                return glib::ControlFlow::Break;
            }
            let now = clock.frame_time();
            let t0 = start.get().unwrap_or(now);
            start.set(Some(t0));
            let t = ((now - t0) as f64 / 220_000.0).min(1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            let adj = w.downcast_ref::<gtk::ScrolledWindow>().map(|s| s.hadjustment());
            if let Some(adj) = adj {
                adj.set_value(from + (target - from) * eased);
            }
            if t >= 1.0 {
                animating.set(false);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn update_nav(st: &CarouselState) {
        let adj = st.scroller.hadjustment();
        // A button shows only when there is more to see in its direction, so it never
        // covers the first or last item.
        let overflow = adj.upper() > adj.page_size() + 1.0;
        st.prev.set_visible(overflow && adj.value() > 0.5);
        st.next.set_visible(overflow && adj.value() < adj.upper() - adj.page_size() - 0.5);
    }

    fn schedule_snap(weak: &Weak<RefCell<CarouselState>>) {
        let Some(st) = weak.upgrade() else { return };
        if st.borrow().animating.get() {
            return;
        }
        if let Some(id) = st.borrow_mut().snap.take() {
            id.remove();
        }
        let weak2 = weak.clone();
        let id = glib::timeout_add_local_once(std::time::Duration::from_millis(180), move || {
            if let Some(st) = weak2.upgrade() {
                st.borrow_mut().snap = None;
                let index = {
                    let s = st.borrow();
                    s.index_at(s.scroller.hadjustment().value())
                };
                Self::scroll_to(&st, index);
            }
        });
        st.borrow_mut().snap = Some(id);
    }

    fn apply(st: &Rc<RefCell<CarouselState>>, node: &RenderNode) {
        let mut s = st.borrow_mut();
        s.item_width = item_width(node);
        s.gap = space(node, "gap").unwrap_or(12.0);
        s.track.set_mode(Mode::Track { item_width: s.item_width, gap: s.gap });
    }
}

impl ComponentFactory for CarouselFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let overlay = gtk::Overlay::new();
        overlay.add_css_class("openui-carousel");
        overlay.set_accessible_role_label("Carousel");
        let track = OpenUiLayout::new(Mode::Track { item_width: item_width(node), gap: 12.0 });
        track.add_css_class("openui-carousel-track");
        let viewport = gtk::Viewport::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        // Focus changes scroll with an animation (below) instead of the viewport's jump.
        viewport.set_scroll_to_focus(false);
        viewport.set_child(Some(&track));
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
        scroller.set_propagate_natural_height(true);
        scroller.set_child(Some(&viewport));
        overlay.set_child(Some(&scroller));
        let nav = |icon: &str, label: &str, align: gtk::Align| {
            let b = gtk::Button::from_icon_name(icon);
            b.add_css_class("openui-carousel-nav");
            b.add_css_class("circular");
            b.set_halign(align);
            b.set_valign(gtk::Align::Center);
            b.set_margin_start(8);
            b.set_margin_end(8);
            b.set_tooltip_text(Some(label));
            b.update_property(&[gtk::accessible::Property::Label(label)]);
            b.set_focusable(false);
            overlay.add_overlay(&b);
            b
        };
        let prev = nav("go-previous-symbolic", "Previous", gtk::Align::Start);
        let next = nav("go-next-symbolic", "Next", gtk::Align::End);
        let st = set_state(
            &overlay,
            CarouselState {
                track,
                scroller: scroller.clone(),
                prev: prev.clone(),
                next: next.clone(),
                frames: Vec::new(),
                item_width: item_width(node),
                gap: 12.0,
                animating: Rc::new(Cell::new(false)),
                generation: Rc::new(Cell::new(0)),
                snap: None,
            },
        );
        Self::apply(&st, node);
        let weak = Rc::downgrade(&st);
        let w = weak.clone();
        prev.connect_clicked(move |_| {
            if let Some(st) = w.upgrade() {
                let i = {
                    let s = st.borrow();
                    s.index_at(s.scroller.hadjustment().value())
                };
                Self::scroll_to(&st, i.saturating_sub(1));
            }
        });
        let w = weak.clone();
        next.connect_clicked(move |_| {
            if let Some(st) = w.upgrade() {
                let i = {
                    let s = st.borrow();
                    s.index_at(s.scroller.hadjustment().value())
                };
                Self::scroll_to(&st, i + 1);
            }
        });
        let adj = scroller.hadjustment();
        let w = weak.clone();
        adj.connect_value_changed(move |_| {
            if let Some(st) = w.upgrade() {
                Self::update_nav(&st.borrow());
            }
            Self::schedule_snap(&w);
        });
        let w = weak.clone();
        adj.connect_changed(move |_| {
            if let Some(st) = w.upgrade() {
                Self::update_nav(&st.borrow());
            }
        });
        // Arrow keys move between item frames; Home/End jump to the ends.
        let keys = gtk::EventControllerKey::new();
        let w = weak.clone();
        keys.connect_key_pressed(move |ctl, key, _code, _mods| {
            let Some(st) = w.upgrade() else { return glib::Propagation::Proceed };
            let focus = ctl.widget().and_then(|o| o.root()).and_then(|r| r.focus());
            let frames: Vec<gtk::Box> = st.borrow().frames.iter().map(|(_, f)| f.clone()).collect();
            let Some(cur) = focus.and_then(|f| frames.iter().position(|fr| fr.upcast_ref::<gtk::Widget>() == &f))
            else {
                return glib::Propagation::Proceed;
            };
            let target = match key {
                gtk::gdk::Key::Left | gtk::gdk::Key::KP_Left => cur.checked_sub(1),
                gtk::gdk::Key::Right | gtk::gdk::Key::KP_Right => (cur + 1 < frames.len()).then_some(cur + 1),
                gtk::gdk::Key::Home => Some(0),
                gtk::gdk::Key::End => frames.len().checked_sub(1),
                _ => return glib::Propagation::Proceed,
            };
            if let Some(t) = target {
                frames[t].grab_focus();
                Self::scroll_to(&st, t);
            }
            glib::Propagation::Stop
        });
        overlay.add_controller(keys);
        overlay.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match Self::st(widget) {
            Some(st) => {
                Self::apply(&st, new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(st) = Self::st(widget) else { return };
        let weak = Rc::downgrade(&st);
        let mut s = st.borrow_mut();
        let mut old = std::mem::take(&mut s.frames);
        let n = children.len();
        let mut frames = Vec::with_capacity(n);
        for (i, c) in children.iter().enumerate() {
            let frame = match old.iter().position(|(k, _)| k == c.key) {
                Some(p) => old.remove(p).1,
                None => {
                    // Horizontal and homogeneous: the single child fills the frame's width and
                    // height, so cards in a carousel line up (upstream `height: 100%`).
                    let f = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                    f.set_homogeneous(true);
                    f.add_css_class("openui-carousel-item");
                    f.set_focusable(true);
                    let focus = gtk::EventControllerFocus::new();
                    let w = weak.clone();
                    let fw = f.downgrade();
                    focus.connect_enter(move |_| {
                        let (Some(st), Some(f)) = (w.upgrade(), fw.upgrade()) else { return };
                        let idx = st.borrow().frames.iter().position(|(_, x)| x == &f);
                        if let Some(i) = idx {
                            Self::scroll_to(&st, i);
                        }
                    });
                    f.add_controller(focus);
                    f
                }
            };
            // The frame holds exactly this child (a replaced child widget is swapped in).
            if frame.first_child().as_ref() != Some(c.widget) {
                while let Some(old_child) = frame.first_child() {
                    frame.remove(&old_child);
                }
                if c.widget.parent().is_none() {
                    frame.append(c.widget);
                }
            }
            frame.update_property(&[gtk::accessible::Property::Label(&format!("Item {} of {n}", i + 1))]);
            frames.push((c.key.clone(), frame));
        }
        let list: Vec<gtk::Widget> = frames.iter().map(|(_, f)| f.clone().upcast()).collect();
        sync_parented_children(s.track.upcast_ref(), &list);
        s.frames = frames;
        Self::update_nav(&s);
    }

    fn dispose(&self, widget: &gtk::Widget, _ctx: &NodeContext) {
        if let Some(st) = Self::st(widget)
            && let Some(id) = st.borrow_mut().snap.take()
        {
            id.remove();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Popover

pub(crate) struct PopoverState {
    button: gtk::MenuButton,
    trigger: OpenUiLayout,
    trigger_text: gtk::Label,
    content: OpenUiLayout,
    content_text: gtk::Label,
}

/// `Popover`: a flat `GtkMenuButton` whose child is the trigger (text or nodes) and whose
/// `GtkPopover` holds the content. Controls inside the trigger are shown but not interactive
/// (the trigger is already a button), matching upstream's "plain trigger".
struct PopoverFactory;

impl PopoverFactory {
    fn apply(st: &PopoverState, node: &RenderNode) {
        let trigger = node.str_prop("trigger").map(str::to_string);
        st.trigger_text.set_visible(trigger.is_some());
        st.trigger_text.set_text(trigger.as_deref().unwrap_or(""));
        let content = node.str_prop("content").map(str::to_string);
        st.content_text.set_visible(content.is_some());
        st.content_text.set_text(content.as_deref().unwrap_or(""));
        let name = trigger.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "Show details".into());
        st.button.update_property(&[gtk::accessible::Property::Label(&name)]);
        if let Some(inner) = st.button.first_child() {
            inner.update_property(&[gtk::accessible::Property::Label(&name)]); // the focusable part
        }
    }
}

impl ComponentFactory for PopoverFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let button = gtk::MenuButton::new();
        button.add_css_class("openui-popover");
        button.set_has_frame(false);
        button.set_halign(gtk::Align::Start);
        let trigger =
            OpenUiLayout::new(Mode::Flex(Flex { row: true, gap: Some(4.0), align: Align::Center, ..Flex::default() }));
        trigger.add_css_class("openui-popover-trigger-box");
        trigger.set_can_target(false);
        trigger.set_can_focus(false);
        let trigger_text = gtk::Label::new(None);
        trigger_text.add_css_class("openui-popover-trigger-text");
        trigger_text.set_parent(&trigger);
        button.set_child(Some(&trigger));
        if let Some(inner) = button.first_child() {
            inner.add_css_class("openui-popover-trigger");
        }
        let content = OpenUiLayout::new(Mode::Flex(Flex { row: false, gap: Some(8.0), ..Flex::default() }));
        content.add_css_class("openui-popover-content");
        let content_text = gtk::Label::new(None);
        content_text.set_wrap(true);
        content_text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        content_text.set_max_width_chars(42);
        content_text.set_xalign(0.0);
        content_text.set_parent(&content);
        let popover = gtk::Popover::new();
        popover.set_child(Some(&content));
        button.set_popover(Some(&popover));
        let st = PopoverState { button: button.clone(), trigger, trigger_text, content, content_text };
        Self::apply(&st, node);
        set_state(&button, st);
        button.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match state::<PopoverState>(widget) {
            Some(st) => {
                Self::apply(&st.borrow(), new);
                UpdateOutcome::Updated
            }
            None => UpdateOutcome::Replace,
        }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(st) = state::<PopoverState>(widget) else { return };
        let st = st.borrow();
        let mut trigger = vec![st.trigger_text.clone().upcast::<gtk::Widget>()];
        trigger.extend(slot_widgets(children, "trigger"));
        sync_parented_children(st.trigger.upcast_ref(), &trigger);
        let mut content = vec![st.content_text.clone().upcast::<gtk::Widget>()];
        content.extend(slot_widgets(children, "content"));
        sync_parented_children(st.content.upcast_ref(), &content);
    }
}

/// `background` (a color token, or a CSS color parsed and validated into a generated class,
/// with readable ink on it) and `radius` (a token, a number of pixels or a CSS length) of a Box
/// or a Pressable (upstream's shared `bg`/`onColor`/`radius` helpers). Returns the radius class.
pub(crate) fn apply_background_and_radius(w: &gtk::Widget, node: &RenderNode) -> Option<String> {
    // Background: a token class, or a generated class from the parsed color; text on a raw
    // color switches to dark or light ink so it stays readable.
    let (bg, on) = match color(node.str_prop("background"), BG_TOKENS) {
        Some(ColorValue::Token(t)) => (Some(format!("openui-bg-{t}")), None),
        Some(ColorValue::Raw(c)) => (
            Some(raw_class(RawRule::Bg(c))),
            Some(if style::is_light(&c) { "openui-on-light" } else { "openui-on-dark" }),
        ),
        None => (None, None),
    };
    // Both groups share the "openui-bg-"/"openui-raw-bg-" prefixes; clear both, then set.
    set_class_group(w, "openui-bg-", None);
    set_class_group(w, "openui-raw-bg-", None);
    if let Some(c) = &bg {
        w.add_css_class(c);
    }
    set_class_group(w, "openui-on-", on);
    let radius = match node.prop("radius") {
        Some(PropValue::String(s)) if ["sm", "md", "lg", "xl", "full"].contains(&s.as_str()) => {
            Some(format!("openui-radius-{s}"))
        }
        Some(PropValue::Number(n)) if n.is_finite() => Some(raw_class(RawRule::Radius(n.max(0.0).round() as u32))),
        Some(PropValue::String(s)) => match length(Some(&PropValue::String(s.clone()))) {
            Some(Length::Px(px)) => Some(raw_class(RawRule::Radius(px.round() as u32))),
            _ => None,
        },
        _ => None,
    };
    set_class_group(w, "openui-radius-", None);
    set_class_group(w, "openui-raw-radius-", None);
    if let Some(c) = &radius {
        w.add_css_class(c);
    }
    radius
}
