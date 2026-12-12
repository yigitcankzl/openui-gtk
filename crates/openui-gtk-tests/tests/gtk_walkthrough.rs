//! A real keyboard and mouse walkthrough of a form: X11 input events sent with `xdotool`
//! under Xvfb travel through the X server, GDK and GTK's own event handling (no signal is
//! emitted by the test). Reported apart from the signal-level suites, in
//! `artifacts/test-results/gtk-walkthrough-xdotool.json`; every check is SKIP without an X11
//! display and xdotool.

#[path = "common/mod.rs"]
mod common;

use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use common::*;
use gtk::prelude::*;
use openui_gtk::{HostEvent, Library, OpenUiView, ViewEvent, ViewOptions};
use serde_json::{Value as J, json};

const TITLE: &str = "openui-walkthrough";

const PROGRAM: &str = r#"$v = 50
$c = 0
root = Col([f, count, bump])
f = Form([name, email, plan, agree, vol, send])
name = Input("", "Name", "text", "Your name", {required: true})
email = Input("", "Email", "text", "you@example.com", {required: true, email: true})
plan = Select("", ["free", "pro", "team"], "Plan", null, {required: true})
agree = Checkbox(false, "I agree to the terms", false, {required: true})
vol = Slider($v, 0, 100, 5, "Volume")
send = Button("Send", @ToAssistant("Signed up"))
count = Text("clicks " + $c)
bump = Button("Count", @Set($c, $c + 1))
"#;

/// Runs xdotool while the GTK main loop keeps running (GTK must answer the X server).
fn xdo(args: &[&str]) -> bool {
    let Ok(mut child) = Command::new("xdotool").args(args).spawn() else { return false };
    let mut status = None;
    pump_until(Duration::from_secs(10), || {
        status = child.try_wait().ok().flatten();
        status.is_some()
    });
    pump_for(Duration::from_millis(150));
    status.is_some_and(|s| s.success())
}

fn window_id() -> Option<String> {
    let out = Command::new("xdotool").args(["search", "--name", &format!("^{TITLE}$")]).output().ok()?;
    String::from_utf8(out.stdout).ok()?.lines().next().map(str::to_string)
}

/// Moves the pointer to the middle of `w` and clicks (window-relative X coordinates: the
/// widget's bounds in the window plus the surface transform of CSD decorations).
fn click(wid: &str, window: &gtk::Window, w: &impl IsA<gtk::Widget>) -> bool {
    let Some(b) = w.as_ref().compute_bounds(window) else { return false };
    let (sx, sy) = window.surface_transform();
    let x = (b.x() + b.width() / 2.0) as f64 + sx;
    let y = (b.y() + b.height() / 2.0) as f64 + sy;
    xdo(&["mousemove", "--window", wid, &format!("{x:.0}"), &format!("{y:.0}"), "click", "1"])
}

fn key(wid: &str, keys: &[&str]) -> bool {
    let mut args = vec!["key", "--window", wid, "--delay", "40"];
    args.extend_from_slice(keys);
    xdo(&args)
}

fn type_text(text: &str) -> bool {
    xdo(&["type", "--delay", "40", text])
}

/// Binds every non-ASCII character of `text` to a spare keycode of the X server's keymap
/// (`xmodmap`), then waits until GDK translates each of those keycodes to its character.
///
/// Why: for a character missing from the keymap, `xdotool type` binds it to a scratch keycode,
/// sends the key press and unbinds the keycode right away (xdo.c, 3.20160805). GDK reads the
/// changed keymap only when it handles the press, so on a busy machine it can read it after
/// the unbinding: the press translates to no character and the character is lost (CI typed
/// "日 €" for "日本 €"). With the characters already in the keymap, xdotool sends plain key
/// presses and the keymap does not change while typing. Returns the keycodes it bound.
fn bind_chars(display: &gtk::gdk::Display, text: &str) -> Result<Vec<u32>, String> {
    let mut chars: Vec<char> = text.chars().filter(|c| !c.is_ascii()).collect();
    chars.sort_unstable();
    chars.dedup();
    let out = Command::new("xmodmap").arg("-pke").output().map_err(|e| format!("xmodmap: {e}"))?;
    // Spare keycodes are listed with nothing after the "=": "keycode 93 =".
    let free: Vec<u32> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let (code, syms) = l.strip_prefix("keycode")?.split_once('=')?;
            syms.trim().is_empty().then(|| code.trim().parse().ok()).flatten()
        })
        .collect();
    if free.len() < chars.len() + 1 {
        // xdotool still needs one spare keycode of its own.
        return Err(format!("only {} spare keycodes for {} characters", free.len(), chars.len()));
    }
    let codes = free[..chars.len()].to_vec();
    let mut args = Vec::new();
    for (c, code) in chars.iter().zip(&codes) {
        args.extend(["-e".to_string(), format!("keycode {code} = U{:04X}", *c as u32)]);
    }
    let ok = Command::new("xmodmap").args(&args).status().is_ok_and(|s| s.success());
    let translates = |code: u32, c: char| {
        display.translate_key(code, gtk::gdk::ModifierType::empty(), 0).and_then(|(k, ..)| k.to_unicode()) == Some(c)
    };
    let seen =
        ok && pump_until(Duration::from_secs(10), || chars.iter().zip(&codes).all(|(c, code)| translates(*code, *c)));
    if seen {
        Ok(codes)
    } else {
        Err(format!("xmodmap ok={ok}, but GDK does not see the new keymap for {chars:?} on {codes:?}"))
    }
}

/// Clears the keycodes bound by [`bind_chars`].
fn unbind_keycodes(codes: &[u32]) {
    let args: Vec<String> = codes.iter().flat_map(|code| ["-e".to_string(), format!("keycode {code} =")]).collect();
    let _ = Command::new("xmodmap").args(&args).status();
    pump_for(Duration::from_millis(150));
}

fn field(view: &OpenUiView, form: &str, name: &str) -> J {
    view.state_snapshot().get(form).and_then(|f| f.get(name)).map(|f| f["value"].clone()).unwrap_or(J::Null)
}

fn error_line(w: &gtk::Widget) -> Option<String> {
    let l = w.last_child()?.downcast::<gtk::Label>().ok()?;
    l.is_visible().then(|| l.text().to_string())
}

fn focus(window: &gtk::Window) -> Option<gtk::Widget> {
    GtkWindowExt::focus(window)
}

fn focus_in(window: &gtk::Window, w: &gtk::Widget) -> bool {
    focus(window).is_some_and(|f| &f == w || f.is_ancestor(w))
}

fn main() {
    init_gtk();
    let mut r = Report::new("gtk-walkthrough-xdotool");
    let names = [
        "mouse click focuses the Email entry",
        "typed keys reach the entry and the form state",
        "Tab leaves the field and shows its rule error",
        "editing again clears the error; the corrected value is stored",
        "Unicode text typed through the input method is stored exactly",
        "Select: keyboard opens the popup, Down + Return picks an option",
        "Checkbox: Space toggles it",
        "Slider: Right arrow keys move it by its step",
        "Button: Return sends exactly one event",
        "Button: Space sends exactly one event",
        "Button: a mouse click sends exactly one event",
        "Button outside the form: three mouse clicks run the plan three times",
    ];
    let is_x11 = gtk::gdk::Display::default().is_some_and(|d| d.type_().name() == "GdkX11Display");
    if !is_x11 || Command::new("xdotool").arg("version").output().is_err() {
        for n in names {
            r.skip(n, "needs an X11 display and xdotool");
        }
        r.finish(json!({"mode": "real X11 input via xdotool"}));
        return;
    }

    let window = gtk::Window::builder().title(TITLE).default_width(520).default_height(640).build();
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    window.set_child(Some(&view.widget()));
    let events: Rc<RefCell<Vec<HostEvent>>> = Rc::default();
    let e = events.clone();
    view.on_event(move |ev| {
        if let ViewEvent::Host(h) = ev {
            e.borrow_mut().push(h.clone());
        }
    });
    view.set_program(PROGRAM).unwrap();
    window.present();
    pump_for(Duration::from_millis(400));
    let Some(wid) = window_id() else {
        for n in names {
            r.skip(n, "window not found by xdotool");
        }
        r.finish(json!({"mode": "real X11 input via xdotool"}));
        return;
    };
    xdo(&["windowfocus", "--sync", &wid]);
    let w = |id: &str| widget_of(&view, id).unwrap_or_else(|| panic!("no widget for {id}"));
    let entry = |id: &str| find::<gtk::Entry>(&w(id)).unwrap();

    // 1-4: Email by mouse and keyboard, rule error on Tab.
    let email = entry("email");
    click(&wid, &window, &email);
    r.check(
        names[0],
        focus_in(&window, email.upcast_ref()),
        format!("focus={:?}", focus(&window).map(|f| f.type_().name())),
    );
    type_text("nope");
    r.check(
        names[1],
        field(&view, "f", "email") == json!("nope") && email.text() == "nope",
        format!("{}", field(&view, "f", "email")),
    );
    key(&wid, &["Tab"]);
    r.check(
        names[2],
        error_line(&w("email")).as_deref() == Some("Please enter a valid email")
            && !focus_in(&window, email.upcast_ref()),
        format!("{:?}", error_line(&w("email"))),
    );
    click(&wid, &window, &email);
    key(&wid, &["ctrl+a", "BackSpace"]);
    type_text("ada@example.com");
    r.check(
        names[3],
        error_line(&w("email")).is_none() && field(&view, "f", "email") == json!("ada@example.com"),
        format!("{} {:?}", field(&view, "f", "email"), error_line(&w("email"))),
    );

    // 5: Unicode through the IM. The non-ASCII characters are bound to spare keycodes first
    // (see `bind_chars`: xdotool's own per-character rebinding races GDK's keymap reads).
    // xdotool cannot type upper-case non-ASCII letters (it sends "Ñ" without Shift, giving
    // "ñ"), so the text has none.
    let name = entry("name");
    click(&wid, &window, &name);
    let text = "Zoë ñandú ✓ 日本 €";
    let bound = bind_chars(&WidgetExt::display(&window), text);
    if bound.is_ok() {
        type_text(text);
    }
    r.check(
        names[4],
        bound.is_ok() && field(&view, "f", "name") == json!(text),
        format!("{} entry={:?} keymap={bound:?}", field(&view, "f", "name"), name.text()),
    );
    if let Ok(codes) = &bound {
        unbind_keycodes(codes);
    }

    // 6: Select by keyboard.
    let dd = find::<gtk::DropDown>(&w("plan")).unwrap();
    key(&wid, &["Tab", "Tab"]);
    let on_dd = focus_in(&window, dd.upcast_ref());
    key(&wid, &["space"]);
    pump_for(Duration::from_millis(300));
    key(&wid, &["Down", "Return"]);
    pump_for(Duration::from_millis(300));
    let picked = field(&view, "f", "plan");
    r.check(
        names[5],
        on_dd && (picked == json!("pro") || picked == json!("free")) && dd.selected() != gtk::INVALID_LIST_POSITION,
        format!("focus on dropdown={on_dd} plan={picked} selected={}", dd.selected()),
    );

    // 7: Checkbox by Space (Tab from the dropdown).
    let cb = find::<gtk::CheckButton>(&w("agree")).unwrap();
    if !focus_in(&window, cb.upcast_ref()) {
        cb.grab_focus();
        pump();
    }
    key(&wid, &["space"]);
    r.check(
        names[6],
        cb.is_active() && field(&view, "f", "agree") == json!(true),
        format!("{}", field(&view, "f", "agree")),
    );

    // 8: Slider by keyboard (focus by Tab).
    let scale = find::<gtk::Scale>(&w("vol")).unwrap();
    key(&wid, &["Tab"]);
    let on_scale = focus_in(&window, scale.upcast_ref());
    let before = view.state_snapshot().get("$v").and_then(J::as_f64);
    key(&wid, &["Right", "Right"]);
    let after = view.state_snapshot().get("$v").and_then(J::as_f64);
    r.check(
        names[7],
        on_scale && before == Some(50.0) && after == Some(60.0),
        format!("focus={on_scale} {before:?} -> {after:?}"),
    );

    // 9-11: the send button by Return, Space and mouse.
    let send = w("send");
    key(&wid, &["Tab"]);
    if !focus_in(&window, &send) {
        send.grab_focus();
        pump();
    }
    let n0 = events.borrow().len();
    key(&wid, &["Return"]);
    let n1 = events.borrow().len();
    let payload_ok = events.borrow().last().is_some_and(|e| {
        e.message == "Signed up"
            && e.form_state["f"]["email"]["value"] == json!("ada@example.com")
            && e.form_state["f"]["agree"]["value"] == json!(true)
    });
    r.check(names[8], n1 == n0 + 1 && payload_ok, format!("{n0} -> {n1}"));
    key(&wid, &["space"]);
    let n2 = events.borrow().len();
    r.check(names[9], n2 == n1 + 1, format!("{n1} -> {n2}"));
    click(&wid, &window, &send);
    let n3 = events.borrow().len();
    r.check(names[10], n3 == n2 + 1, format!("{n2} -> {n3}"));

    // 12: three separate clicks on a @Set button.
    let bump = w("bump");
    for _ in 0..3 {
        click(&wid, &window, &bump);
        pump_for(Duration::from_millis(120));
    }
    let c = view.state_snapshot().get("$c").and_then(J::as_f64);
    r.check(names[11], c == Some(3.0) && visible_texts(&w("count")).join("") == "clicks 3", format!("$c={c:?}"));

    capture(&window, "artifacts/screenshots/forms/walkthrough-xdotool.png");
    window.close();
    pump();
    r.finish(json!({
        "mode": "real X11 input via xdotool under Xvfb (keyboard + mouse); separate from the signal-level suites",
        "events": events.borrow().len(),
    }));
}
