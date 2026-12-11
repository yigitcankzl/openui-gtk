//! Finding fixture cases and comparing results with `expected.json`, following the rules in
//! `tests/fixtures/upstream/1.0/README.md` ("Comparison").

use std::path::{Path, PathBuf};
use std::sync::Arc;

use openui_lang::Library;
use serde_json::{Value as J, json};

use crate::canonical;

/// The repository root (two levels above this crate). `OPENUI_REPO_ROOT` overrides it at run
/// time: several checkouts (git worktrees) sharing one `CARGO_TARGET_DIR` get the same artifact
/// hashes, so a binary may carry another checkout's compile-time path (`scripts/test-all.sh`
/// sets it).
pub fn repo_root() -> PathBuf {
    if let Some(root) = std::env::var_os("OPENUI_REPO_ROOT") {
        return PathBuf::from(root);
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

/// The pinned upstream 1.0 fixture folder.
pub fn upstream_dir() -> PathBuf {
    repo_root().join("tests/fixtures/upstream/1.0")
}

pub fn load_library(dir: &Path) -> Arc<Library> {
    let text = std::fs::read_to_string(dir.join("library.json")).expect("library.json");
    Arc::new(Library::from_text(&text).expect("library parses"))
}

/// Every case folder (`<area>/<NNN-name>`), sorted.
pub fn cases(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for area in std::fs::read_dir(dir).expect("fixture dir").flatten() {
        if !area.path().is_dir() {
            continue;
        }
        for case in std::fs::read_dir(area.path()).expect("area").flatten() {
            if case.path().is_dir() {
                out.push(case.path());
            }
        }
    }
    out.sort();
    out
}

pub fn read_json(p: &Path) -> J {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Statement names of a program text: each line starting with `name =` at column 0.
pub fn statement_names(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let name: String =
                line.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$').collect();
            if name.is_empty() || name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return None;
            }
            line[name.len()..].trim_start().starts_with('=').then_some(name)
        })
        .collect()
}

fn as_set(v: &J) -> Vec<String> {
    let mut s: Vec<String> = v.as_array().cloned().unwrap_or_default().iter().map(|x| x.to_string()).collect();
    s.sort();
    s.dedup();
    s
}

/// `errors` as a multiset: each expected entry consumes one actual entry that has every key
/// it lists (an entry without `statementId` matches any statement).
fn errors_match(expected: &[J], actual: &[J], keys: &[&str]) -> bool {
    if expected.len() != actual.len() {
        return false;
    }
    let mut used = vec![false; actual.len()];
    'outer: for e in expected {
        for (i, a) in actual.iter().enumerate() {
            if used[i] {
                continue;
            }
            let ok = keys.iter().all(|k| match e.get(*k) {
                None => true,
                Some(v) => a.get(*k) == Some(v),
            });
            if ok {
                used[i] = true;
                continue 'outer;
            }
        }
        return false;
    }
    true
}

/// Compares a canonical summary with `expected.json`; returns the differences.
pub fn compare(expected: &J, got: &J) -> Vec<String> {
    let mut diffs = Vec::new();
    if expected["root"] != got["root"] {
        diffs.push(format!("root: expected {}, got {}", expected["root"], got["root"]));
    }
    let exp_errors = expected["errors"].as_array().cloned().unwrap_or_default();
    let got_errors = got["errors"].as_array().cloned().unwrap_or_default();
    if !errors_match(&exp_errors, &got_errors, &["code", "statementId"]) {
        diffs.push(format!("errors: expected {}, got {}", json!(exp_errors), json!(got_errors)));
    }
    if let Some(objs) = expected.get("errorObjects").and_then(J::as_array)
        && !errors_match(objs, &got_errors, &["source", "code", "statementId", "component", "path"])
    {
        diffs.push(format!("errorObjects: expected {}, got {}", json!(objs), json!(got_errors)));
    }
    for key in ["unresolved", "orphans"] {
        if as_set(&expected[key]) != as_set(&got[key]) {
            diffs.push(format!("{key}: expected {}, got {}", expected[key], got[key]));
        }
    }
    if expected["incomplete"] != got["incomplete"] {
        diffs.push(format!("incomplete: expected {}, got {}", expected["incomplete"], got["incomplete"]));
    }
    if let Some(state) = expected.get("state")
        && state != &got["state"]
    {
        diffs.push(format!("state: expected {state}, got {}", got["state"]));
    }
    diffs
}

/// Outcome of one level-1 case.
pub struct CaseResult {
    pub name: String,
    pub kind: &'static str,
    pub diffs: Vec<String>,
}

/// Runs one level-1 case through the pinned runtime.
pub fn run_program_case(dir: &Path, lib: &Arc<Library>) -> CaseResult {
    let name = dir.strip_prefix(upstream_dir()).unwrap_or(dir).display().to_string();
    if dir.join("validation.json").exists() {
        return CaseResult { name, kind: "validation", diffs: run_validation(dir) };
    }
    let expected = read_json(&dir.join("expected.json"));
    let mut diffs = Vec::new();
    let kind;
    if dir.join("chunks.json").exists() {
        kind = "streaming";
        let chunks: Vec<String> = serde_json::from_value(read_json(&dir.join("chunks.json"))).expect("chunks");
        let mut stream = openui_lang::Stream::new();
        let mut parsed = None;
        for c in &chunks {
            parsed = Some(stream.push(c, false, lib));
        }
        let _ = parsed;
        let streamed = canonical::summary(stream.push("", true, lib), lib);
        diffs.extend(compare(&expected, &streamed).into_iter().map(|d| format!("streamed {d}")));
        let batch = canonical::summary(openui_lang::parse(&chunks.concat(), lib), lib);
        diffs.extend(compare(&expected, &batch).into_iter().map(|d| format!("batch {d}")));
    } else if dir.join("patch.oui").exists() {
        kind = "editing";
        let input = std::fs::read_to_string(dir.join("input.oui")).unwrap();
        let patch = std::fs::read_to_string(dir.join("patch.oui")).unwrap();
        let merged = openui_lang::merge::merge(&input, &patch);
        let got = canonical::summary(openui_lang::parse(&merged, lib), lib);
        diffs.extend(compare(&expected, &got));
        if let Some(want) = expected.get("statements") {
            let names = statement_names(&merged);
            if want != &json!(names) {
                diffs.push(format!("statements: expected {want}, got {}", json!(names)));
            }
        }
    } else {
        kind = "program";
        let input = std::fs::read_to_string(dir.join("input.oui")).unwrap();
        let got = canonical::summary(openui_lang::parse(&input, lib), lib);
        diffs.extend(compare(&expected, &got));
        if dir.file_name().unwrap().to_string_lossy().contains("-roundtrip-") {
            match got["serialized"].as_str() {
                Some(text) => {
                    let again = canonical::summary(openui_lang::parse(text, lib), lib);
                    if again["root"] != expected["root"] {
                        diffs.push(format!("roundtrip root: expected {}, got {}", expected["root"], again["root"]));
                    }
                }
                None => diffs.push("roundtrip: nothing rendered to serialize".into()),
            }
        }
    }
    CaseResult { name, kind, diffs }
}

fn run_validation(dir: &Path) -> Vec<String> {
    let doc = read_json(&dir.join("validation.json"));
    let mut diffs = Vec::new();
    for (i, c) in doc["cases"].as_array().expect("cases").iter().enumerate() {
        let rules = openui_lang::rules::parse(&openui_lang::Value::from_json(&c["rules"]));
        let value = openui_lang::Value::from_json(&c["value"]);
        let valid = openui_lang::rules::check(&value, &rules).is_none();
        if Some(valid) != c["valid"].as_bool() {
            diffs.push(format!(
                "case {i}: rules {} value {} expected valid={} got {valid}",
                c["rules"], c["value"], c["valid"]
            ));
        }
    }
    diffs
}
