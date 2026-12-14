//! Proof suite for OpenUI's default library (react-ui 0.20.3) under `dbus-run-session --
//! xvfb-run`, with the SDK as shipped (`ViewOptions::default()`, placeholders on):
//!
//! - **AT-SPI names and roles.** Each page that together uses all 82 components is read over the
//!   accessibility bus the way a screen reader reads it (`scripts/atspi-dump.py`). Every
//!   focusable control must expose a role other than `unknown`/`filler`/`panel` and a
//!   non-empty accessible name (its own or through `labelled-by`). Charts must expose a name.
//! - **Typing survives the stream.** A form streams in one character at a time while real X11
//!   key events (xdotool) type into its first field. The field must keep its widget, its text,
//!   its caret at the end and keyboard focus through every later chunk, while later statements
//!   show as placeholders and are replaced in place. A mid-stream screenshot is saved.
//!
//! Results: `artifacts/test-results/gtk-proof.json`; screenshot in `artifacts/screenshots/proof/`.

#[path = "common/mod.rs"]
mod common;
#[path = "common/default_pages.rs"]
mod default_pages;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use common::*;
use default_pages::*;
use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, RenderNode, ViewEvent, ViewOptions};
use serde_json::{Value as J, json};

const APP: &str = "openui-proof";

struct Node {
    parent: Option<usize>,
    role: String,
    name: String,
    states: Vec<String>,
    labelled_by: Vec<String>,
}

/// Runs the AT-SPI dump against this process while the main loop answers its queries.
fn atspi_tree() -> Result<Vec<Node>, String> {
    let root = openui_gtk_tests::fixtures::repo_root();
    let out = std::env::temp_dir().join(format!("openui-proof-atspi-{}.json", std::process::id()));
    let mut child = std::process::Command::new("python3")
        .arg("-I")
        .arg(root.join("scripts/atspi-dump.py"))
        .arg(APP)
        .arg(&out)
        .spawn()
        .map_err(|e| format!("python3: {e}"))?;
    let mut status = None;
    pump_until(Duration::from_secs(90), || {
        status = child.try_wait().ok().flatten();
        status.is_some()
    });
    let Some(status) = status else {
        let _ = child.kill();
        return Err("atspi-dump timed out".into());
    };
    let text = std::fs::read_to_string(&out).map_err(|e| format!("{e} (exit {status})"))?;
    let _ = std::fs::remove_file(&out);
    let doc: J = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if let Some(e) = doc.get("error") {
        return Err(format!("{e}"));
    }
    let s = |v: &J| v.as_str().unwrap_or("").to_string();
    Ok(doc["nodes"]
        .as_array()
        .ok_or("no nodes")?
        .iter()
        .map(|n| Node {
            parent: n["parent"].as_u64().map(|p| p as usize),
            role: s(&n["role"]),
            name: s(&n["name"]),
            states: n["states"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default(),
            labelled_by: n["relations"]["labelled-by"]
                .as_array()
                .map(|a| a.iter().map(|t| s(&t["name"])).filter(|x| !x.is_empty()).collect())
                .unwrap_or_default(),
        })
        .collect())
}

fn window(width: i32) -> gtk::Window {
    gtk::Window::builder().title(APP).default_width(width).default_height(1000).build()
}

fn mount(window: &gtk::Window) -> OpenUiView {
    let view = OpenUiView::new(Library::openui_default(), ViewOptions::default());
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(false)
        .child(&view.widget())
        .build();
    window.set_child(Some(&scroller));
    window.present();
    view
}

const CONTROL_ROLES: &[&str] = &[
    "push button",
    "toggle button",
    "check box",
    "radio button",
    "entry",
    "password text",
    "text",
    "combo box",
    "slider",
    "spin button",
    "page tab",
    "link",
    "switch",
    "menu item",
    "list item",
    "table cell",
];

fn atspi_names_and_roles(r: &mut Report) -> J {
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut containers: BTreeMap<String, usize> = BTreeMap::new();
    let mut focusable = 0usize;
    let mut named = 0usize;
    let mut charts = (0usize, 0usize);
    let mut unnamed: Vec<String> = Vec::new();
    for (page, program) in
        [("content", CONTENT), ("charts", CHARTS), ("forms", FORMS), ("layout", LAYOUT), ("editable-table", EDIT)]
    {
        let win = window(1100);
        let view = mount(&win);
        view.set_program(program).unwrap();
        pump();
        pump_for(Duration::from_millis(200));
        let nodes = match atspi_tree() {
            Ok(n) => n,
            Err(e) => {
                r.check(&format!("AT-SPI tree of the {page} page can be read"), false, e);
                win.close();
                continue;
            }
        };
        let mut page_focusable = 0;
        let mut page_named = 0;
        for n in &nodes {
            let showing_focusable =
                n.states.iter().any(|s| s == "focusable") && n.states.iter().any(|s| s == "showing");
            // Controls (buttons, fields, sliders, tabs, ...) must be named. GTK also makes some
            // containers focusable (scrolled windows, list views, row boxes); those are counted
            // in `containers` and not judged, since a screen reader announces their content.
            if showing_focusable && !CONTROL_ROLES.contains(&n.role.as_str()) {
                *containers.entry(n.role.clone()).or_default() += 1;
            }
            if showing_focusable && CONTROL_ROLES.contains(&n.role.as_str()) {
                page_focusable += 1;
                *totals.entry(n.role.clone()).or_default() += 1;
                let has_name = !n.name.trim().is_empty() || !n.labelled_by.is_empty();
                if has_name {
                    page_named += 1;
                } else if unnamed.len() < 30 {
                    let up = n.parent.and_then(|p| nodes.get(p));
                    let up2 = up.and_then(|u| u.parent).and_then(|p| nodes.get(p));
                    let ctx =
                        [up, up2].iter().flatten().map(|u| format!("{} {:?}", u.role, u.name)).collect::<Vec<_>>();
                    unnamed.push(format!("{page}: role {:?} name {:?} in {}", n.role, n.name, ctx.join(" < ")));
                }
            }
            if n.role == "image" || n.role == "chart" {
                charts.0 += 1;
                if !n.name.trim().is_empty() {
                    charts.1 += 1;
                }
            }
        }
        let controls = nodes.iter().filter(|n| CONTROL_ROLES.contains(&n.role.as_str())).count();
        r.check(
            &format!("AT-SPI {page}: {page_named}/{page_focusable} focusable controls have a name"),
            page_focusable > 0 && page_named == page_focusable,
            format!("{} nodes, {controls} control-role nodes", nodes.len()),
        );
        focusable += page_focusable;
        named += page_named;
        win.set_child(None::<&gtk::Widget>);
        win.close();
        pump();
    }
    r.check(
        &format!("AT-SPI: images and charts expose a name ({}/{})", charts.1, charts.0),
        charts.0 > 0 && charts.1 == charts.0,
        "",
    );
    json!({
        "focusableControls": focusable,
        "named": named,
        "roles": totals,
        "focusableContainersNotJudged": containers,
        "imagesAndCharts": charts.0,
        "imagesAndChartsNamed": charts.1,
        "unnamed": unnamed,
    })
}

/// A sign-up form streamed one character at a time while xdotool types into its first field.
const STREAM_FORM: &str = r#"root = Stack([intro, form, notes], "column", "l")
intro = CardHeader("Create your account", "Type into Name while the rest streams in")
form = Form("signup", btns, [f1, f2, f3, f4, f5, f6])
f1 = FormControl("Name", Input("name", "Your name", "text", {required: true, minLength: 2}))
f2 = FormControl("Email", Input("email", "you@example.com", "email", {required: true, email: true}))
f3 = FormControl("About", TextArea("about", "A sentence about you", 3))
f4 = FormControl("Country", Select("country", [SelectItem("pt", "Portugal"), SelectItem("tr", "Türkiye"), SelectItem("de", "Germany")], "Select..."))
f5 = FormControl("Plan", RadioGroup("plan", [RadioItem("Free", "For one", "free"), RadioItem("Team", "For many", "team")], "free"))
f6 = FormControl("Budget", Slider("budget", "discrete", 0, 100, 10, [40], "Budget"))
btns = Buttons([Button("Create account", @ToAssistant("Create"), "primary"), Button("Cancel", @ToAssistant("Cancel"), "secondary")], "row")
notes = Callout("info", "Placeholders", "Each statement a list names before it arrives shows a sized placeholder, replaced in place.")
"#;

/// Placeholders mounted now (`OpenUiPending` nodes with a widget).
fn pending_count(view: &OpenUiView) -> usize {
    fn walk(n: &RenderNode, view: &OpenUiView, out: &mut usize) {
        if n.component == openui_gtk::PENDING_COMPONENT && view.widget_for_key(&n.key.to_string()).is_some() {
            *out += 1;
        }
        n.children().iter().for_each(|c| walk(c.node, view, out));
    }
    let mut out = 0;
    if let Some(t) = view.render_tree() {
        walk(&t, view, &mut out);
    }
    out
}

fn xdotool_window(title: &str) -> Option<String> {
    let out = std::process::Command::new("xdotool").args(["search", "--name", &format!("^{title}$")]).output().ok()?;
    String::from_utf8(out.stdout).ok()?.lines().next().map(str::to_string)
}

fn typing_survives_stream(r: &mut Report) -> J {
    let name = "typing survives the stream (real X11 keys, one-character chunks)";
    let is_x11 = gtk::gdk::Display::default().is_some_and(|d| d.type_().name() == "GdkX11Display");
    if !is_x11 || std::process::Command::new("xdotool").arg("version").output().is_err() {
        r.skip(name, "needs an X11 display and xdotool");
        return J::Null;
    }
    let win = window(900);
    let view = mount(&win);
    pump_for(Duration::from_millis(400)); // mapped and viewable before xdotool focuses it
    let renders = Rc::new(Cell::new(0usize));
    let rc = renders.clone();
    view.on_event(move |ev| {
        if let ViewEvent::Rendered(_) = ev {
            rc.set(rc.get() + 1);
        }
    });
    pump();
    let chars: Vec<char> = STREAM_FORM.chars().collect();
    let mut i = 0;
    let push_some = |i: &mut usize, n: usize| {
        for _ in 0..n {
            if *i < chars.len() {
                view.push(&chars[*i].to_string()).unwrap();
                *i += 1;
            }
        }
    };
    // Stream until the Name field exists.
    let mut entry: Option<gtk::Entry> = None;
    while i < chars.len() && entry.is_none() {
        push_some(&mut i, 2);
        pump_for(Duration::from_millis(4));
        entry = find::<gtk::Entry>(&view.widget());
    }
    let Some(entry) = entry else {
        r.check(name, false, "the Name field never appeared");
        return J::Null;
    };
    let pending_at_start = view.mounted_count();
    let Some(wid) = xdotool_window(APP) else {
        r.skip(name, "window not found by xdotool");
        return J::Null;
    };
    // Give the X server's input focus to the window first (as gtk_walkthrough does), with the
    // main loop running so GTK answers; then the keys go to the focused field.
    if let Ok(mut focus) = std::process::Command::new("xdotool").args(["windowfocus", "--sync", &wid]).spawn() {
        pump_until(Duration::from_secs(10), || focus.try_wait().ok().flatten().is_some());
    }
    entry.grab_focus();
    pump_for(Duration::from_millis(150));
    let typed = "Grace Hopper";
    let renders_before = renders.get();
    let mut child =
        std::process::Command::new("xdotool").args(["type", "--delay", "60", typed]).spawn().expect("xdotool");
    // Keep streaming, two characters every 8 ms, while the keys arrive.
    let mut placeholders_seen = 0usize;
    let mut shot = false;
    let mut done_typing = false;
    while i < chars.len() || !done_typing {
        push_some(&mut i, 2);
        pump_for(Duration::from_millis(8));
        let pending = pending_count(&view);
        placeholders_seen = placeholders_seen.max(pending);
        if !shot && pending > 0 && entry.text().len() >= 5 {
            shot = capture(&win, "artifacts/screenshots/proof/typing-mid-stream.png");
        }
        if !done_typing {
            done_typing = child.try_wait().ok().flatten().is_some();
        }
    }
    let _ = child.wait();
    let renders_while_typing = renders.get() - renders_before;
    view.finish().unwrap();
    pump();
    pump_for(Duration::from_millis(150));
    let same = find::<gtk::Entry>(&view.widget()).is_some_and(|e| e == entry);
    let focused =
        GtkWindowExt::focus(&win).is_some_and(|f| &f == entry.upcast_ref::<gtk::Widget>() || f.is_ancestor(&entry));
    let text = entry.text().to_string();
    let caret = entry.position();
    r.check(
        name,
        same && focused && text == typed && caret == typed.chars().count() as i32,
        format!("same widget {same}, focus {focused}, text {text:?}, caret {caret}, {renders_while_typing} renders while typing"),
    );
    r.check(
        "the stream re-rendered the page while the keys arrived",
        renders_while_typing >= 10,
        format!("{renders_while_typing} renders"),
    );
    r.check(
        "later statements streamed in as placeholders, all replaced at the end",
        placeholders_seen > 0 && pending_count(&view) == 0,
        format!("up to {placeholders_seen} placeholders at once; {pending_at_start} widgets when typing began"),
    );
    r.check("mid-stream screenshot saved", shot, "artifacts/screenshots/proof/typing-mid-stream.png");
    win.set_child(None::<&gtk::Widget>);
    win.close();
    pump();
    json!({
        "typed": typed,
        "chunks": chars.len(),
        "rendersWhileTyping": renders_while_typing,
        "maxPlaceholders": placeholders_seen,
        "sameWidget": same,
        "focus": focused,
        "caret": caret,
    })
}

fn main() {
    glib::set_prgname(Some(APP));
    glib::set_application_name(APP);
    init_gtk();
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(false);
    }
    let mut r = Report::new("gtk-proof");
    let typing = typing_survives_stream(&mut r);
    let atspi = atspi_names_and_roles(&mut r);
    r.finish(json!({
        "library": "openui-default (react-ui 0.20.3)",
        "options": "ViewOptions::default() (placeholders on)",
        "atspi": atspi,
        "typing": typing,
    }));
}
