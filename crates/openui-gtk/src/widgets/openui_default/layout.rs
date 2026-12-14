//! Layout components of the default library: `Stack`, `Card`, `Separator`, `Tabs`/`TabItem`,
//! `Accordion`/`AccordionItem`, `Steps` (its items are normalized into `OpenUiStep` nodes),
//! `Carousel` (slides normalized into `Stack`s on the Intelligent UI carousel track), `Modal`
//! and `Buttons`.

use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, Registry, UpdateOutcome, sync_box_children};
use crate::widgets::layout_widget::{Align, Flex, Flow, Justify, Mode, OpenUiLayout, Padding, SelfSize};
use crate::widgets::style::{
    Length, set_class_group, set_state, slot_widgets, state, sync_parented_children, toggle_class,
};

pub(super) fn register(r: &mut Registry) {
    r.insert("Stack", Rc::new(FlexFactory { card: false }));
    r.insert("Card", Rc::new(FlexFactory { card: true }));
    r.insert("Separator", Rc::new(SeparatorFactory));
    r.insert("Buttons", Rc::new(ButtonsFactory));
    r.insert("Tabs", Rc::new(TabsFactory));
    r.insert("Accordion", Rc::new(AccordionFactory));
    r.insert("TabItem", Rc::new(PanelFactory));
    r.insert("AccordionItem", Rc::new(PanelFactory));
    r.insert("Steps", Rc::new(ColumnFactory { class: "openui-d-steps", spacing: 0 }));
    r.insert("OpenUiStep", Rc::new(StepFactory));
    r.insert("Modal", Rc::new(ModalFactory));
}

/// Gap tokens (upstream `Stack`/`Card` `gap`) in pixels.
pub(super) fn gap_px(token: Option<&str>) -> Option<f64> {
    Some(match token? {
        "none" => 0.0,
        "xs" => 4.0,
        "s" => 8.0,
        "m" => 12.0,
        "l" => 18.0,
        "xl" => 24.0,
        "2xl" => 32.0,
        _ => return None,
    })
}

/// `Stack(children, direction, gap, align, justify, wrap)` and `Card(children, variant, ...)`:
/// the SDK's flex container. `justify` `around`/`evenly` share space like `between`, and
/// `align: "baseline"` centers (GTK has no cross-widget baseline here).
struct FlexFactory {
    card: bool,
}

impl FlexFactory {
    fn flex(&self, node: &RenderNode) -> Flex {
        let row = node.str_prop("direction") == Some("row");
        let gap =
            gap_px(node.str_prop("gap")).or(if self.card { Some(12.0) } else { Some(if row { 12.0 } else { 16.0 }) });
        let align = match node.str_prop("align") {
            Some("baseline") => Some(Align::Center),
            other => Align::parse(other),
        }
        .unwrap_or(if row { Align::Center } else { Align::Stretch });
        let justify = match node.str_prop("justify") {
            Some("around" | "evenly") => Justify::Between,
            other => Justify::parse(other).unwrap_or_default(),
        };
        let wrap = row && node.bool_prop("wrap") == Some(true);
        Flex { row, gap, flow: if self.card { Flow::Card } else { Flow::Article }, align, justify, wrap }
    }

    fn apply(&self, w: &OpenUiLayout, node: &RenderNode) {
        w.set_mode(Mode::Flex(self.flex(node)));
        toggle_class(w, "openui-wrap", node.bool_prop("wrap") == Some(true));
        if self.card {
            let variant = match node.str_prop("variant") {
                Some("sunk") => "sunk",
                Some("clear") => "clear",
                _ => "card",
            };
            set_class_group(w, "openui-d-card-", Some(&format!("openui-d-card-{variant}")));
            w.set_padding(if variant == "clear" { Padding::None } else { Padding::Px(18.0) });
            w.set_self_size(SelfSize { flex: None, width: Some(Length::Percent(1.0)), height: None });
        }
    }
}

impl ComponentFactory for FlexFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let w = OpenUiLayout::new(Mode::Flex(self.flex(node)));
        w.add_css_class(if self.card { "openui-d-card" } else { "openui-d-stack" });
        if self.card {
            w.update_property(&[gtk::accessible::Property::RoleDescription("Card")]);
        }
        self.apply(&w, node);
        w.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        match widget.downcast_ref::<OpenUiLayout>() {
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

/// `Separator(orientation, decorative)`: a native `GtkSeparator`; decorative ones are kept out
/// of the accessibility tree.
struct SeparatorFactory;

impl ComponentFactory for SeparatorFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let vertical = node.str_prop("orientation") == Some("vertical");
        let decorative = node.bool_prop("decorative") != Some(false);
        let o = if vertical { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal };
        let sep: gtk::Separator = if decorative {
            glib::Object::builder()
                .property("accessible-role", gtk::AccessibleRole::None)
                .property("orientation", o)
                .build()
        } else {
            gtk::Separator::new(o)
        };
        sep.add_css_class("openui-divider");
        sep.upcast()
    }

    fn update(&self, _w: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        if old.prop("orientation") == new.prop("orientation") && old.prop("decorative") == new.prop("decorative") {
            UpdateOutcome::Updated
        } else {
            UpdateOutcome::Replace
        }
    }
}

/// `Buttons(buttons, direction)`: a row (wrapping) or a column of buttons.
struct ButtonsFactory;

impl ComponentFactory for ButtonsFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let column = node.str_prop("direction") == Some("column");
        let w = OpenUiLayout::new(Mode::Flex(Flex {
            row: !column,
            gap: Some(8.0),
            flow: Flow::Article,
            align: if column { Align::Stretch } else { Align::Center },
            justify: Justify::Start,
            wrap: !column,
        }));
        w.add_css_class("openui-d-buttons");
        w.upcast()
    }

    fn update(&self, _w: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        if old.prop("direction") == new.prop("direction") { UpdateOutcome::Updated } else { UpdateOutcome::Replace }
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        sync_parented_children(widget, &children.iter().map(|c| c.widget.clone()).collect::<Vec<_>>());
    }
}

/// A plain vertical box that mounts every child in order.
pub(super) struct ColumnFactory {
    pub class: &'static str,
    pub spacing: i32,
}

impl ComponentFactory for ColumnFactory {
    fn create(&self, _node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, self.spacing);
        b.add_css_class(self.class);
        b.upcast()
    }

    fn update(&self, _w: &gtk::Widget, _o: &RenderNode, _n: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        if let Some(b) = widget.downcast_ref::<gtk::Box>() {
            sync_box_children(b, children);
        }
    }
}

/// `TabItem` / `AccordionItem`: the panel holding the item's content; its trigger is drawn by
/// the parent (`Tabs`/`Accordion`), which reads the triggers normalization put on it.
struct PanelFactory;

impl ComponentFactory for PanelFactory {
    fn create(&self, _node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let w = OpenUiLayout::new(Mode::Flex(Flex { gap: Some(12.0), ..Flex::default() }));
        w.add_css_class("openui-d-panel");
        w.upcast()
    }

    fn update(&self, _w: &gtk::Widget, _o: &RenderNode, _n: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        sync_parented_children(widget, &slot_widgets(children, "content"));
    }
}

fn triggers(node: &RenderNode) -> Vec<(String, String)> {
    let t = super::strings(node.prop("triggers"));
    let v = super::strings(node.prop("values"));
    t.into_iter().zip(v).collect()
}

/// `Tabs(items)`: a `GtkStackSwitcher` over a `GtkStack`, one page per `TabItem` (by value).
/// While the reply streams the newest tab is shown until the user picks one.
struct TabsFactory;

struct TabsState {
    stack: gtk::Stack,
    picked: Rc<std::cell::Cell<bool>>,
    titles: Vec<String>,
}

impl TabsFactory {
    fn titles(st: &TabsState) {
        for (i, title) in st.titles.iter().enumerate() {
            if let Some(page) = st.stack.pages().item(i as u32).and_downcast::<gtk::StackPage>() {
                page.set_title(title);
            }
        }
    }
}

impl ComponentFactory for TabsFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let outer = gtk::Box::new(gtk::Orientation::Vertical, 12);
        outer.add_css_class("openui-d-tabs");
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_vhomogeneous(false);
        stack.set_hhomogeneous(false);
        stack.set_interpolate_size(true);
        let switcher = gtk::StackSwitcher::new();
        switcher.set_stack(Some(&stack));
        switcher.set_halign(gtk::Align::Start);
        switcher.add_css_class("openui-d-tab-strip");
        outer.append(&switcher);
        outer.append(&stack);
        let picked = Rc::new(std::cell::Cell::new(false));
        let p = picked.clone();
        let gesture = gtk::GestureClick::new();
        gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
        gesture.connect_pressed(move |_, _, _, _| p.set(true));
        switcher.add_controller(gesture);
        let titles = triggers(node).into_iter().map(|t| t.0).collect();
        set_state(&outer, TabsState { stack, picked, titles });
        outer.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(st) = state::<TabsState>(widget) else { return UpdateOutcome::Replace };
        st.borrow_mut().titles = triggers(new).into_iter().map(|t| t.0).collect();
        Self::titles(&st.borrow());
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], ctx: &NodeContext) {
        let Some(st) = state::<TabsState>(widget) else { return };
        let st = st.borrow();
        let panels = slot_widgets(children, "items");
        // Remove pages that left, then add new ones in order (pages that stay are not moved).
        let mut page = st.stack.first_child();
        while let Some(p) = page {
            page = p.next_sibling();
            if !panels.contains(&p) {
                st.stack.remove(&p);
            }
        }
        let mut added = false;
        for (i, w) in panels.iter().enumerate() {
            if w.parent().as_ref() != Some(st.stack.upcast_ref()) {
                st.stack.add_titled(w, Some(&format!("tab{i}-{}", glib::random_int())), "");
                added = true;
            }
        }
        Self::titles(&st);
        if added && !st.picked.get() && ctx.handle().is_streaming() {
            if let Some(last) = panels.last() {
                st.stack.set_visible_child(last);
            }
        } else if added
            && !st.picked.get()
            && let Some(first) = panels.first()
        {
            st.stack.set_visible_child(first);
        }
    }
}

/// `Accordion(items)`: one `GtkExpander` per `AccordionItem`; the first opens, and while the reply
/// streams the newest one opens until the user toggles one.
struct AccordionFactory;

struct AccordionState {
    expanders: Vec<(gtk::Widget, gtk::Expander)>,
    touched: Rc<std::cell::Cell<bool>>,
    titles: Vec<String>,
}

impl ComponentFactory for AccordionFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let b = gtk::Box::new(gtk::Orientation::Vertical, 0);
        b.add_css_class("openui-d-accordion");
        let titles = triggers(node).into_iter().map(|t| t.0).collect();
        set_state(&b, AccordionState { expanders: Vec::new(), touched: Rc::new(std::cell::Cell::new(false)), titles });
        b.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(st) = state::<AccordionState>(widget) else { return UpdateOutcome::Replace };
        let titles: Vec<String> = triggers(new).into_iter().map(|t| t.0).collect();
        for (title, (_, e)) in titles.iter().zip(st.borrow().expanders.iter()) {
            e.set_label(Some(title));
        }
        st.borrow_mut().titles = titles;
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], ctx: &NodeContext) {
        let (Some(st), Some(b)) = (state::<AccordionState>(widget), widget.downcast_ref::<gtk::Box>()) else { return };
        let panels = slot_widgets(children, "items");
        let mut st = st.borrow_mut();
        let titles = st.titles.clone();
        let old = std::mem::take(&mut st.expanders);
        let mut next = Vec::new();
        let mut opened_new = false;
        for (i, p) in panels.iter().enumerate() {
            let e = match old.iter().find(|(w, _)| w == p) {
                Some((_, e)) => e.clone(),
                None => {
                    let e = gtk::Expander::new(None);
                    e.add_css_class("openui-d-accordion-item");
                    if let Some(parent) = p.parent().and_downcast::<gtk::Expander>() {
                        parent.set_child(None::<&gtk::Widget>);
                    }
                    e.set_child(Some(p));
                    let t = st.touched.clone();
                    e.connect_activate(move |_| t.set(true));
                    opened_new = true;
                    e
                }
            };
            let title = titles.get(i).map_or("", String::as_str);
            e.set_label(Some(title));
            e.update_property(&[gtk::accessible::Property::Label(title)]);
            next.push((p.clone(), e));
        }
        for (w, e) in &old {
            if !panels.contains(w) {
                e.set_child(None::<&gtk::Widget>);
                b.remove(e);
            }
        }
        // Order the expanders like the panels.
        let mut prev: Option<gtk::Widget> = None;
        for (_, e) in &next {
            if e.parent().is_none() {
                b.insert_child_after(e, prev.as_ref());
            } else {
                b.reorder_child_after(e, prev.as_ref());
            }
            prev = Some(e.clone().upcast());
        }
        if opened_new && !st.touched.get() {
            let open = if ctx.handle().is_streaming() { next.len().saturating_sub(1) } else { 0 };
            for (i, (_, e)) in next.iter().enumerate() {
                e.set_expanded(i == open);
            }
        }
        st.expanders = next;
    }
}

/// One step: a numbered marker on a rail, the title and the details (a Markdown child).
struct StepFactory;

struct StepParts {
    number: gtk::Label,
    title: gtk::Label,
    body: gtk::Box,
}

impl ComponentFactory for StepFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.add_css_class("openui-d-step");
        let rail = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let number = gtk::Label::new(None);
        number.add_css_class("openui-d-step-number");
        number.set_valign(gtk::Align::Start);
        number.set_halign(gtk::Align::Center);
        let line = gtk::Box::new(gtk::Orientation::Vertical, 0);
        line.add_css_class("openui-d-step-line");
        line.set_vexpand(true);
        line.set_halign(gtk::Align::Center);
        rail.append(&number);
        rail.append(&line);
        let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
        col.set_hexpand(true);
        let title = super::content::label("openui-d-step-title");
        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        col.append(&title);
        col.append(&body);
        row.append(&rail);
        row.append(&col);
        set_state(&row, StepParts { number, title, body });
        self.update(row.upcast_ref(), node, node, _ctx);
        row.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(p) = state::<StepParts>(widget) else { return UpdateOutcome::Replace };
        let p = p.borrow();
        p.number.set_text(&new.f64_prop("index").map(|n| format!("{n}")).unwrap_or_default());
        p.title.set_text(&super::text(new, "title").unwrap_or_default());
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        if let Some(p) = state::<StepParts>(widget) {
            sync_box_children(&p.borrow().body, children);
        }
    }
}

/// `Carousel(children: [[...], ...], variant)`: each slide (normalized into a `Stack`) is an
/// item of the Intelligent UI carousel track, with its previous/next buttons and snapping.
pub(super) struct DefaultCarousel {
    pub inner: Rc<dyn ComponentFactory>,
}

impl ComponentFactory for DefaultCarousel {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let w = self.inner.create(node, ctx);
        w.add_css_class("openui-d-carousel");
        toggle_class(&w, "openui-d-carousel-sunk", node.str_prop("variant") == Some("sunk"));
        w
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        toggle_class(widget, "openui-d-carousel-sunk", new.str_prop("variant") == Some("sunk"));
        self.inner.update(widget, old, new, ctx)
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], ctx: &NodeContext) {
        self.inner.mount_children(widget, children, ctx);
    }

    fn dispose(&self, widget: &gtk::Widget, ctx: &NodeContext) {
        self.inner.dispose(widget, ctx);
    }
}

/// `Modal(title, open, children, size)`: a modal `GtkWindow` over the host window. Bound
/// `open` shows and hides it; closing (X or Escape) writes `false` back. Without a binding it
/// shows once and stays closed after the user closes it.
struct ModalFactory;

struct ModalState {
    window: gtk::Window,
    body: gtk::Box,
    closed_by_user: Rc<std::cell::Cell<bool>>,
    node: RenderNode,
}

fn modal_open(node: &RenderNode) -> bool {
    match node.prop("open") {
        Some(PropValue::Binding { value, .. }) => value == &serde_json::Value::Bool(true),
        Some(PropValue::Bool(b)) => *b,
        None | Some(PropValue::Null) => true,
        _ => false,
    }
}

fn modal_sync(anchor: &gtk::Widget, st: &ModalState) {
    let node = &st.node;
    {
        st.window.set_title(Some(&super::text(node, "title").unwrap_or_default()));
        let width = match node.str_prop("size") {
            Some("sm") => 420,
            Some("lg") => 820,
            _ => 600,
        };
        st.window.set_default_size(width, -1);
        let bound = matches!(node.prop("open"), Some(PropValue::Binding { .. }));
        let open = modal_open(node) && (bound || !st.closed_by_user.get());
        if open {
            if let Some(root) = anchor.root().and_downcast::<gtk::Window>() {
                st.window.set_transient_for(Some(&root));
            }
            if !st.window.is_visible() && anchor.root().is_some() {
                st.window.present();
            }
        } else if st.window.is_visible() {
            st.window.set_visible(false);
        }
    }
}

impl ComponentFactory for ModalFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        // The in-page anchor: empty, so the page flows as if the modal were not there.
        let anchor = gtk::Box::new(gtk::Orientation::Vertical, 0);
        anchor.add_css_class("openui-d-modal-anchor");
        let window = gtk::Window::builder().modal(true).hide_on_close(true).resizable(true).build();
        window.add_css_class("openui-d-modal");
        let view = gtk::Box::new(gtk::Orientation::Vertical, 0);
        // The dialog gets the view's theme classes so its content looks the same.
        view.add_css_class("openui-view");
        crate::theme::apply(view.upcast_ref(), ctx.theme());
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
        scroll.set_propagate_natural_height(true);
        scroll.set_max_content_height(640);
        let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
        body.add_css_class("openui-d-modal-body");
        scroll.set_child(Some(&body));
        view.append(&scroll);
        window.set_child(Some(&view));
        let closed_by_user = Rc::new(std::cell::Cell::new(false));
        let h = ctx.handle().clone();
        let c = closed_by_user.clone();
        window.connect_close_request(move |_| {
            c.set(true);
            h.user_input("open", "modal", serde_json::Value::Bool(false));
            glib::Propagation::Proceed
        });
        set_state(&anchor, ModalState { window, body, closed_by_user, node: node.clone() });
        // Present once the anchor is in a window (its transient parent).
        anchor.connect_map(move |a| {
            if let Some(st) = state::<ModalState>(a) {
                modal_sync(a.upcast_ref(), &st.borrow());
            }
        });
        anchor.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(st) = state::<ModalState>(widget) else { return UpdateOutcome::Replace };
        if matches!(new.prop("open"), Some(PropValue::Binding { value: serde_json::Value::Bool(true), .. })) {
            st.borrow().closed_by_user.set(false);
        }
        st.borrow_mut().node = new.clone();
        modal_sync(widget, &st.borrow());
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        if let Some(st) = state::<ModalState>(widget) {
            sync_box_children(&st.borrow().body, children);
        }
    }

    fn dispose(&self, widget: &gtk::Widget, _ctx: &NodeContext) {
        if let Some(st) = state::<ModalState>(widget) {
            let st = st.borrow();
            st.window.set_visible(false);
            st.window.destroy();
        }
    }
}

/// Test hook: the dialog window of a `Modal` widget.
pub fn modal_window(widget: &gtk::Widget) -> Option<gtk::Window> {
    state::<ModalState>(widget).map(|s| s.borrow().window.clone())
}
