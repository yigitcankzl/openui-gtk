//! Native level-2 conformance: every pinned upstream `interactions.json` case replayed through
//! REAL GTK widgets of an `OpenUiView` (run under `xvfb-run`).
//!
//! - `{ "type": [id, text] }`: the `GtkEntry` mounted for statement `id` gets focus, its text is
//!   selected and deleted with the `backspace` key-binding signal, and `text` is typed with
//!   GtkText's `insert-at-cursor` (the signal key bindings and input methods use).
//! - `{ "click": id }`: the `GtkButton` mounted for statement `id` emits `clicked` (what a
//!   pointer click, Enter or Space end in).
//! - `{ "tool": name, "result": json }`: the host registers tool `name` answering `result`
//!   (unregistered tools never run, as in the runtime-only replay).
//!
//! Events come from `OpenUiView::on_event`, state from `state_snapshot`, tool calls from the
//! registered handlers. Results: `artifacts/test-results/conformance-l2-native.json`, kept
//! separate from the runtime-only replay (`conformance-l2-runtime-only.json`). The real
//! keyboard/mouse walkthrough (xdotool) is a separate suite (`gtk_walkthrough`).

#[path = "common/mod.rs"]
mod common;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use common::*;
use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, ToolCall, ToolResponder, ViewEvent, ViewOptions};
use openui_gtk_tests::fixtures;
use serde_json::{Value as J, json};

fn library(dir: &Path) -> Library {
    let text = std::fs::read_to_string(dir.join("library.json")).expect("library.json");
    Library::from_json_str(&text).expect("fixture library").with_function("Upper", |args| {
        Ok(match args.values().next() {
            Some(J::String(s)) => J::String(s.to_uppercase()),
            Some(J::Null) | None => J::Null,
            Some(other) => J::String(other.to_string().to_uppercase()),
        })
    })
}

fn event_json(e: &openui_gtk::HostEvent) -> J {
    json!({
        "type": e.kind,
        "humanFriendlyMessage": e.message,
        "params": e.params,
        "formState": e.form_state,
        "formName": e.form_name,
    })
}

struct CaseOutcome {
    diffs: Vec<String>,
    steps: Vec<String>,
    tool_calls: Vec<J>,
    events: Vec<J>,
}

fn run_case(window: &gtk::Window, dir: &Path, lib: &Library, mutate_expected: bool) -> CaseOutcome {
    let program = std::fs::read_to_string(dir.join("input.oui")).unwrap();
    let case = fixtures::read_json(&dir.join("interactions.json"));
    let steps = case["interactions"].as_array().unwrap().clone();
    let mut expected = case["expected"].clone();
    if mutate_expected {
        // Negative control: an impossible expectation must fail.
        expected["state"] = json!({ "$never": "set" });
    }

    let view = OpenUiView::new(lib.clone(), ViewOptions::default());
    window.set_child(Some(&view.widget()));
    let results: Rc<RefCell<HashMap<String, J>>> = Rc::default();
    let calls: Rc<RefCell<Vec<J>>> = Rc::default();
    let events: Rc<RefCell<Vec<J>>> = Rc::default();
    let e = events.clone();
    view.on_event(move |ev| {
        if let ViewEvent::Host(h) = ev {
            e.borrow_mut().push(event_json(h));
        }
    });
    let register = |name: &str| {
        let (r, c) = (results.clone(), calls.clone());
        view.register_tool(name, move |call: ToolCall, resp: ToolResponder| {
            c.borrow_mut().push(json!({ "tool": call.tool, "args": call.args }));
            let answer = r.borrow().get(&call.tool).cloned().unwrap_or(J::Null);
            resp.resolve(Ok(answer));
        })
        .unwrap();
    };
    let first_user = steps.iter().position(|s| s.get("tool").is_none()).unwrap_or(steps.len());
    for s in &steps[..first_user] {
        let name = s["tool"].as_str().unwrap();
        results.borrow_mut().insert(name.to_string(), s["result"].clone());
        register(name);
    }
    view.set_program(&program).unwrap();
    pump();

    let mut diffs = Vec::new();
    let mut log = Vec::new();
    for (i, s) in steps.iter().enumerate().skip(first_user) {
        if let Some(t) = s.get("tool") {
            let name = t.as_str().unwrap();
            results.borrow_mut().insert(name.to_string(), s["result"].clone());
            register(name);
            log.push(format!("register tool {name}"));
            continue;
        }
        let (id, typed) = match s.get("type") {
            Some(t) => (t[0].as_str().unwrap(), Some(t[1].as_str().unwrap())),
            None => (s["click"].as_str().unwrap(), None),
        };
        let Some(widget) = widget_of(&view, id) else {
            diffs.push(format!("step {i}: no native widget for statement {id}"));
            break;
        };
        match typed {
            Some(text) => {
                let Some(entry) = find::<gtk::Entry>(&widget) else {
                    diffs.push(format!("step {i}: statement {id} has no GtkEntry ({})", widget.type_().name()));
                    break;
                };
                type_into(&entry, text);
                log.push(format!("type {text:?} into GtkEntry of {id} (backspace + insert-at-cursor)"));
            }
            None => {
                let Some(button) = widget.downcast_ref::<gtk::Button>().cloned() else {
                    diffs.push(format!("step {i}: statement {id} is a {}, not a GtkButton", widget.type_().name()));
                    break;
                };
                if !button.is_sensitive() {
                    diffs.push(format!("step {i}: button {id} is insensitive"));
                }
                button.emit_clicked();
                log.push(format!("click GtkButton {id} (clicked)"));
            }
        }
        pump();
    }
    pump();

    let want = expected["events"].as_array().cloned().unwrap_or_default();
    let got = events.borrow().clone();
    let events_ok = want.len() == got.len()
        && want.iter().zip(&got).all(|(w, g)| {
            w.as_object().unwrap().iter().all(|(k, v)| match (v, g.get(k)) {
                (J::Null, None) | (J::Null, Some(J::Null)) => true,
                (v, Some(g)) => v == g,
                (_, None) => false,
            })
        });
    if !events_ok {
        diffs.push(format!("events: expected {}, got {}", json!(want), json!(got)));
    }
    if let Some(state) = expected.get("state").and_then(J::as_object) {
        let snap = view.state_snapshot();
        for (k, v) in state {
            let got = snap.get(k).cloned().unwrap_or(J::Null);
            if &got != v {
                diffs.push(format!("state {k}: expected {v}, got {got}"));
            }
        }
    }
    let raw_calls = calls.borrow().clone();
    if let Some(want_calls) = expected.get("toolCalls") {
        // Same rule as the runtime-only replay: consecutive identical calls count once.
        let mut collapsed: Vec<J> = Vec::new();
        for c in &raw_calls {
            if collapsed.last() != Some(c) {
                collapsed.push(c.clone());
            }
        }
        if want_calls != &json!(collapsed) {
            diffs.push(format!("toolCalls: expected {want_calls}, got {}", json!(collapsed)));
        }
    }
    // Native-only extra: no mutation ran twice for one click.
    let mutation_calls = raw_calls.iter().filter(|c| c["tool"] == "createTicket").count();
    if mutation_calls > 1 {
        diffs.push(format!("duplicate mutation: createTicket ran {mutation_calls} times"));
    }
    drop(view);
    window.set_child(None::<&gtk::Widget>);
    pump();
    CaseOutcome { diffs, steps: log, tool_calls: raw_calls, events: got }
}

fn main() {
    init_gtk();
    let mut r = Report::new("conformance-l2-native");
    let dir = fixtures::upstream_dir();
    let lib = library(&dir);
    let cases: Vec<_> = fixtures::cases(&dir).into_iter().filter(|c| c.join("interactions.json").exists()).collect();
    r.check("pinned suite has 12 interaction cases", cases.len() == 12, format!("{} cases", cases.len()));

    let window = gtk::Window::builder().title("openui-l2-native").default_width(520).default_height(360).build();
    window.present();
    pump();

    let mut per_case = Vec::new();
    for case in &cases {
        let name = case.strip_prefix(&dir).unwrap().display().to_string();
        let out = run_case(&window, case, &lib, false);
        r.check(&format!("native L2 {name}"), out.diffs.is_empty(), out.diffs.join("; "));
        per_case.push(json!({
            "case": name, "pass": out.diffs.is_empty(), "diffs": out.diffs,
            "native_steps": out.steps, "tool_calls": out.tool_calls, "events": out.events,
        }));
    }
    // Negative control: the same runner must report a wrong expectation.
    let control = run_case(&window, &dir.join("state/002-binding-two-way"), &lib, true);
    r.check(
        "negative control: a wrong expected state is reported",
        !control.diffs.is_empty(),
        control.diffs.join("; "),
    );
    window.close();
    let passed = per_case.iter().filter(|c| c["pass"] == true).count();
    r.finish(json!({
        "fixtures": "tests/fixtures/upstream/1.0",
        "mode": "native GTK widgets (signal level); see gtk-walkthrough-xdotool.json for real X11 input",
        "total": per_case.len(), "passed": passed, "failed": per_case.len() - passed,
        "cases": per_case,
    }));
}
