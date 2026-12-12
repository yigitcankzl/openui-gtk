//! Native motion: enter transitions, count-up numbers and sliding reorders.
//!
//! One [`Animator`] per view drives every animation of that view from a single GTK tick
//! callback on the view's root widget (the frame clock), so motion never parses, evaluates or
//! reconciles anything: it only sets widget opacity, label text and the transform the SDK's own
//! layout container (`OpenUiLayout`) applies when it allocates a child. The tick callback exists
//! only while something moves.
//!
//! What moves:
//! - **Enter**: a widget created by a render whose parent widget already existed fades in and
//!   rises 10 px while scaling from 0.97 (a damped spring); siblings created in the same render
//!   are staggered by 35 ms (at most 8 steps).
//! - **Count-up**: when a mounted `Title`, `Text` or `Badge` changes from one numeric text to
//!   another with the same words around the numbers ("0 units" → "25 units",
//!   "$1,200.50" → "$980.00"), the numbers tween; the last frame sets the exact new text.
//!   Never while the program is still streaming.
//! - **Slide**: when the children of an `OpenUiLayout` change (reorder, insert, remove), the
//!   children that stay slide from their old to their new position (FLIP).
//! - **Press**: buttons, pressables and radio cards scale down slightly while pressed. That one
//!   is a CSS transition in `theme.rs`, scoped to the `openui-motion` class this module sets.
//!
//! Motion is on when the view's [`crate::ViewOptions::motion`] is true **and** the desktop's
//! `gtk-enable-animations` setting is true (followed live) **and** the view is mapped. A view
//! rendered while hidden appears without motion. Removed widgets disappear at once (no exit
//! animation: a disposed widget is never kept or reused). Opacity and transforms never move
//! focus, the caret, the selection or a scroll position.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU8, Ordering};

use gtk::glib;
use gtk::prelude::*;

use crate::widgets::layout_widget::OpenUiLayout;

/// Enter: opacity and transform duration (ms).
pub(crate) const ENTER_MS: i64 = 320;
/// Enter: delay between siblings created in the same render (ms), at most `MAX_STAGGER` steps.
pub(crate) const STAGGER_MS: i64 = 35;
const MAX_STAGGER: i64 = 8;
/// Enter: start offset (px, downwards) and start scale.
const ENTER_RISE: f64 = 10.0;
const ENTER_SCALE: f64 = 0.97;
/// Count-up duration (ms).
pub(crate) const COUNT_MS: i64 = 650;
/// Slide (reorder) duration (ms).
pub(crate) const SLIDE_MS: i64 = 380;

/// The CSS class on a view's root while its motion is on (press feedback rules key on it).
pub(crate) const MOTION_CLASS: &str = "openui-motion";

/// 0: not set (environment, then `true`), 1: on, 2: off.
static DEFAULT_MOTION: AtomicU8 = AtomicU8::new(if cfg!(test) { 2 } else { 0 });

/// Sets the process-wide default of [`crate::ViewOptions::motion`] for views created after
/// this call. Test suites and screenshot tools call `set_default_motion(false)` once at
/// start-up so every view they build renders without motion; a host with its own
/// reduced-motion preference can do the same. A view's `with_motion(true)` still turns motion
/// on for that view; the desktop's `gtk-enable-animations` setting always wins.
pub fn set_default_motion(on: bool) {
    DEFAULT_MOTION.store(if on { 1 } else { 2 }, Ordering::Relaxed);
}

/// The current process-wide default (see [`set_default_motion`]). Before any call it is
/// `true`, unless the environment variable `OPENUI_GTK_MOTION` is `0`, `off` or `false`
/// (handy for child processes of a test or a screen recording).
pub fn default_motion() -> bool {
    match DEFAULT_MOTION.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => !std::env::var("OPENUI_GTK_MOTION")
            .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")),
    }
}

/// Whether the desktop allows animations (`gtk-enable-animations`).
fn desktop_allows() -> bool {
    gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations())
}

// ---------------------------------------------------------------------------------------------
// Curves

fn ease_out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_out_expo(t: f64) -> f64 {
    if t >= 1.0 { 1.0 } else { 1.0 - 2f64.powf(-10.0 * t) }
}

/// A damped spring (damping ratio 0.78, about 1.5% overshoot) normalized to settle at `t = 1`;
/// the same curve shape as `Adw.SpringAnimation` with a critically-soft spring.
fn spring(t: f64) -> f64 {
    if t >= 1.0 {
        return 1.0;
    }
    let zeta: f64 = 0.78;
    let omega = 9.0; // rad per unit time: settles (< 0.5%) by t = 1
    let wd = omega * (1.0 - zeta * zeta).sqrt();
    let decay = (-zeta * omega * t).exp();
    1.0 - decay * ((wd * t).cos() + (zeta * omega / wd) * (wd * t).sin())
}

// ---------------------------------------------------------------------------------------------
// Instrumentation (live and cumulative animation counts)

/// Counts one live animation for as long as it exists.
struct Live;

impl Live {
    fn new() -> Self {
        crate::instrumentation::animation(1);
        Live
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        crate::instrumentation::animation(-1);
    }
}

// ---------------------------------------------------------------------------------------------
// Count-up text

/// One piece of a text: literal text or a number with its display format.
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Lit(String),
    Num { value: f64, decimals: usize, grouped: bool },
}

/// Splits `s` into literals and plain decimal numbers (`25`, `-3.5`, `135,997.36`). `None`
/// when the text has no number, or when a number is glued to something that makes it part of
/// another token (`v2`, `A5-15`, `12:30`, `1.2.3`, `2026-12-11`, `3/4`): those never tween.
fn pieces(s: &str) -> Option<Vec<Piece>> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut lit = String::new();
    let mut i = 0;
    let mut numbers = 0;
    while i < chars.len() {
        let c = chars[i];
        let starts_number = c.is_ascii_digit() || (c == '-' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()));
        if !starts_number {
            lit.push(c);
            i += 1;
            continue;
        }
        if let Some(&prev) = i.checked_sub(1).and_then(|p| chars.get(p))
            && (prev.is_alphanumeric() || matches!(prev, '.' | '_' | '/' | ':' | '-' | '#'))
        {
            return None;
        }
        let start = i;
        if c == '-' {
            i += 1;
        }
        let mut grouped = false;
        let mut decimals = 0;
        let mut digits = 0;
        while i < chars.len() {
            let d = chars[i];
            if d.is_ascii_digit() {
                digits += 1;
                i += 1;
            } else if d == ','
                && chars.get(i + 1..i + 4).is_some_and(|g| g.iter().all(char::is_ascii_digit))
                && !chars.get(i + 4).is_some_and(char::is_ascii_digit)
            {
                grouped = true;
                i += 1;
            } else {
                break;
            }
        }
        if chars.get(i) == Some(&'.') && chars.get(i + 1).is_some_and(char::is_ascii_digit) {
            i += 1;
            while chars.get(i).is_some_and(char::is_ascii_digit) {
                decimals += 1;
                i += 1;
            }
        }
        // Glued to another number or word: `1.2.3`, `12:30`, `3/4`, `2026-12`.
        if let Some(&next) = chars.get(i)
            && matches!(next, '.' | ':' | '/' | '_' | '-')
            && chars.get(i + 1).is_some_and(|d| d.is_alphanumeric())
        {
            return None;
        }
        if digits > 15 || decimals > 6 {
            return None;
        }
        let token: String = chars[start..i].iter().filter(|c| **c != ',').collect();
        let value: f64 = token.parse().ok()?;
        if !lit.is_empty() {
            out.push(Piece::Lit(std::mem::take(&mut lit)));
        }
        out.push(Piece::Num { value, decimals, grouped });
        numbers += 1;
    }
    if !lit.is_empty() {
        out.push(Piece::Lit(lit));
    }
    (numbers > 0).then_some(out)
}

/// The tweenable pairs of two texts: same literals, same number count; `None` otherwise or
/// when nothing changes.
fn tween_plan(from: &str, to: &str) -> Option<Vec<(Piece, Option<f64>)>> {
    let (a, b) = (pieces(from)?, pieces(to)?);
    if a.len() != b.len() {
        return None;
    }
    let mut plan = Vec::with_capacity(b.len());
    let mut changed = false;
    for (x, y) in a.iter().zip(&b) {
        match (x, y) {
            (Piece::Lit(p), Piece::Lit(q)) if p == q => plan.push((y.clone(), None)),
            (Piece::Num { value: v0, .. }, Piece::Num { value: v1, .. }) => {
                changed |= v0 != v1;
                plan.push((y.clone(), Some(*v0)));
            }
            _ => return None,
        }
    }
    changed.then_some(plan)
}

fn format_number(value: f64, decimals: usize, grouped: bool) -> String {
    let s = format!("{:.*}", decimals, value.abs());
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (s, None),
    };
    let int = if grouped {
        let bytes = int.as_bytes();
        let mut out = String::new();
        for (i, b) in bytes.iter().enumerate() {
            if i > 0 && (bytes.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(*b as char);
        }
        out
    } else {
        int
    };
    let nonzero = s_nonzero(&int) || frac.as_deref().is_some_and(s_nonzero);
    let negative = value < 0.0 && nonzero;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&int);
    if let Some(f) = frac {
        out.push('.');
        out.push_str(&f);
    }
    out
}

fn s_nonzero(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit() && b != b'0')
}

fn render_plan(plan: &[(Piece, Option<f64>)], p: f64) -> String {
    let mut out = String::new();
    for (piece, from) in plan {
        match piece {
            Piece::Lit(s) => out.push_str(s),
            Piece::Num { value, decimals, grouped } => {
                let v = match from {
                    Some(f) => f + (value - f) * p,
                    None => *value,
                };
                out.push_str(&format_number(v, *decimals, *grouped));
            }
        }
    }
    out
}

/// The text a label is heading for while it counts (what `label()` will be at the end).
struct CountTarget {
    text: String,
    markup: bool,
}

fn set_now(l: &gtk::Label, text: &str, markup: bool) {
    if markup {
        if !l.uses_markup() || l.label() != text {
            l.set_markup(text);
        }
    } else {
        if l.uses_markup() {
            l.set_use_markup(false);
        }
        if l.label() != text {
            l.set_label(text);
        }
    }
}

/// Sets a text label's content, counting numbers up when the view's motion allows it.
/// `markup` says whether `text` is Pango markup (a count-up then needs a text without tags or
/// entities). `allow` is false while the program streams. Comparisons use the text the label is
/// heading for, so an unchanged prop never restarts or cuts a running count.
pub(crate) fn set_label_text(l: &gtk::Label, text: &str, markup: bool, allow: bool) {
    let target = crate::widgets::style::state::<CountTarget>(l);
    let (current, current_markup) = match &target {
        Some(t) => {
            let t = t.borrow();
            (t.text.clone(), t.markup)
        }
        None => (l.label().to_string(), l.uses_markup()),
    };
    if current == text && current_markup == markup {
        return;
    }
    let plain = |s: &str| !markup || !(s.contains('<') || s.contains('&'));
    if allow && current_markup == markup && plain(text) && plain(&current) && l.is_mapped() {
        // Start from what is on screen now (mid-count included) when it has the same shape.
        let shown = l.label().to_string();
        let plan = tween_plan(&shown, text).or_else(|| tween_plan(&current, text));
        if let Some(plan) = plan
            && let Some(a) = animator_for(l.upcast_ref()).filter(|a| a.active())
        {
            crate::widgets::style::set_state(l, CountTarget { text: text.to_string(), markup });
            a.count(l, plan, text.to_string(), markup);
            return;
        }
    }
    if target.is_some() {
        if let Some(a) = animator_for(l.upcast_ref()) {
            a.forget_target(l.upcast_ref());
        }
        clear_target(l);
    }
    set_now(l, text, markup);
}

fn clear_target(l: &gtk::Label) {
    if crate::widgets::style::state::<CountTarget>(l).is_some() {
        // SAFETY: same key and type as `style::set_state::<CountTarget>`.
        unsafe {
            l.steal_data::<Rc<RefCell<CountTarget>>>(std::any::type_name::<CountTarget>());
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Animator

enum Kind {
    Enter { opacity: f64, layout: Option<OpenUiLayout> },
    Count { plan: Vec<(Piece, Option<f64>)>, text: String, markup: bool },
    Slide { layout: OpenUiLayout, dx: f64, dy: f64 },
}

struct Anim {
    target: gtk::Widget,
    kind: Kind,
    delay_us: i64,
    dur_us: i64,
    start: Option<i64>,
    _live: Live,
}

impl Anim {
    fn new(target: gtk::Widget, kind: Kind, delay_ms: i64, dur_ms: i64) -> Self {
        crate::instrumentation::animation_started();
        Anim { target, kind, delay_us: delay_ms * 1000, dur_us: dur_ms * 1000, start: None, _live: Live::new() }
    }

    fn same_slot(&self, other: &Kind) -> bool {
        std::mem::discriminant(&self.kind) == std::mem::discriminant(other)
    }

    /// Applies progress `t` (0..=1 of the duration, after the delay).
    fn apply(&self, t: f64) {
        match &self.kind {
            Kind::Enter { opacity, layout } => {
                self.target.set_opacity(opacity * ease_out_cubic(t));
                if let Some(l) = layout {
                    let s = spring(t);
                    l.set_child_enter(&self.target, ENTER_RISE * (1.0 - s), ENTER_SCALE + (1.0 - ENTER_SCALE) * s);
                }
            }
            Kind::Count { plan, text, markup } => {
                if let Some(l) = self.target.downcast_ref::<gtk::Label>() {
                    let shown = if t >= 1.0 { text.clone() } else { render_plan(plan, ease_out_expo(t)) };
                    set_now(l, &shown, *markup);
                }
            }
            Kind::Slide { layout, dx, dy } => {
                let s = spring(t);
                layout.set_child_slide(&self.target, dx * (1.0 - s), dy * (1.0 - s));
            }
        }
    }

    /// Jumps to the end state (exact final values, no transform left behind).
    fn finish(&self) {
        match &self.kind {
            Kind::Enter { opacity, layout } => {
                self.target.set_opacity(*opacity);
                if let Some(l) = layout {
                    l.clear_child_enter(&self.target);
                }
            }
            Kind::Count { text, markup, .. } => {
                if let Some(l) = self.target.downcast_ref::<gtk::Label>() {
                    set_now(l, text, *markup);
                    clear_target(l);
                }
            }
            Kind::Slide { layout, .. } => layout.clear_child_slide(&self.target),
        }
    }
}

/// The motion driver of one view. See the module documentation.
pub(crate) struct Animator {
    root: glib::WeakRef<gtk::Widget>,
    /// `ViewOptions::motion` of the view.
    wanted: bool,
    items: RefCell<Vec<Anim>>,
    tick: RefCell<Option<gtk::TickCallbackId>>,
    settings_handler: RefCell<Option<glib::SignalHandlerId>>,
    weak_self: RefCell<Weak<Animator>>,
}

/// What the view root stores so widgets below it find their animator.
struct AnimatorRef(Weak<Animator>);

impl Animator {
    pub(crate) fn new(root: &gtk::Widget, wanted: bool) -> Rc<Self> {
        let a = Rc::new(Animator {
            root: root.downgrade(),
            wanted,
            items: RefCell::new(Vec::new()),
            tick: RefCell::new(None),
            settings_handler: RefCell::new(None),
            weak_self: RefCell::new(Weak::new()),
        });
        *a.weak_self.borrow_mut() = Rc::downgrade(&a);
        crate::widgets::style::set_state(root, AnimatorRef(Rc::downgrade(&a)));
        if wanted && let Some(settings) = gtk::Settings::default() {
            let weak = Rc::downgrade(&a);
            let id = settings.connect_gtk_enable_animations_notify(move |_| {
                if let Some(a) = weak.upgrade() {
                    a.sync_class();
                    if !a.allowed() {
                        a.finish_all();
                    }
                }
            });
            *a.settings_handler.borrow_mut() = Some(id);
        }
        a.sync_class();
        a
    }

    /// Motion wanted by the view and allowed by the desktop (mapping aside).
    pub(crate) fn allowed(&self) -> bool {
        self.wanted && desktop_allows()
    }

    /// Whether a new animation would play now.
    pub(crate) fn active(&self) -> bool {
        self.allowed() && self.root.upgrade().is_some_and(|r| r.is_mapped())
    }

    fn sync_class(&self) {
        if let Some(root) = self.root.upgrade() {
            crate::widgets::style::toggle_class(&root, MOTION_CLASS, self.allowed());
        }
    }

    /// Number of animations running or waiting for their delay.
    pub(crate) fn len(&self) -> usize {
        self.items.borrow().len()
    }

    fn push(&self, anim: Anim) {
        anim.apply(0.0);
        {
            let mut items = self.items.borrow_mut();
            // One animation of each kind per widget: a newer one replaces the older.
            if let Some(i) = items.iter().position(|a| a.target == anim.target && a.same_slot(&anim.kind)) {
                let old = items.remove(i);
                drop(old);
            }
            items.push(anim);
        }
        self.ensure_tick();
    }

    fn ensure_tick(&self) {
        if self.tick.borrow().is_some() {
            return;
        }
        let Some(root) = self.root.upgrade() else { return };
        let weak = self.weak_self.borrow().clone();
        let id = root.add_tick_callback(move |_, clock| match weak.upgrade() {
            Some(a) => a.on_tick(clock.frame_time()),
            None => glib::ControlFlow::Break,
        });
        *self.tick.borrow_mut() = Some(id);
    }

    fn on_tick(&self, now: i64) -> glib::ControlFlow {
        if !self.allowed() {
            self.finish_items();
            *self.tick.borrow_mut() = None;
            return glib::ControlFlow::Break;
        }
        let mut done = Vec::new();
        {
            let mut items = self.items.borrow_mut();
            for (i, a) in items.iter_mut().enumerate() {
                let start = *a.start.get_or_insert(now);
                let elapsed = now - start - a.delay_us;
                if elapsed < 0 {
                    continue;
                }
                let t = (elapsed as f64 / a.dur_us.max(1) as f64).min(1.0);
                if t >= 1.0 {
                    done.push(i);
                } else {
                    a.apply(t);
                }
            }
        }
        let finished: Vec<Anim> = {
            let mut items = self.items.borrow_mut();
            done.iter().rev().map(|&i| items.remove(i)).collect()
        };
        for a in &finished {
            a.finish();
        }
        drop(finished);
        if self.items.borrow().is_empty() {
            *self.tick.borrow_mut() = None;
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    }

    fn finish_items(&self) {
        let items: Vec<Anim> = std::mem::take(&mut *self.items.borrow_mut());
        for a in &items {
            a.finish();
        }
    }

    /// Jumps every animation to its end state and stops the tick callback.
    pub(crate) fn finish_all(&self) {
        self.finish_items();
        if let Some(id) = self.tick.borrow_mut().take() {
            id.remove();
        }
    }

    /// Ends the animations of `widget` and of everything inside it (it is being disposed or
    /// its text was set directly).
    pub(crate) fn forget(&self, widget: &gtk::Widget) {
        if self.items.borrow().is_empty() {
            return;
        }
        let gone: Vec<Anim> = {
            let mut items = self.items.borrow_mut();
            let (gone, keep): (Vec<Anim>, Vec<Anim>) = std::mem::take(&mut *items)
                .into_iter()
                .partition(|a| &a.target == widget || a.target.is_ancestor(widget));
            *items = keep;
            gone
        };
        for a in &gone {
            a.finish();
        }
    }

    fn forget_target(&self, widget: &gtk::Widget) {
        if self.items.borrow().is_empty() {
            return;
        }
        let gone: Vec<Anim> = {
            let mut items = self.items.borrow_mut();
            let (gone, keep): (Vec<Anim>, Vec<Anim>) =
                std::mem::take(&mut *items).into_iter().partition(|a| &a.target == widget);
            *items = keep;
            gone
        };
        drop(gone);
    }

    /// Enter transitions for widgets created by one render: `(parent key, widget)` in tree
    /// order; siblings under the same parent are staggered.
    pub(crate) fn enter(&self, created: &[(Option<crate::node::WidgetKey>, gtk::Widget)]) {
        if created.is_empty() || !self.active() {
            return;
        }
        let mut index: std::collections::HashMap<Option<&crate::node::WidgetKey>, i64> = Default::default();
        for (parent, w) in created {
            if w.parent().is_none() {
                continue;
            }
            let n = index.entry(parent.as_ref()).or_insert(0);
            let delay = (*n).min(MAX_STAGGER) * STAGGER_MS;
            *n += 1;
            let layout = w.parent().and_downcast::<OpenUiLayout>().filter(|l| !l.is_track());
            let opacity = w.opacity();
            self.push(Anim::new(w.clone(), Kind::Enter { opacity, layout }, delay, ENTER_MS));
        }
    }

    fn count(&self, l: &gtk::Label, plan: Vec<(Piece, Option<f64>)>, text: String, markup: bool) {
        self.push(Anim::new(l.clone().upcast(), Kind::Count { plan, text, markup }, 0, COUNT_MS));
    }

    /// Slides `child` of `layout` from `(dx, dy)` away to its new place.
    pub(crate) fn slide(&self, layout: &OpenUiLayout, child: &gtk::Widget, dx: f64, dy: f64) {
        self.push(Anim::new(child.clone(), Kind::Slide { layout: layout.clone(), dx, dy }, 0, SLIDE_MS));
    }
}

impl Drop for Animator {
    fn drop(&mut self) {
        self.finish_all();
        if let (Some(id), Some(settings)) = (self.settings_handler.borrow_mut().take(), gtk::Settings::default()) {
            settings.disconnect(id);
        }
        if let Some(root) = self.root.upgrade() {
            root.remove_css_class(MOTION_CLASS);
        }
    }
}

/// The animator of the view `widget` is in, if any.
pub(crate) fn animator_for(widget: &gtk::Widget) -> Option<Rc<Animator>> {
    let mut w = Some(widget.clone());
    while let Some(x) = w {
        if x.has_css_class("openui-view") {
            return crate::widgets::style::state::<AnimatorRef>(&x).and_then(|r| r.borrow().0.upgrade());
        }
        w = x.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tween(a: &str, b: &str, p: f64) -> Option<String> {
        tween_plan(a, b).map(|plan| render_plan(&plan, p))
    }

    #[test]
    fn numbers_tween_with_their_format() {
        assert_eq!(tween("0 units", "25 units", 1.0).as_deref(), Some("25 units"));
        assert_eq!(tween("0 units", "25 units", 0.4).as_deref(), Some("10 units"));
        assert_eq!(tween("$1,200.50", "$135,997.36", 1.0).as_deref(), Some("$135,997.36"));
        assert_eq!(tween("$0.00", "$2,000.00", 0.5).as_deref(), Some("$1,000.00"));
        assert_eq!(tween("2697 units · $1.00", "2700 units · $2.00", 0.0).as_deref(), Some("2697 units · $1.00"));
        assert_eq!(tween("-5", "5", 0.5).as_deref(), Some("0"));
        assert_eq!(tween("85%", "40%", 1.0).as_deref(), Some("40%"));
    }

    #[test]
    fn non_numbers_and_different_words_do_not_tween() {
        for (a, b) in [
            ("A5-15", "A5-16"),
            ("12:30", "12:31"),
            ("2026-12-11", "2026-12-12"),
            ("v1.2.3", "v1.2.4"),
            ("3 items", "4 issues"),
            ("Hello", "World"),
            ("25", "25"),
            ("1 of 3", "2"),
            ("SAF-102", "SAF-103"),
        ] {
            assert!(tween_plan(a, b).is_none(), "{a} -> {b}");
        }
    }

    #[test]
    fn spring_and_easing_end_exactly() {
        assert_eq!(spring(1.0), 1.0);
        assert_eq!(ease_out_expo(1.0), 1.0);
        assert!((spring(0.0)).abs() < 1e-9);
        assert!((0.0..=1.06).contains(&spring(0.5)));
        assert!((spring(0.99) - 1.0).abs() < 0.02);
    }
}
