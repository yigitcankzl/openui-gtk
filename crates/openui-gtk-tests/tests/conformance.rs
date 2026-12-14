//! Pinned upstream conformance suite against the pinned runtime (no GTK).
//!
//! - Level 1 (program): every case folder under `tests/fixtures/upstream/1.0`.
//! - Level 2 (interactions, runtime-only): `interactions.json` replayed on the runtime API.
//!   This is NOT the native GTK result; native interactions are in `gtk_go_gate.rs` (M0) and
//!   the native L2 runner (M2).
//!
//! Results are written to `artifacts/test-results/conformance-*.json`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use openui_gtk_tests::canonical::fixture_functions;
use openui_gtk_tests::fixtures::{self, CaseResult};
use openui_lang::runtime::{Effect, Event, Runtime, ToolError};
use openui_lang::{Element, Library, Value};
use serde_json::{Value as J, json};

fn write_result(name: &str, results: &[CaseResult], total: usize) {
    let dir = fixtures::repo_root().join("artifacts/test-results");
    std::fs::create_dir_all(&dir).unwrap();
    let passed = results.iter().filter(|r| r.diffs.is_empty()).count();
    let doc = json!({
        "suite": name,
        "fixtures": "tests/fixtures/upstream/1.0",
        "runtime": "crates/openui-gtk-lang (openui-gtk-lang 0.2.0: openui-lang 0.1.1 + patches)",
        "total": total,
        "passed": passed,
        "failed": total - passed,
        "cases": results.iter().map(|r| json!({"case": r.name, "kind": r.kind, "pass": r.diffs.is_empty(), "diffs": r.diffs})).collect::<Vec<_>>(),
    });
    std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
}

#[test]
fn level_1_program_cases() {
    let dir = fixtures::upstream_dir();
    let lib = fixtures::load_library(&dir);
    let cases = fixtures::cases(&dir);
    assert_eq!(cases.len(), 59, "pinned suite has 59 case folders");
    let results: Vec<CaseResult> = cases.iter().map(|c| fixtures::run_program_case(c, &lib)).collect();
    write_result("conformance-l1", &results, cases.len());
    let failures: Vec<String> = results
        .iter()
        .filter(|r| !r.diffs.is_empty())
        .map(|r| format!("{}\n  {}", r.name, r.diffs.join("\n  ")))
        .collect();
    assert!(failures.is_empty(), "{} of {} L1 cases fail:\n{}", failures.len(), cases.len(), failures.join("\n"));
}

/// A host for runtime-only replay: tools answer at once with the result the case set.
#[derive(Default)]
struct ReplayHost {
    tools: HashMap<String, J>,
    calls: Vec<J>,
    events: Vec<Event>,
}

impl ReplayHost {
    fn drain(&mut self, rt: &mut Runtime, effects: Vec<Effect>) {
        let mut queue: std::collections::VecDeque<Effect> = effects.into();
        while let Some(e) = queue.pop_front() {
            match e {
                Effect::Fetch { id, tool, args, .. } => {
                    let answer = if let Some(result) = self.tools.get(&tool) {
                        self.calls.push(json!({ "tool": tool, "args": args.to_json() }));
                        Ok(Value::from_json(result))
                    } else {
                        Err(ToolError::NotFound { tools: self.tools.keys().cloned().collect() })
                    };
                    queue.extend(rt.deliver(id, answer, 0));
                }
                Effect::Event(ev) => self.events.push(ev),
                Effect::Redraw | Effect::Wake { .. } => {}
            }
        }
    }
}

/// The element written as statement `id`, and the name of the form around it.
fn locate(el: &Element, id: &str, form: Option<String>) -> Option<(Element, Option<String>)> {
    if el.statement.as_deref() == Some(id) {
        return Some((el.clone(), form));
    }
    let form = if el.name == "Form" {
        el.props.get("name").and_then(Value::as_str).map(str::to_string).or(form)
    } else {
        form
    };
    fn search(v: &Value, id: &str, form: &Option<String>) -> Option<(Element, Option<String>)> {
        match v {
            Value::Element(e) => locate(e, id, form.clone()),
            Value::List(items) => items.iter().find_map(|i| search(i, id, form)),
            Value::Map(m) => m.values().find_map(|i| search(i, id, form)),
            _ => None,
        }
    }
    el.props.values().find_map(|v| search(v, id, &form))
}

fn event_json(e: &Event) -> J {
    json!({
        "type": e.kind,
        "humanFriendlyMessage": e.message,
        "params": Value::Map(e.params.clone()).to_json(),
        "formState": e.form_state.to_json(),
        "formName": e.form_name,
    })
}

fn replay(dir: &Path, lib: &Arc<Library>) -> Vec<String> {
    let program = std::fs::read_to_string(dir.join("input.oui")).unwrap();
    let case = fixtures::read_json(&dir.join("interactions.json"));
    let steps = case["interactions"].as_array().unwrap().clone();
    let expected = &case["expected"];
    let mut host = ReplayHost::default();
    let mut rt = Runtime::new(lib.clone());
    rt.set_functions(fixture_functions());
    let first_user = steps.iter().position(|s| s.get("tool").is_none()).unwrap_or(steps.len());
    for s in &steps[..first_user] {
        host.tools.insert(s["tool"].as_str().unwrap().to_string(), s["result"].clone());
    }
    let fx = rt.set_program(openui_lang::parse(&program, lib), false);
    host.drain(&mut rt, fx);
    let mut diffs = Vec::new();
    for (i, s) in steps.iter().enumerate().skip(first_user) {
        if let Some(t) = s.get("tool") {
            host.tools.insert(t.as_str().unwrap().to_string(), s["result"].clone());
            continue;
        }
        let (id, typed) = match s.get("type") {
            Some(t) => (t[0].as_str().unwrap(), Some(t[1].as_str().unwrap())),
            None => (s["click"].as_str().unwrap(), None),
        };
        let Some(root) = rt.tree().0 else {
            diffs.push(format!("step {i}: nothing rendered"));
            break;
        };
        let Some((el, form)) = locate(&root, id, None) else {
            diffs.push(format!("step {i}: no element for statement {id}"));
            break;
        };
        let fx = match typed {
            Some(text) => match el.props.get("value") {
                Some(Value::Bind(target)) => rt.write(target, Value::Str(text.into())),
                _ => {
                    let name = el.props.get("name").and_then(Value::as_str).unwrap_or(id).to_string();
                    rt.set_field(form.as_deref(), "input", &name, Value::Str(text.into()))
                }
            },
            None => {
                let label = el.props.get("label").and_then(Value::as_str).unwrap_or("").to_string();
                let plan = match el.props.get("action") {
                    Some(Value::Plan(p)) => Some(p.clone()),
                    _ => None,
                };
                rt.act(&label, form.as_deref(), plan.as_ref())
            }
        };
        host.drain(&mut rt, fx);
    }
    let want = expected["events"].as_array().cloned().unwrap_or_default();
    let got: Vec<J> = host.events.iter().map(event_json).collect();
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
        for (k, v) in state {
            let got = rt.store().get(k).map_or(J::Null, Value::to_json);
            if &got != v {
                diffs.push(format!("state {k}: expected {v}, got {got}"));
            }
        }
    }
    if let Some(calls) = expected.get("toolCalls") {
        let mut collapsed: Vec<J> = Vec::new();
        for c in &host.calls {
            if collapsed.last() != Some(c) {
                collapsed.push(c.clone());
            }
        }
        if calls != &json!(collapsed) {
            diffs.push(format!("toolCalls: expected {calls}, got {}", json!(collapsed)));
        }
    }
    diffs
}

#[test]
fn level_2_interactions_runtime_only() {
    let dir = fixtures::upstream_dir();
    let lib = fixtures::load_library(&dir);
    let cases: Vec<_> = fixtures::cases(&dir).into_iter().filter(|c| c.join("interactions.json").exists()).collect();
    assert_eq!(cases.len(), 12, "pinned suite has 12 interaction cases");
    let results: Vec<CaseResult> = cases
        .iter()
        .map(|c| CaseResult {
            name: c.strip_prefix(&dir).unwrap().display().to_string(),
            kind: "interaction-runtime-only",
            diffs: replay(c, &lib),
        })
        .collect();
    write_result("conformance-l2-runtime-only", &results, cases.len());
    let failures: Vec<String> = results
        .iter()
        .filter(|r| !r.diffs.is_empty())
        .map(|r| format!("{}\n  {}", r.name, r.diffs.join("\n  ")))
        .collect();
    assert!(failures.is_empty(), "{} of {} L2 cases fail:\n{}", failures.len(), cases.len(), failures.join("\n"));
}

/// Negative controls: the comparison must catch a wrong root, a missing error, a wrong
/// state value and a wrong streamed result, or a green suite would mean nothing.
#[test]
fn runner_detects_mismatches() {
    let dir = fixtures::upstream_dir();
    let lib = fixtures::load_library(&dir);
    let case = dir.join("actions/001-several-actions");
    let input = std::fs::read_to_string(case.join("input.oui")).unwrap();
    let got = openui_gtk_tests::canonical::summary(openui_lang::parse(&input, &lib), &lib);
    let expected = fixtures::read_json(&case.join("expected.json"));
    assert!(fixtures::compare(&expected, &got).is_empty());

    let mut wrong_root = expected.clone();
    wrong_root["root"]["props"]["children"][0]["props"]["label"] = json!("Bumped");
    assert!(!fixtures::compare(&wrong_root, &got).is_empty());

    let mut wrong_state = expected.clone();
    wrong_state["state"]["$m"] = json!(8);
    assert!(!fixtures::compare(&wrong_state, &got).is_empty());

    let mut extra_error = expected.clone();
    extra_error["errors"] = json!([{ "code": "unknown-component" }]);
    assert!(!fixtures::compare(&extra_error, &got).is_empty());

    // A truncated program must not match the full expected tree.
    let truncated = openui_gtk_tests::canonical::summary(openui_lang::parse(&input[..input.len() / 2], &lib), &lib);
    assert!(!fixtures::compare(&expected, &truncated).is_empty());
}
