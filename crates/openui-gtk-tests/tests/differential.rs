//! Differential test: the vendored Rust runtime against the pinned upstream TypeScript reference
//! (`@openuidev/lang-core` at the commit in `UPSTREAM.md`). No GTK.
//!
//! `tests/fixtures/local/differential/upstream-canonical.json` holds the upstream canonical
//! summaries (fixture README, "How the tree is summarized") of every corpus program, written by
//! `scripts/diff-upstream.sh`: a batch parse, and the streaming parser after every chunk of
//! several split patterns and after the end of the stream. This test recomputes every entry with
//! `openui_lang` (batch: `parse` + `Runtime::set_program(parsed, false)`; streaming: one
//! `Stream` and one `Runtime`, `push(chunk, false)` + `set_program(parsed, true)` per chunk, then
//! `push("", true)` + `set_program(parsed, true)` + `stream_ended()`, as the SDK adapter does)
//! and compares them with the README comparison rules.
//!
//! Every difference is classified:
//! - exact: byte-identical canonical JSON;
//! - normalization: equal once the representation rules in [`Rule`] are applied (each is listed
//!   with the reason it is representation only);
//! - semantic mismatch: anything else. The test fails on a semantic mismatch that is not in
//!   `tests/fixtures/local/differential/known-mismatches.json` (one-line reason each).
//!
//! Results: `artifacts/test-results/differential-upstream.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use openui_gtk::functions::{self, FunctionEnv};
use openui_gtk_tests::canonical::{fixture_functions, runtime_summary, summary_with};
use openui_gtk_tests::fixtures;
use openui_lang::runtime::{Functions, Runtime};
use openui_lang::{Library, Stream, Value};
use serde_json::{Value as J, json};

// ---- normalization rules -------------------------------------------------------------------

/// The representation-only rules. A state whose only differences are covered by these counts
/// as "normalization", never as a semantic mismatch.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Rule {
    /// Two JSON numbers with the same f64 value but different text (`1` vs `1.0`, `0` vs `-0.0`
    /// after JS `JSON.stringify` turned -0 into 0, `1e21` vs `1000000000000000000000.0`). Both
    /// runtimes hold IEEE doubles; only the JSON writer differs.
    NumberRepr,
    /// Objects with the same keys and values in another key order. JSON objects are unordered,
    /// and upstream's own runner compares with `isDeepStrictEqual`, which ignores key order.
    KeyOrder,
    /// `errors` equal as a multiset but listed in another order (README: "errors is compared as
    /// a multiset").
    ErrorOrder,
    /// `unresolved` / `orphans` equal as sets but in another order or with repeats (README:
    /// "compared as sets").
    SetOrder,
    /// An error field absent on one side and null on the other. Upstream's runner reads
    /// `a[k] ?? null`, so both mean "not set".
    ErrorAbsentVsNull,
    /// An error `path` that is the empty string on one side and absent on the other. Upstream's
    /// runner writes parser errors with `path: e.path || undefined`, so "" means "no path".
    ErrorEmptyPath,
}

impl Rule {
    fn name(self) -> &'static str {
        match self {
            Rule::NumberRepr => "number-repr",
            Rule::KeyOrder => "key-order",
            Rule::ErrorOrder => "error-order",
            Rule::SetOrder => "set-order",
            Rule::ErrorAbsentVsNull => "error-absent-vs-null",
            Rule::ErrorEmptyPath => "error-empty-path",
        }
    }
}

type Rules = BTreeSet<Rule>;

/// Equality under the normalization rules; records each rule it needed in `rules` (only when
/// the whole comparison succeeds).
fn eq(a: &J, b: &J, rules: &mut Rules) -> bool {
    let mut local = Rules::new();
    let ok = eq_inner(a, b, &mut local);
    if ok {
        rules.extend(local);
    }
    ok
}

fn eq_inner(a: &J, b: &J, rules: &mut Rules) -> bool {
    match (a, b) {
        (J::Number(x), J::Number(y)) => {
            if x.to_string() == y.to_string() {
                return true;
            }
            // Rule::NumberRepr
            let same = x.as_f64() == y.as_f64();
            if same {
                rules.insert(Rule::NumberRepr);
            }
            same
        }
        (J::Array(x), J::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| eq_inner(p, q, rules)),
        (J::Object(x), J::Object(y)) => {
            if x.len() != y.len() || !x.keys().all(|k| y.contains_key(k)) {
                return false;
            }
            if !x.keys().eq(y.keys()) {
                // Rule::KeyOrder
                rules.insert(Rule::KeyOrder);
            }
            x.iter().all(|(k, v)| eq_inner(v, &y[k], rules))
        }
        _ => a == b,
    }
}

/// An error object in its normalized form: null fields and an empty `path` are dropped.
fn normalize_error(e: &J, rules: &mut Rules) -> J {
    let mut out = serde_json::Map::new();
    for (k, v) in e.as_object().into_iter().flatten() {
        if v.is_null() {
            // Rule::ErrorAbsentVsNull
            rules.insert(Rule::ErrorAbsentVsNull);
            continue;
        }
        if k == "path" && v.as_str() == Some("") {
            // Rule::ErrorEmptyPath
            rules.insert(Rule::ErrorEmptyPath);
            continue;
        }
        out.insert(k.clone(), v.clone());
    }
    J::Object(out)
}

/// Multiset match of two error lists; returns the entries left over on each side.
fn match_errors(up: &[J], rs: &[J], rules: &mut Rules) -> (Vec<J>, Vec<J>) {
    let mut used = vec![false; rs.len()];
    let mut only_up = Vec::new();
    let mut in_order = up.len() == rs.len();
    for (i, e) in up.iter().enumerate() {
        let hit = (0..rs.len()).find(|&j| !used[j] && eq(e, &rs[j], rules));
        match hit {
            Some(j) => {
                used[j] = true;
                in_order &= i == j;
            }
            None => only_up.push(e.clone()),
        }
    }
    let only_rs: Vec<J> = rs.iter().zip(&used).filter(|(_, u)| !**u).map(|(e, _)| e.clone()).collect();
    if only_up.is_empty() && only_rs.is_empty() && !in_order {
        // Rule::ErrorOrder
        rules.insert(Rule::ErrorOrder);
    }
    (only_up, only_rs)
}

/// The first place two values differ (under the normalization rules).
fn first_diff(a: &J, b: &J, path: String) -> Option<(String, J, J)> {
    if eq(a, b, &mut Rules::new()) {
        return None;
    }
    match (a, b) {
        (J::Array(x), J::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().find_map(|(i, (p, q))| first_diff(p, q, format!("{path}[{i}]")))
        }
        (J::Object(x), J::Object(y)) => {
            let keys: BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            keys.into_iter().find_map(|k| {
                let p = x.get(k).cloned().unwrap_or(J::String("<absent>".into()));
                let q = y.get(k).cloned().unwrap_or(J::String("<absent>".into()));
                first_diff(&p, &q, format!("{path}.{k}"))
            })
        }
        _ => Some((path, a.clone(), b.clone())),
    }
}

/// One field that differs semantically.
struct FieldDiff {
    field: &'static str,
    path: String,
    upstream: J,
    rust: J,
}

/// Compares two canonical summaries. Returns (exact, rules needed, semantic differences).
fn compare(up: &J, rs: &J) -> (bool, Rules, Vec<FieldDiff>) {
    const FIELDS: [&str; 6] = ["root", "errors", "unresolved", "orphans", "incomplete", "state"];
    // Exact means the same JSON text: same numbers as written, same key order, same order.
    let text = |v: &J| serde_json::to_string(v).expect("JSON");
    let exact = FIELDS.iter().all(|f| text(&up[*f]) == text(&rs[*f]));
    let mut rules = Rules::new();
    let mut diffs = Vec::new();
    if exact {
        return (true, rules, diffs);
    }
    for field in ["root", "incomplete", "state"] {
        if let Some((path, u, r)) = first_diff(&up[field], &rs[field], field.to_string()) {
            diffs.push(FieldDiff { field, path, upstream: u, rust: r });
        } else {
            eq(&up[field], &rs[field], &mut rules);
        }
    }
    let norm = |v: &J, rules: &mut Rules| -> Vec<J> {
        v.as_array().into_iter().flatten().map(|e| normalize_error(e, rules)).collect()
    };
    let (ue, re) = (norm(&up["errors"], &mut rules), norm(&rs["errors"], &mut rules));
    let (only_up, only_rs) = match_errors(&ue, &re, &mut rules);
    if !only_up.is_empty() || !only_rs.is_empty() {
        diffs.push(FieldDiff {
            field: "errors",
            path: "errors".into(),
            upstream: json!(only_up),
            rust: json!(only_rs),
        });
    }
    for field in ["unresolved", "orphans"] {
        let set = |v: &J| -> BTreeSet<String> {
            v.as_array().into_iter().flatten().map(|x| x.as_str().unwrap_or_default().to_string()).collect()
        };
        let (u, r) = (set(&up[field]), set(&rs[field]));
        if u != r {
            let only_u: Vec<&String> = u.difference(&r).collect();
            let only_r: Vec<&String> = r.difference(&u).collect();
            diffs.push(FieldDiff { field, path: field.into(), upstream: json!(only_u), rust: json!(only_r) });
        } else if up[field] != rs[field] {
            // Rule::SetOrder
            rules.insert(Rule::SetOrder);
        }
    }
    (false, rules, diffs)
}

// ---- known mismatches ------------------------------------------------------------------------

/// An allowlist entry: `case` (exact id, or a prefix ending in `*`), `split` (`batch`, a split
/// pattern name, or `*`), `phase` (`intermediate`, `end`, `batch` or `*`), `field`, and a
/// one-line `reason`.
struct Known {
    case: String,
    split: String,
    phase: String,
    field: String,
    reason: String,
    hits: usize,
}

fn glob(pattern: &str, s: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => s.starts_with(prefix),
        None => pattern == s,
    }
}

impl Known {
    fn covers(&self, case: &str, split: &str, phase: &str, field: &str) -> bool {
        glob(&self.case, case) && glob(&self.split, split) && glob(&self.phase, phase) && self.field == field
    }
}

fn load_known(path: &Path) -> Vec<Known> {
    let doc = fixtures::read_json(path);
    doc["mismatches"]
        .as_array()
        .expect("known-mismatches.json: `mismatches` array")
        .iter()
        .map(|m| {
            let s = |k: &str| m[k].as_str().unwrap_or_else(|| panic!("known mismatch without `{k}`: {m}")).to_string();
            Known {
                case: s("case"),
                split: s("split"),
                phase: s("phase"),
                field: s("field"),
                reason: s("reason"),
                hits: 0,
            }
        })
        .collect()
}

// ---- libraries ---------------------------------------------------------------------------------

const DAY_MS: i64 = 86_400_000;

/// Days since the epoch of a civil date.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// America/New_York (the reference's `TZ`), US rules from 2007, standard time before, local mean
/// time before 1883. Same as `crates/openui-gtk/tests/functions_golden.rs`.
fn new_york_offset(ms: i64) -> i64 {
    if ms < -2_717_650_800_000 {
        return -17_762;
    }
    let year = {
        let z = ms.div_euclid(DAY_MS) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        yoe + era * 400 + i64::from(mp >= 10)
    };
    if year < 2007 {
        return -5 * 3600;
    }
    let nth_sunday = |month: i64, n: i64| -> i64 {
        let first = days(year, month, 1);
        let wd = (first + 4).rem_euclid(7);
        first + (7 - wd) % 7 + (n - 1) * 7
    };
    let start = nth_sunday(3, 2) * DAY_MS + 7 * 3_600_000;
    let end = nth_sunday(11, 1) * DAY_MS + 6 * 3_600_000;
    if (start..end).contains(&ms) { -4 * 3600 } else { -5 * 3600 }
}

/// The Intelligent UI functions with the reference's fixed clock, zone and random source.
fn intelligent_ui_functions(clock_ms: i64, random: f64) -> Functions {
    let env =
        FunctionEnv::system().with_fixed_clock(clock_ms).with_utc_offset(new_york_offset).with_random(move || random);
    Arc::new(move |name: &str, args: &openui_lang::Map| {
        let json: serde_json::Map<String, J> =
            args.iter().map(|(k, v)| (k.clone(), functions::value_to_json(v))).collect();
        match functions::call(&env, name, &json) {
            Some(r) => r.map(|v| Value::from_json(&v)),
            None => Err(format!("no implementation of @{name}")),
        }
    })
}

// ---- corpus freshness ----------------------------------------------------------------------------

/// The program text of a case as the repository has it now (None: the case no longer exists).
/// Editing cases return the Rust merge, compared separately with upstream's merge.
fn current_program(root: &Path, id: &str) -> Option<String> {
    if let Some(case) = id.strip_prefix("fixtures/") {
        let dir = root.join("tests/fixtures/upstream/1.0").join(case);
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok();
        if let Some(chunks) = read("chunks.json") {
            let chunks: Vec<String> = serde_json::from_str(&chunks).ok()?;
            return Some(chunks.concat());
        }
        if let Some(patch) = read("patch.oui") {
            return Some(openui_lang::merge::merge(&read("input.oui")?, &patch));
        }
        return read("input.oui");
    }
    // gallery/<Component>/<index>-<kind>; split like gallery::parse_examples.
    let mut parts = id.strip_prefix("gallery/")?.splitn(2, '/');
    let (component, rest) = (parts.next()?, parts.next()?);
    let index: usize = rest.split('-').next()?.parse().ok()?;
    let text = std::fs::read_to_string(root.join(format!("crates/openui-gtk-demo/gallery/{component}.oui"))).ok()?;
    let mut examples: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.starts_with("--- ") {
            examples.push(String::new());
        } else if let Some(ex) = examples.last_mut() {
            ex.push_str(line);
            ex.push('\n');
        }
    }
    examples.into_iter().nth(index)
}

// ---- the test ------------------------------------------------------------------------------------

#[derive(Default)]
struct Tally {
    states: usize,
    exact: usize,
    normalization: usize,
    semantic: usize,
    semantic_known: usize,
}

impl Tally {
    fn json(&self) -> J {
        json!({
            "states": self.states,
            "exact": self.exact,
            "normalizationOnly": self.normalization,
            "semanticMismatch": self.semantic,
            "semanticMismatchKnown": self.semantic_known,
        })
    }
}

#[test]
fn rust_runtime_matches_upstream_reference() {
    let root = fixtures::repo_root();
    let dir = root.join("tests/fixtures/local/differential");
    let reference = fixtures::read_json(&dir.join("upstream-canonical.json"));
    let mut known = load_known(&dir.join("known-mismatches.json"));
    let header = &reference["header"];
    let summaries = reference["summaries"].as_array().expect("summaries");
    let cases = reference["cases"].as_array().expect("cases");
    assert!(cases.len() > 100, "reference looks truncated: {} cases", cases.len());

    let fixture_lib = fixtures::load_library(&fixtures::upstream_dir());
    let iui_text = std::fs::read_to_string(root.join("specs/intelligent-ui/library.json")).unwrap();
    let iui_lib = Arc::new(Library::from_text(&iui_text).expect("Intelligent UI spec"));
    let clock = header["environment"]["clockMs"].as_i64().expect("clockMs");
    let random = header["environment"]["random"].as_f64().expect("random");
    assert_eq!(header["environment"]["timeZone"], "America/New_York", "the Rust zone below is New York");
    let iui_functions = intelligent_ui_functions(clock, random);

    // (group, phase) -> tally; phase is batch, intermediate or end.
    let mut tallies: BTreeMap<(String, &'static str), Tally> = BTreeMap::new();
    // rule -> (states it was needed for, the cases those states belong to)
    let mut rule_counts: BTreeMap<&'static str, (usize, BTreeSet<String>)> = BTreeMap::new();
    let mut programs: BTreeMap<String, usize> = BTreeMap::new();
    let mut mismatches: Vec<J> = Vec::new();
    let mut stale: Vec<String> = Vec::new();
    let mut new_mismatches: Vec<String> = Vec::new();

    for case in cases {
        let id = case["id"].as_str().unwrap();
        let group = case["group"].as_str().unwrap().to_string();
        let program = case["program"].as_str().unwrap();
        *programs.entry(group.clone()).or_default() += 1;
        let (lib, funcs) = match case["library"].as_str().unwrap() {
            "fixture" => (&fixture_lib, fixture_functions()),
            "intelligent-ui" => (&iui_lib, iui_functions.clone()),
            other => panic!("unknown library {other}"),
        };

        // The corpus must be the one the reference was generated from. Editing cases hold
        // upstream's mergeStatements result; openui_lang::merge::merge is compared with it.
        match current_program(&root, id) {
            Some(now) if case["merged"].as_bool() == Some(true) => {
                if now != program {
                    let reason = known.iter_mut().find(|k| k.covers(id, "merge", "batch", "merge")).map(|k| {
                        k.hits += 1;
                        k.reason.clone()
                    });
                    if reason.is_none() {
                        new_mismatches.push(format!("{id} [merge]: upstream {program:?} rust {now:?}"));
                    }
                    mismatches.push(json!({
                        "case": id, "split": "merge", "phase": "batch", "field": "merge", "path": "merge",
                        "upstream": program, "rust": now, "known": reason,
                    }));
                }
            }
            Some(now) => assert_eq!(now, program, "{id}: program changed; regenerate with scripts/diff-upstream.sh"),
            None => panic!("{id}: case is gone; regenerate with scripts/diff-upstream.sh"),
        }

        let mut record = |split: &str, phase: &'static str, step: Option<usize>, cut: Option<usize>, up: &J, rs: &J| {
            let tally = tallies.entry((group.clone(), phase)).or_default();
            tally.states += 1;
            let (exact, rules, diffs) = compare(up, rs);
            if exact {
                tally.exact += 1;
            } else if diffs.is_empty() {
                tally.normalization += 1;
            }
            if diffs.is_empty() {
                for r in rules {
                    let entry = rule_counts.entry(r.name()).or_default();
                    entry.0 += 1;
                    entry.1.insert(format!("{id} [{split} {phase}]"));
                }
                return;
            }
            tally.semantic += 1;
            let mut all_known = true;
            for d in diffs {
                let hit = known.iter_mut().find(|k| k.covers(id, split, phase, d.field));
                let reason = hit.map(|k| {
                    k.hits += 1;
                    k.reason.clone()
                });
                if reason.is_none() {
                    all_known = false;
                    new_mismatches.push(format!(
                        "{id} [{split} {phase} step {step:?}] {}: upstream {} rust {}",
                        d.path, d.upstream, d.rust
                    ));
                }
                mismatches.push(json!({
                    "case": id, "split": split, "phase": phase, "step": step, "cutByte": cut,
                    "field": d.field, "path": d.path, "upstream": d.upstream, "rust": d.rust, "known": reason,
                }));
            }
            if all_known {
                tally.semantic_known += 1;
            }
        };

        let batch = summary_with(openui_lang::parse(program, lib), lib, funcs.clone());
        record("batch", "batch", None, None, &summaries[case["batch"].as_u64().unwrap() as usize], &batch);

        for split in case["splits"].as_array().unwrap() {
            let name = split["name"].as_str().unwrap();
            let cuts: Vec<usize> =
                split["cuts"].as_array().unwrap().iter().map(|c| c.as_u64().unwrap() as usize).collect();
            let steps = split["steps"].as_array().unwrap();
            assert_eq!(cuts.len(), steps.len(), "{id} {name}");
            assert_eq!(cuts.last().copied(), Some(program.len()), "{id} {name}: cuts must end at the text length");
            let mut stream = Stream::new();
            let mut rt = Runtime::new(lib.clone());
            rt.set_functions(funcs.clone());
            let mut prev = 0;
            for (i, (&cut, step)) in cuts.iter().zip(steps).enumerate() {
                let chunk =
                    program.get(prev..cut).unwrap_or_else(|| panic!("{id} {name}: cut {cut} not on a char boundary"));
                prev = cut;
                let _ = rt.set_program(stream.push(chunk, false, lib), true);
                let got = runtime_summary(&rt, lib, funcs.clone());
                record(name, "intermediate", Some(i), Some(cut), &summaries[step.as_u64().unwrap() as usize], &got);
            }
            let _ = rt.set_program(stream.push("", true, lib), true);
            let _ = rt.stream_ended();
            let got = runtime_summary(&rt, lib, funcs.clone());
            record(name, "end", None, None, &summaries[split["end"].as_u64().unwrap() as usize], &got);
        }
    }

    for k in &known {
        if k.hits == 0 {
            stale.push(format!("{} [{} {}] {}: {}", k.case, k.split, k.phase, k.field, k.reason));
        }
    }

    let mut groups = serde_json::Map::new();
    for ((group, phase), t) in &tallies {
        let g = groups.entry(group.clone()).or_insert_with(|| json!({ "programs": programs[group] }));
        g[*phase] = t.json();
    }
    let total = |f: fn(&Tally) -> usize| tallies.values().map(f).sum::<usize>();
    let doc = json!({
        "suite": "differential-upstream",
        "reference": "tests/fixtures/local/differential/upstream-canonical.json",
        "knownMismatches": "tests/fixtures/local/differential/known-mismatches.json",
        "upstream": header["upstream"],
        "environment": header["environment"],
        "runtime": "vendor/openui-lang (openui-lang 0.1.1 + openui-gtk patch)",
        "totals": {
            "programs": cases.len(),
            "states": total(|t| t.states),
            "exact": total(|t| t.exact),
            "normalizationOnly": total(|t| t.normalization),
            "semanticMismatch": total(|t| t.semantic),
            "semanticMismatchKnown": total(|t| t.semantic_known),
            "newSemanticMismatches": new_mismatches.len(),
        },
        "groups": groups,
        "normalizationRules": rule_counts
            .iter()
            .map(|(rule, (n, where_))| (rule.to_string(), json!({ "states": n, "where": where_ })))
            .collect::<serde_json::Map<_, _>>(),
        "staleKnownMismatches": stale,
        "semanticMismatches": mismatches,
    });
    let out = root.join("artifacts/test-results");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("differential-upstream.json"), serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();

    if !stale.is_empty() {
        eprintln!("known mismatches that no longer occur (remove them):\n  {}", stale.join("\n  "));
    }
    assert!(
        new_mismatches.is_empty(),
        "{} new semantic mismatches (see artifacts/test-results/differential-upstream.json):\n{}",
        new_mismatches.len(),
        new_mismatches.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// Negative controls: the comparison must flag a changed value, a missing error and a different
/// set, and must not flag pure representation differences.
#[test]
fn comparison_classifies_differences() {
    let up = json!({"root": {"type": "T", "props": {"a": 1, "b": [1, 2]}}, "errors": [{"source": "parser", "code": "x"}, {"source": "runtime", "code": "y", "path": ""}],
        "unresolved": ["a", "b"], "orphans": [], "incomplete": false, "state": {"$n": 1}});
    let same = up.clone();
    assert!(compare(&up, &same).0);

    let repr = json!({"root": {"type": "T", "props": {"b": [1.0, 2.0], "a": 1.0}}, "errors": [{"source": "runtime", "code": "y"}, {"source": "parser", "code": "x", "statementId": null}],
        "unresolved": ["b", "a"], "orphans": [], "incomplete": false, "state": {"$n": 1.0}});
    let (exact, rules, diffs) = compare(&up, &repr);
    assert!(!exact && diffs.is_empty());
    assert_eq!(
        rules,
        [
            Rule::NumberRepr,
            Rule::KeyOrder,
            Rule::ErrorOrder,
            Rule::SetOrder,
            Rule::ErrorAbsentVsNull,
            Rule::ErrorEmptyPath
        ]
        .into()
    );

    let mut wrong = up.clone();
    wrong["root"]["props"]["b"][1] = json!(3);
    let diffs = compare(&up, &wrong).2;
    assert_eq!(diffs.len(), 1);
    assert_eq!(diffs[0].path, "root.props.b[1]");

    let mut missing = up.clone();
    missing["errors"].as_array_mut().unwrap().pop();
    assert_eq!(compare(&up, &missing).2[0].field, "errors");

    let mut set = up.clone();
    set["unresolved"] = json!(["a"]);
    assert_eq!(compare(&up, &set).2[0].field, "unresolved");

    let mut incomplete = up.clone();
    incomplete["incomplete"] = json!(true);
    assert_eq!(compare(&up, &incomplete).2[0].field, "incomplete");
}
