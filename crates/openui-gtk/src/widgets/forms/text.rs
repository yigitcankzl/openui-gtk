//! `Input` (`gtk::Entry`) and `TextArea` (`gtk::TextView`).
//!
//! Text is set from the model only when the model value differs from what the widget shows,
//! so caret, selection, focus and an IME preedit survive unrelated updates. Typing writes the
//! value on every change (GTK reports committed text only, never an IME preedit).

use gtk::prelude::*;

use super::{css, field};
use crate::bindings::{self, parse_number_text};
use crate::node::{PropValue, RenderNode, format_number};
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};

fn text_of(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.as_f64().map(format_number).unwrap_or_default(),
        other => other.to_string(),
    }
}

/// Whether the number field's text already means `want`.
fn number_matches(text: &str, want: &serde_json::Value) -> bool {
    match parse_number_text(text) {
        Ok(None) => want.is_null() || want.as_str() == Some(""),
        Ok(Some(n)) => want.as_f64() == Some(n),
        // A draft such as "-" or "1e": keep it while the model holds the last valid number.
        Err(()) => false,
    }
}

/// `Input(value, label?, type?, placeholder?, rules?)`: a framed `gtk::Entry`.
pub(super) struct InputFactory;

impl InputFactory {
    fn entry(root: &gtk::Widget) -> Option<gtk::Entry> {
        field::control(root).and_downcast::<gtk::Entry>()
    }

    fn is_number(node: &RenderNode) -> bool {
        node.str_prop("type") == Some("number")
    }

    fn apply(root: &gtk::Widget, node: &RenderNode) {
        let Some(entry) = Self::entry(root) else { return };
        let label = node.prop("label").and_then(PropValue::to_display_text);
        field::apply(root, node, label.as_deref(), entry.upcast_ref(), None);
        let placeholder = node.str_prop("placeholder");
        if entry.placeholder_text().as_deref() != placeholder {
            entry.set_placeholder_text(placeholder);
        }
        let want = bindings::current_value(node, "value");
        let shown = entry.text();
        let in_sync =
            if Self::is_number(node) { number_matches(&shown, &want) } else { shown.as_str() == text_of(&want) };
        // Only touch the text when the model differs from what is shown, so the caret,
        // selection and focus survive unrelated updates (and a number draft like "1." stays).
        if !in_sync
            && !(Self::is_number(node)
                && parse_number_text(&shown).is_err()
                && entry.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN))
        {
            entry.set_text(&text_of(&want));
        }
    }
}

impl ComponentFactory for InputFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let entry = gtk::Entry::new();
        entry.set_hexpand(true);
        let numeric = Self::is_number(node);
        // `email`, `password` and `url` come from the default library's Input.
        entry.set_input_purpose(match node.str_prop("type") {
            _ if numeric => gtk::InputPurpose::Number,
            Some("email") => gtk::InputPurpose::Email,
            Some("url") => gtk::InputPurpose::Url,
            Some("password") => gtk::InputPurpose::Password,
            _ => gtk::InputPurpose::FreeForm,
        });
        if node.str_prop("type") == Some("password") {
            entry.set_visibility(false);
        }
        let root: gtk::Widget = field::new(&entry).upcast();
        root.add_css_class("openui-input");
        Self::apply(&root, node);

        let handle = ctx.handle().clone();
        entry.connect_changed(move |e| {
            let text = e.text();
            let value = if numeric {
                match parse_number_text(&text) {
                    Ok(None) => serde_json::Value::Null,
                    Ok(Some(n)) => serde_json::Number::from_f64(n).map_or(serde_json::Value::Null, Into::into),
                    Err(()) => return, // keep the last valid number while the person types
                }
            } else {
                serde_json::Value::String(text.to_string())
            };
            handle.user_input("value", "input", value);
        });
        let handle = ctx.handle().clone();
        entry.connect_activate(move |_| handle.submit());
        let focus = gtk::EventControllerFocus::new();
        let handle = ctx.handle().clone();
        let weak = entry.downgrade();
        focus.connect_leave(move |_| {
            if handle.is_applying() {
                return;
            }
            // The rules see the latest edit (the render that stores it may still be queued).
            handle.validate();
            // A number draft that is not a number ("-", "1e") gives way to the stored number
            // (upstream drops the draft on blur); a valid number was stored as it was typed.
            if numeric
                && let Some(e) = weak.upgrade()
                && parse_number_text(&e.text()).is_err()
                && let Some(want) = handle.value("value")
            {
                e.set_text(&text_of(&want));
            }
        });
        entry.add_controller(focus);
        root
    }

    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        // The number/text mode is captured by the change handler: switching it needs a new widget.
        if Self::is_number(old) != Self::is_number(new)
            || old.str_prop("type") != new.str_prop("type")
            || Self::entry(widget).is_none()
        {
            return UpdateOutcome::Replace;
        }
        Self::apply(widget, new);
        UpdateOutcome::Updated
    }
}

/// `TextArea(value, label?, placeholder?, rows?, rules?)`: a framed, scrolling
/// `gtk::TextView` with `rows` lines (2 to 20, default 3) and a placeholder overlay.
pub(super) struct TextAreaFactory;

impl TextAreaFactory {
    /// (overlay, scroller, text view, placeholder label)
    fn parts(root: &gtk::Widget) -> Option<(gtk::Overlay, gtk::ScrolledWindow, gtk::TextView, gtk::Label)> {
        let overlay = field::control(root)?.downcast::<gtk::Overlay>().ok()?;
        let scroller = overlay.child()?.downcast::<gtk::ScrolledWindow>().ok()?;
        let view = scroller.child()?.downcast::<gtk::TextView>().ok()?;
        let placeholder = scroller.next_sibling()?.downcast::<gtk::Label>().ok()?;
        Some((overlay, scroller, view, placeholder))
    }

    fn rows(node: &RenderNode) -> i32 {
        node.f64_prop("rows").filter(|r| r.is_finite()).map_or(3.0, f64::round).clamp(2.0, 20.0) as i32
    }

    fn line_height(view: &gtk::TextView) -> i32 {
        let metrics = view.pango_context().metrics(None, None);
        let h = metrics.height() / gtk::pango::SCALE;
        if h > 0 { h } else { 20 }
    }

    fn sync_placeholder(view: &gtk::TextView, placeholder: &gtk::Label) {
        let empty = view.buffer().char_count() == 0;
        placeholder.set_visible(empty && !placeholder.text().is_empty());
    }

    fn apply(root: &gtk::Widget, node: &RenderNode) {
        let Some((_, scroller, view, placeholder)) = Self::parts(root) else { return };
        let label = node.prop("label").and_then(PropValue::to_display_text);
        field::apply(root, node, label.as_deref(), view.upcast_ref(), None);
        css::toggle_class(&scroller, "error", node.prop(crate::bindings::ERROR_PROP).is_some());
        let rows = Self::rows(node);
        scroller.set_min_content_height(rows * Self::line_height(&view) + 16);
        let ph = node.str_prop("placeholder").unwrap_or("");
        if placeholder.text() != ph {
            placeholder.set_text(ph);
        }
        let want = text_of(&bindings::current_value(node, "value"));
        let buffer = view.buffer();
        let shown = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        if shown.as_str() != want {
            buffer.set_text(&want);
        }
        Self::sync_placeholder(&view, &placeholder);
    }
}

impl ComponentFactory for TextAreaFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let view = gtk::TextView::new();
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        view.set_accepts_tab(false);
        view.set_top_margin(8);
        view.set_bottom_margin(8);
        view.set_left_margin(10);
        view.set_right_margin(10);
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.set_child(Some(&view));
        scroller.add_css_class("openui-textarea");
        scroller.set_hexpand(true);
        let placeholder = gtk::Label::new(None);
        placeholder.set_use_markup(false);
        placeholder.set_can_target(false);
        placeholder.set_halign(gtk::Align::Start);
        placeholder.set_valign(gtk::Align::Start);
        placeholder.set_margin_start(11);
        placeholder.set_margin_top(9);
        placeholder.add_css_class("openui-placeholder");
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&scroller));
        overlay.add_overlay(&placeholder);
        let root: gtk::Widget = field::new(&overlay).upcast();
        root.add_css_class("openui-textarea-field");
        Self::apply(&root, node);

        let handle = ctx.handle().clone();
        let ph = placeholder.downgrade();
        let tv = view.downgrade();
        view.buffer().connect_changed(move |b| {
            if let (Some(v), Some(p)) = (tv.upgrade(), ph.upgrade()) {
                Self::sync_placeholder(&v, &p);
            }
            let text = b.text(&b.start_iter(), &b.end_iter(), false);
            handle.user_input("value", "textarea", serde_json::Value::String(text.to_string()));
        });
        let focus = gtk::EventControllerFocus::new();
        let handle = ctx.handle().clone();
        focus.connect_leave(move |_| handle.validate());
        view.add_controller(focus);
        root
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, _ctx: &NodeContext) -> UpdateOutcome {
        if Self::parts(widget).is_none() {
            return UpdateOutcome::Replace;
        }
        Self::apply(widget, new);
        UpdateOutcome::Updated
    }
}
