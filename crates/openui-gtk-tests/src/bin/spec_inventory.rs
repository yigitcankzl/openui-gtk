//! Lists every component, prop, function and action of the pinned spec and writes the
//! coverage ledger skeleton `artifacts/coverage.json`.
//!
//! Sources (all pinned, see UPSTREAM.md):
//! - `specs/intelligent-ui/library.json`: the Intelligent UI `LibrarySpec` (components, their
//!   props in positional order, library functions and actions).
//! - `specs/openui-1.1/language.md`: built-in functions (section 3.4), built-in actions
//!   (section 6.3) and reserved call forms (section 1.3).
//!
//! Usage: `cargo run -p openui-gtk-tests --bin spec-inventory [-- --check]`. With `--check`
//! nothing is written; the run fails if the committed ledger's inventory differs.
//!
//! Statuses start as `missing`. Later milestones set `full`/`partial` only together with test
//! references; this tool keeps existing statuses for entries that still exist.

use std::collections::BTreeMap;

use openui_gtk_tests::fixtures::repo_root;
use serde_json::{Value as J, json};
use sha2::{Digest, Sha256};

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// A short type description of a prop schema.
fn type_of(schema: &J) -> String {
    if let Some(r) = schema.get("$ref").and_then(J::as_str) {
        return r.rsplit('/').next().unwrap_or(r).to_string();
    }
    if let Some(any) = schema.get("anyOf").and_then(J::as_array) {
        return any.iter().map(type_of).collect::<Vec<_>>().join(" | ");
    }
    if let Some(c) = schema.get("const") {
        return c.to_string();
    }
    match schema.get("type") {
        Some(J::String(t)) if t == "array" => format!("{}[]", schema.get("items").map_or("any".into(), type_of)),
        Some(J::String(t)) => t.clone(),
        Some(J::Array(ts)) => ts.iter().filter_map(J::as_str).collect::<Vec<_>>().join(" | "),
        _ if schema.as_object().is_some_and(|o| o.is_empty()) => "any".into(),
        _ => "object".into(),
    }
}

/// Component names a slot prop accepts: `$ref`s to `Node` (any component) or to component
/// `$defs`, directly, in arrays, or in `anyOf`.
fn slot_targets(schema: &J, components: &serde_json::Map<String, J>) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(s: &J, comps: &serde_json::Map<String, J>, out: &mut Vec<String>) {
        if let Some(r) = s.get("$ref").and_then(J::as_str) {
            let name = r.rsplit('/').next().unwrap_or(r);
            if name == "Node" || comps.contains_key(name) {
                out.push(name.to_string());
            }
        }
        if let Some(items) = s.get("items") {
            walk(items, comps, out);
        }
        if let Some(any) = s.get("anyOf").and_then(J::as_array) {
            any.iter().for_each(|a| walk(a, comps, out));
        }
    }
    walk(schema, components, &mut out);
    out
}

/// `$binding` props from a component signature (`value: $binding<...>`).
fn bindable(signature: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in signature.split([',', '(']) {
        if let Some((name, ty)) = part.split_once(':')
            && ty.trim_start().starts_with("$binding<")
        {
            out.push(name.trim().trim_end_matches('?').to_string());
        }
    }
    out
}

/// Built-in function names from the table in language.md section 3.4.
fn builtin_functions(language: &str) -> Vec<String> {
    let section = language.split("### 3.4 Built-in functions").nth(1).expect("section 3.4");
    let section = section.split("\n### ").next().unwrap();
    let mut out = Vec::new();
    for line in section.lines().filter(|l| l.starts_with("| `@")) {
        let first_cell = line.split('|').nth(1).unwrap_or("");
        for name in first_cell.split(',') {
            let n = name.trim().trim_matches('`').trim_start_matches('@');
            if !n.is_empty() {
                out.push(n.to_string());
            }
        }
    }
    out
}

/// Built-in action names from the bullet list in language.md section 6.3.
fn builtin_actions(language: &str) -> Vec<String> {
    let section = language.split("### 6.3 Actions").nth(1).expect("section 6.3");
    let section = section.split("\n### ").next().unwrap();
    section
        .lines()
        .filter_map(|l| l.strip_prefix("- `@"))
        .filter_map(|rest| rest.split('(').next())
        .filter(|n| *n != "Name")
        .map(str::to_string)
        .collect()
}

/// Reserved call forms (`Query`, `Mutation`, `Action`) from language.md section 1.3.
fn reserved_forms(language: &str) -> Vec<String> {
    let row = language.lines().find(|l| l.starts_with("| Reserved call forms |")).expect("reserved forms row");
    row.split('|')
        .nth(2)
        .unwrap_or("")
        .split(',')
        .map(|n| n.trim().trim_matches('`').to_string())
        .filter(|n| !n.is_empty())
        .collect()
}

fn previous_statuses(path: &std::path::Path) -> BTreeMap<String, J> {
    let mut out = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else { return out };
    let Ok(doc) = serde_json::from_str::<J>(&text) else { return out };
    for list in
        ["components", "library_functions", "library_actions", "builtin_functions", "builtin_actions", "reserved_forms"]
    {
        for e in doc[list].as_array().cloned().unwrap_or_default() {
            let name = e["name"].as_str().unwrap_or_default().to_string();
            out.insert(format!("{list}/{name}"), e.clone());
            for p in e["props"].as_array().cloned().unwrap_or_default() {
                out.insert(format!("{list}/{name}/{}", p["name"].as_str().unwrap_or_default()), p);
            }
        }
    }
    out
}

fn carry(prev: &BTreeMap<String, J>, key: &str, entry: &mut J) {
    if let Some(old) = prev.get(key) {
        for field in ["status", "tests", "native_widget", "notes"] {
            if let Some(v) = old.get(field) {
                entry[field] = v.clone();
            }
        }
    }
}

fn main() {
    let check = std::env::args().any(|a| a == "--check");
    let root = repo_root();
    let lib_path = root.join("specs/intelligent-ui/library.json");
    let lang_path = root.join("specs/openui-1.1/language.md");
    let out_path = root.join("artifacts/coverage.json");
    let lib_bytes = std::fs::read(&lib_path).expect("library.json");
    let lang = std::fs::read_to_string(&lang_path).expect("language.md");
    let upstream = std::fs::read_to_string(root.join("UPSTREAM.md")).unwrap_or_default();
    let commit = upstream
        .lines()
        .find_map(|l| l.strip_prefix("- Commit: `"))
        .map(|s| s.trim_end_matches('`').to_string())
        .unwrap_or_default();
    let spec: J = serde_json::from_slice(&lib_bytes).expect("library json");
    let prev = previous_statuses(&out_path);

    let components = spec["components"].as_object().expect("components");
    let defs = spec["schema"]["$defs"].as_object().expect("$defs");
    let root_name = spec["root"].as_str().unwrap_or_default();
    let mut group_of = BTreeMap::new();
    for g in spec["componentGroups"].as_array().cloned().unwrap_or_default() {
        for c in g["components"].as_array().cloned().unwrap_or_default() {
            group_of.insert(c.as_str().unwrap_or_default().to_string(), g["name"].clone());
        }
    }

    let mut comp_entries = Vec::new();
    let mut prop_count = 0;
    for (name, meta) in components {
        let schema = &defs[name];
        let signature = meta["signature"].as_str().unwrap_or_default();
        let required: Vec<&str> =
            schema["required"].as_array().map(|r| r.iter().filter_map(J::as_str).collect()).unwrap_or_default();
        let bind = bindable(signature);
        let mut props = Vec::new();
        for (i, (pname, pschema)) in schema["properties"].as_object().cloned().unwrap_or_default().iter().enumerate() {
            prop_count += 1;
            let targets = slot_targets(pschema, components);
            let mut entry = json!({
                "name": pname,
                "position": i,
                "type": type_of(pschema),
                "required": required.contains(&pname.as_str()),
                "default": pschema.get("default").cloned().unwrap_or(J::Null),
                "enum": pschema.get("enum").cloned().unwrap_or(J::Null),
                "bindable": bind.contains(pname),
                "slot": if targets.is_empty() { J::Null } else { json!(targets) },
                "action": type_of(pschema).contains("ActionExpression"),
                "status": "missing",
            });
            carry(&prev, &format!("components/{name}/{pname}"), &mut entry);
            props.push(entry);
        }
        let mut entry = json!({
            "name": name,
            "group": group_of.get(name).cloned().unwrap_or(J::Null),
            "root": name == root_name,
            "signature": signature,
            "description": meta["description"],
            "status": "missing",
            "native_widget": J::Null,
            "tests": [],
            "notes": "",
            "props": props,
        });
        carry(&prev, &format!("components/{name}"), &mut entry);
        comp_entries.push(entry);
    }

    let mut fn_entries = Vec::new();
    for (name, meta) in spec["functions"].as_object().cloned().unwrap_or_default() {
        let schema = &spec["schema"]["functions"][&name];
        let params: Vec<J> = schema["params"]["properties"]
            .as_object()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|(p, s)| json!({ "name": p, "type": type_of(s) }))
            .collect();
        let mut entry = json!({
            "name": name,
            "signature": meta["signature"],
            "params": params,
            "returns": type_of(&schema["returns"]),
            "status": "missing",
            "tests": [],
            "notes": "",
        });
        carry(&prev, &format!("library_functions/{name}"), &mut entry);
        fn_entries.push(entry);
    }

    let mut act_entries = Vec::new();
    for (name, meta) in spec["actions"].as_object().cloned().unwrap_or_default() {
        let mut entry =
            json!({ "name": name, "signature": meta["signature"], "status": "missing", "tests": [], "notes": "" });
        carry(&prev, &format!("library_actions/{name}"), &mut entry);
        act_entries.push(entry);
    }

    let mk = |list: &str, names: Vec<String>| -> Vec<J> {
        names
            .into_iter()
            .map(|n| {
                let mut e = json!({ "name": n, "status": "missing", "tests": [], "notes": "" });
                carry(&prev, &format!("{list}/{n}"), &mut e);
                e
            })
            .collect()
    };
    let bf = mk("builtin_functions", builtin_functions(&lang));
    let ba = mk("builtin_actions", builtin_actions(&lang));
    let rf = mk("reserved_forms", reserved_forms(&lang));

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for e in comp_entries.iter().chain(&fn_entries).chain(&act_entries).chain(&bf).chain(&ba).chain(&rf) {
        *counts.entry(e["status"].as_str().unwrap_or("missing").to_string()).or_default() += 1;
    }
    let named_types: Vec<&String> = defs.keys().filter(|k| !components.contains_key(*k)).collect();
    let doc = json!({
        "generated_by": "cargo run -p openui-gtk-tests --bin spec-inventory",
        "statuses": ["full", "partial", "missing"],
        "spec": {
            "upstream_commit": commit,
            "library": "specs/intelligent-ui/library.json",
            "library_sha256": sha256(&lib_bytes),
            "language": "specs/openui-1.1/language.md",
            "language_sha256": sha256(lang.as_bytes()),
            "root": root_name,
            "named_types": named_types,
        },
        "summary": {
            "components": comp_entries.len(),
            "component_props": prop_count,
            "library_functions": fn_entries.len(),
            "library_actions": act_entries.len(),
            "builtin_functions": bf.len(),
            "builtin_actions": ba.len(),
            "reserved_forms": rf.len(),
            "status_counts": counts,
        },
        "components": comp_entries,
        "library_functions": fn_entries,
        "library_actions": act_entries,
        "builtin_functions": bf,
        "builtin_actions": ba,
        "reserved_forms": rf,
    });
    let text = serde_json::to_string_pretty(&doc).unwrap() + "\n";
    if check {
        let old = std::fs::read_to_string(&out_path).unwrap_or_default();
        if old != text {
            eprintln!("artifacts/coverage.json is out of date; run without --check");
            std::process::exit(1);
        }
        println!("artifacts/coverage.json is up to date");
    } else {
        std::fs::create_dir_all(out_path.parent().unwrap()).unwrap();
        std::fs::write(&out_path, &text).unwrap();
    }
    println!("{}", serde_json::to_string_pretty(&doc["summary"]).unwrap());
}
