//! The canonical program summary of the upstream conformance suite
//! (`tests/fixtures/upstream/1.0/README.md`, "How the tree is summarized"), produced from the
//! pinned runtime. Written for this project; it does not reuse the runtime crate's own tests.

use std::sync::Arc;

use openui_lang::eval::{Eval, Host};
use openui_lang::parse::Parsed;
use openui_lang::runtime::Runtime;
use openui_lang::{Element, Library, Map, Plan, Step, Value};
use serde_json::{Value as J, json};

/// The fixture library's one custom function: `@Upper(text)`.
pub fn fixture_functions() -> openui_lang::runtime::Functions {
    Arc::new(|name: &str, args: &Map| match name {
        "Upper" => match args.values().next() {
            Some(Value::Str(s)) => Ok(Value::Str(s.to_uppercase())),
            Some(Value::Null) | None => Ok(Value::Null),
            Some(other) => Ok(Value::Str(openui_lang::js::to_string(other).to_uppercase())),
        },
        _ => Err(format!("no implementation of @{name}")),
    })
}

/// Evaluates `Set` values with the runtime's state at stream end: no query has returned, so a
/// query reads its defaults and a mutation reads the idle record.
struct EndOfStream<'a> {
    rt: &'a Runtime,
    lib: &'a Library,
    functions: openui_lang::runtime::Functions,
}

impl Host for EndOfStream<'_> {
    fn state(&self, name: &str) -> Value {
        self.rt.store().get(name).cloned().unwrap_or(Value::Null)
    }

    fn result(&self, name: &str) -> Value {
        let parsed = self.rt.parsed();
        if let Some(q) = parsed.queries.iter().find(|q| q.id == name) {
            return q.defaults.as_ref().map_or(Value::Null, |d| Eval::new(self.lib, self).eval(d, false));
        }
        if parsed.mutations.iter().any(|m| m.id == name) {
            let mut m = Map::new();
            m.insert("status".into(), Value::Str("idle".into()));
            m.insert("data".into(), Value::Null);
            m.insert("error".into(), Value::Null);
            return Value::Map(m);
        }
        Value::Null
    }

    fn function(&self, name: &str, args: &Map) -> Result<Value, String> {
        (self.functions)(name, args)
    }
}

fn plan(p: &Plan, host: &EndOfStream<'_>) -> J {
    let actions: Vec<J> = p
        .steps
        .iter()
        .map(|s| match s {
            Step::ToAssistant { message, context } => {
                let mut args = vec![json!(message)];
                if let Some(c) = context {
                    args.push(c.to_json());
                }
                json!({ "action": "ToAssistant", "args": args })
            }
            Step::OpenUrl { url } => json!({ "action": "OpenUrl", "args": [url] }),
            Step::Set { target, value } => {
                let v = Eval::new(host.lib, host).eval(value, false);
                json!({ "action": "Set", "args": [target, summarize(&v, host)] })
            }
            Step::Reset { targets } => json!({ "action": "Reset", "args": targets }),
            Step::Run { statement, .. } => json!({ "action": "Run", "args": [statement] }),
            Step::Custom { name, params } => {
                json!({ "action": name, "args": params.values().map(|v| summarize(v, host)).collect::<Vec<_>>() })
            }
        })
        .collect();
    json!({ "actions": actions })
}

fn element(el: &Element, host: &EndOfStream<'_>) -> J {
    let mut props = serde_json::Map::new();
    for (k, v) in &el.props {
        if v.is_null() {
            continue;
        }
        let s = summarize(v, host);
        if !s.is_null() {
            props.insert(k.clone(), s);
        }
    }
    json!({ "type": el.name, "props": props })
}

fn summarize(v: &Value, host: &EndOfStream<'_>) -> J {
    match v {
        Value::Element(el) => element(el, host),
        Value::Plan(p) => plan(p, host),
        Value::Bind(target) => json!({ "$binding": target }),
        Value::List(items) => J::Array(items.iter().map(|i| summarize(i, host)).collect()),
        Value::Map(m) => J::Object(m.iter().map(|(k, v)| (k.clone(), summarize(v, host))).collect()),
        other => other.to_json(),
    }
}

/// Summarizes a parse the way `expected.json` is written.
pub fn summary(parsed: Parsed, lib: &Arc<Library>) -> J {
    let functions = fixture_functions();
    let mut rt = Runtime::new(lib.clone());
    rt.set_functions(functions.clone());
    let _ = rt.set_program(parsed, false);
    let mut out = runtime_summary(&rt, lib, functions);
    let tree = rt.tree().0;
    let serialized = tree.as_ref().map(|el| openui_lang::serialize::program(el, &rt.store().snapshot(), lib));
    out["serialized"] = json!(serialized);
    out
}

/// Like [`summary`], with the library's own function implementations (for libraries other than
/// the fixture library). No `serialized` key.
pub fn summary_with(parsed: Parsed, lib: &Arc<Library>, functions: openui_lang::runtime::Functions) -> J {
    let mut rt = Runtime::new(lib.clone());
    rt.set_functions(functions.clone());
    let _ = rt.set_program(parsed, false);
    runtime_summary(&rt, lib, functions)
}

/// The canonical summary of what a runtime holds now (`root`, `errors` with their structural
/// fields, `unresolved`, `orphans`, `incomplete`, `state`), for a runtime a test drives itself,
/// e.g. while streaming. `functions` must be the ones installed on the runtime; they evaluate
/// `Set` values.
pub fn runtime_summary(rt: &Runtime, lib: &Arc<Library>, functions: openui_lang::runtime::Functions) -> J {
    let parsed = rt.parsed();
    let (tree, eval_problems) = rt.tree();
    let host = EndOfStream { rt, lib, functions };
    let root = tree.as_ref().map_or(J::Null, |el| element(el, &host));
    let errors: Vec<J> = parsed
        .errors
        .iter()
        .chain(eval_problems.iter())
        .map(|p| {
            let mut o = serde_json::Map::new();
            o.insert("source".into(), serde_json::to_value(p.source).unwrap());
            o.insert("code".into(), json!(p.code));
            if let Some(s) = &p.statement_id {
                o.insert("statementId".into(), json!(s));
            }
            if let Some(c) = &p.component {
                o.insert("component".into(), json!(c));
            }
            if let Some(path) = &p.path {
                o.insert("path".into(), json!(path));
            }
            J::Object(o)
        })
        .collect();
    let state: serde_json::Map<String, J> =
        rt.store().snapshot().iter().map(|(k, v)| (k.clone(), v.to_json())).collect();
    json!({
        "root": root,
        "errors": errors,
        "unresolved": parsed.unresolved,
        "orphans": parsed.orphans,
        "incomplete": parsed.incomplete,
        "state": state,
    })
}
