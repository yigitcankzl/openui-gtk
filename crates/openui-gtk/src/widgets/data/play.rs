//! `Flashcard(front, back, hint?)` and `Celebration(when)`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use super::markdown::inline_markup;
use super::paint::{Palette, rounded_rect, set_source};
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, MountedChild, NodeContext, UpdateOutcome};
use crate::session::NodeHandle;
use crate::widgets::layout_widget::{Align, Flex, Mode, OpenUiLayout};
use crate::widgets::style::{slot_widgets, sync_parented_children};

// ------------------------------------------------------------------ Flashcard

/// A face: a large inline-markdown word (string) or the mounted slot nodes.
fn face(side: &str) -> (gtk::Box, gtk::Label, OpenUiLayout) {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 8);
    page.add_css_class("openui-flashcard-face");
    page.add_css_class(&format!("openui-flashcard-{side}"));
    page.set_valign(gtk::Align::Center);
    page.set_vexpand(true);
    let word = gtk::Label::new(None);
    word.add_css_class("openui-flashcard-word");
    word.set_wrap(true);
    word.set_justify(gtk::Justification::Center);
    word.set_use_markup(true);
    // Node faces lay out like an upstream face: a centered column with an 8px gap.
    let nodes = OpenUiLayout::new(Mode::Flex(Flex { gap: Some(8.0), align: Align::Center, ..Flex::default() }));
    nodes.set_halign(gtk::Align::Center);
    page.append(&word);
    page.append(&nodes);
    (page, word, nodes)
}

/// The widgets of a flashcard (reached from `update` and `mount_children`).
struct Card {
    stack: gtk::Stack,
    front_word: gtk::Label,
    front_nodes: OpenUiLayout,
    back_word: gtk::Label,
    back_nodes: OpenUiLayout,
    hint: gtk::Label,
}

fn card_of(widget: &gtk::Widget) -> Option<Rc<Card>> {
    super::area::DataBox::state_of::<Card>(&widget.first_child()?)
}

fn set_word(label: &gtk::Label, v: Option<&PropValue>) {
    let text = match v {
        Some(PropValue::String(s)) => Some(s.as_str()),
        _ => None,
    };
    label.set_visible(text.is_some());
    label.set_markup(&text.map(inline_markup).unwrap_or_default());
}

fn card_apply(card: &Card, node: &RenderNode) {
    set_word(&card.front_word, node.prop("front"));
    set_word(&card.back_word, node.prop("back"));
    let hint = node.str_prop("hint").filter(|h| !h.trim().is_empty()).unwrap_or("Tap to flip");
    card.hint.set_text(hint);
    if let Some(button) = card.stack.ancestor(gtk::ToggleButton::static_type()) {
        name_card(card, &button);
    }
}

/// The toggle's accessible name is the side it shows (text faces; "front"/"back" for faces
/// made of components), its description the hint (M5 AT-SPI check).
fn name_card(card: &Card, button: &gtk::Widget) {
    let back = button.downcast_ref::<gtk::ToggleButton>().is_some_and(|b| b.is_active());
    let (word, side) = if back { (&card.back_word, "Back") } else { (&card.front_word, "Front") };
    let text = word.text();
    let name =
        if word.is_visible() && !text.trim().is_empty() { text.to_string() } else { format!("Flashcard, {side}") };
    button.update_property(&[
        gtk::accessible::Property::Label(&name),
        gtk::accessible::Property::Description(&card.hint.text()),
    ]);
}

/// `Flashcard` factory: a toggle button (pressed = showing the back) around a stack that
/// turns over with GTK's rotate transition (none when animations are off).
pub struct FlashcardFactory;

impl ComponentFactory for FlashcardFactory {
    fn create(&self, node: &RenderNode, _ctx: &NodeContext) -> gtk::Widget {
        let button = gtk::ToggleButton::new();
        button.add_css_class("openui-flashcard");
        button.set_hexpand(true);
        let holder = super::area::DataBox::new(gtk::Orientation::Vertical, 0, gtk::AccessibleRole::Group);
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::RotateLeftRight);
        stack.set_transition_duration(450);
        stack.set_vexpand(true);
        let (front, front_word, front_nodes) = face("front");
        let hint = gtk::Label::new(None);
        hint.add_css_class("openui-flashcard-hint");
        let front_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        front_page.append(&front);
        front_page.append(&hint);
        let (back, back_word, back_nodes) = face("back");
        stack.add_named(&front_page, Some("front"));
        stack.add_named(&back, Some("back"));
        holder.append(&stack);
        button.set_child(Some(&holder));
        let card = Rc::new(Card { stack: stack.clone(), front_word, front_nodes, back_word, back_nodes, hint });
        holder.set_state(card.clone());
        let named = Rc::downgrade(&card);
        button.connect_toggled(move |b| {
            stack.set_visible_child_name(if b.is_active() { "back" } else { "front" });
            if let Some(card) = named.upgrade() {
                name_card(&card, b.upcast_ref());
            }
        });
        card_apply(&card, node);
        name_card(&card, button.upcast_ref());
        button.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        let Some(card) = card_of(widget) else { return UpdateOutcome::Replace };
        card_apply(&card, new);
        UpdateOutcome::Updated
    }

    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], _ctx: &NodeContext) {
        let Some(card) = card_of(widget) else { return };
        let front = slot_widgets(children, "front");
        let back = slot_widgets(children, "back");
        sync_parented_children(card.front_nodes.upcast_ref(), &front);
        sync_parented_children(card.back_nodes.upcast_ref(), &back);
        card.front_nodes.set_visible(!front.is_empty());
        card.back_nodes.set_visible(!back.is_empty());
        let _ = &card.stack;
    }
}

/// Test hook: (showing the back, front word, back word, hint).
pub fn flashcard_info(widget: &gtk::Widget) -> Option<(bool, String, String, String)> {
    let card = card_of(widget)?;
    Some((
        card.stack.visible_child_name().as_deref() == Some("back"),
        card.front_word.text().to_string(),
        card.back_word.text().to_string(),
        card.hint.text().to_string(),
    ))
}

// ---------------------------------------------------------------- Celebration

/// Confetti pieces per burst and the burst length (upstream).
pub const PIECES: usize = 70;
pub const BURST_MS: u64 = 2200;

/// Where piece `i` is at `ms` into the burst, on a `w`×`h` page: (x, y, angle, alpha), or
/// `None` before it starts (pure; upstream's CSS keyframes in numbers).
pub fn piece_at(i: usize, ms: f64, w: f64, h: f64) -> Option<(f64, f64, f64, f64)> {
    let delay = (i % 10) as f64 * 40.0;
    let dur = 1200.0 + ((i * 53) % 900) as f64;
    let t = (ms - delay) / dur;
    if t < 0.0 {
        return None;
    }
    let t = t.min(1.0);
    // cubic-bezier(0.2, 0.6, 0.4, 1) is close to an ease-out.
    let e = 1.0 - (1.0 - t).powf(2.2);
    let x0 = ((i * 37) % 100) as f64 / 100.0 * w;
    let drift = ((i * 71) % 200) as f64 - 100.0;
    let spin = ((i * 97) % 720) as f64;
    Some((x0 + drift * e, -12.0 + (h * 1.05 + 12.0) * e, spin.to_radians() * e, 1.0 - 0.3 * e))
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Confetti {
        pub started: Cell<Option<i64>>,
        pub now: Cell<i64>,
        pub tick: RefCell<Option<gtk::TickCallbackId>>,
        pub was: Cell<Option<bool>>,
        pub acted: Rc<Cell<bool>>,
        pub controllers: RefCell<Vec<(glib::WeakRef<gtk::Widget>, gtk::EventController)>>,
        pub bursts: Cell<u32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Confetti {
        const NAME: &'static str = "OpenUiConfetti";
        type Type = super::Confetti;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Confetti {}

    impl WidgetImpl for Confetti {
        fn root(&self) {
            self.parent_root();
            // Count a click or key press anywhere in the window as the user acting (upstream
            // only celebrates what the user just did, never a restored state).
            let obj = self.obj();
            if let Some(root) = obj.root() {
                let ctl = gtk::EventControllerLegacy::new();
                ctl.set_propagation_phase(gtk::PropagationPhase::Capture);
                let acted = self.acted.clone();
                ctl.connect_event(move |_, ev| {
                    if matches!(
                        ev.event_type(),
                        gtk::gdk::EventType::ButtonPress
                            | gtk::gdk::EventType::KeyPress
                            | gtk::gdk::EventType::TouchBegin
                    ) {
                        acted.set(true);
                    }
                    glib::Propagation::Proceed
                });
                let w: gtk::Widget = root.upcast();
                w.add_controller(ctl.clone());
                self.controllers.borrow_mut().push((w.downgrade(), ctl.upcast()));
            }
        }

        fn unroot(&self) {
            self.obj().release();
            self.parent_unroot();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let Some(start) = self.started.get() else { return };
            let Some(root) = obj.root() else { return };
            let root_w: &gtk::Widget = root.upcast_ref();
            let Some(origin) = obj.compute_point(root_w, &gtk::graphene::Point::new(0.0, 0.0)) else { return };
            let (w, h) = (root_w.width() as f32, root_w.height() as f32);
            // Draw over the whole window, not just this (zero-size) widget.
            let rect = gtk::graphene::Rect::new(-origin.x(), -origin.y(), w, h);
            let cr = snapshot.append_cairo(&rect);
            cr.translate(-origin.x() as f64, -origin.y() as f64);
            let pal = Palette::of(&*obj);
            let ms = (self.now.get() - start) as f64 / 1000.0;
            for i in 0..PIECES {
                if let Some((x, y, angle, alpha)) = piece_at(i, ms, w as f64, h as f64) {
                    let _ = cr.save();
                    cr.translate(x + 4.0, y + 6.0);
                    cr.rotate(angle);
                    rounded_rect(&cr, -4.0, -6.0, 8.0, 12.0, 2.0);
                    set_source(&cr, &pal.chart(i), alpha);
                    let _ = cr.fill();
                    let _ = cr.restore();
                }
            }
        }
    }
}

glib::wrapper! {
    /// A zero-size widget that draws a confetti burst over its window.
    pub struct Confetti(ObjectSubclass<imp::Confetti>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Confetti {
    fn new() -> Self {
        let w: Self = glib::Object::builder().property("accessible-role", gtk::AccessibleRole::Presentation).build();
        w.set_can_target(false);
        w.set_visible(false);
        w
    }

    /// Starts a burst unless animations are off (reduced motion: no confetti, as upstream).
    fn burst(&self) {
        let imp = self.imp();
        let animations = self.settings().is_gtk_enable_animations();
        imp.bursts.set(imp.bursts.get() + 1);
        if !animations {
            return;
        }
        self.stop();
        self.set_visible(true);
        imp.started.set(None);
        let id = self.add_tick_callback(|w, clock| {
            let imp = w.imp();
            let now = clock.frame_time();
            let start = match imp.started.get() {
                Some(s) => s,
                None => {
                    imp.started.set(Some(now));
                    now
                }
            };
            imp.now.set(now);
            w.queue_draw();
            if now - start >= (BURST_MS * 1000) as i64 {
                imp.tick.borrow_mut().take();
                w.finish_burst();
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
        *imp.tick.borrow_mut() = Some(id);
    }

    fn finish_burst(&self) {
        self.imp().started.set(None);
        self.set_visible(false);
    }

    fn stop(&self) {
        if let Some(id) = self.imp().tick.borrow_mut().take() {
            id.remove();
        }
        self.finish_burst();
    }

    /// Stops the burst and removes the window controller.
    fn release(&self) {
        self.stop();
        for (w, c) in self.imp().controllers.borrow_mut().drain(..) {
            if let Some(w) = w.upgrade() {
                w.remove_controller(&c);
            }
        }
    }

    fn observe(&self, when: bool, handle: &NodeHandle) {
        let imp = self.imp();
        // While the answer streams, changes only move the baseline (upstream `paused`).
        if handle.is_streaming() {
            imp.was.set(Some(when));
            return;
        }
        if imp.was.get() == Some(false) && when && imp.acted.get() {
            self.burst();
        }
        imp.was.set(Some(when));
    }

    pub fn is_bursting(&self) -> bool {
        self.imp().tick.borrow().is_some()
    }

    pub fn bursts(&self) -> u32 {
        self.imp().bursts.get()
    }

    pub fn mark_acted(&self) {
        self.imp().acted.set(true);
    }
}

fn when_of(node: &RenderNode) -> bool {
    match node.prop("when") {
        Some(PropValue::Binding { value, .. }) => value.as_bool() == Some(true),
        Some(v) => v.as_bool() == Some(true),
        None => false,
    }
}

/// `Celebration` factory.
pub struct CelebrationFactory;

impl ComponentFactory for CelebrationFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let c = Confetti::new();
        c.observe(when_of(node), ctx.handle());
        c.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        let Some(c) = widget.downcast_ref::<Confetti>() else { return UpdateOutcome::Replace };
        c.observe(when_of(new), ctx.handle());
        UpdateOutcome::Updated
    }

    fn dispose(&self, widget: &gtk::Widget, _ctx: &NodeContext) {
        if let Some(c) = widget.downcast_ref::<Confetti>() {
            c.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confetti_falls_within_the_burst() {
        // Staggered starts; pieces that fit the burst land past the bottom, the slowest are
        // cut off mid-fall when it ends (as upstream's 2.2 s timeout).
        assert!(piece_at(0, 0.0, 800.0, 600.0).is_some());
        assert!(piece_at(9, 100.0, 800.0, 600.0).is_none(), "piece 9 starts at 360 ms");
        let mut landed = 0;
        for i in 0..PIECES {
            let (x, y, _, a) = piece_at(i, BURST_MS as f64, 800.0, 600.0).unwrap();
            assert!((-100.0..=900.0).contains(&x));
            assert!(y > 300.0, "piece {i} at y={y}");
            if (a - 0.7).abs() < 1e-9 {
                assert!(y >= 600.0);
                landed += 1;
            }
        }
        assert!(landed > PIECES / 2, "{landed}");
        let (_, y0, ..) = piece_at(3, 120.0, 800.0, 600.0).unwrap();
        let (_, y1, ..) = piece_at(3, 600.0, 800.0, 600.0).unwrap();
        assert!(y1 > y0);
    }
}
