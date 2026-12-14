//! Every-prefix differential test: the Rust runtime against the pinned upstream TypeScript
//! reference (`@openuidev/lang-core` at the commit in `UPSTREAM.md`) at **every character** of
//! every corpus program. No GTK.
//!
//! Corpus (`tests/fixtures/local/differential/upstream-prefixes.json`, written by
//! `scripts/diff-upstream.sh`): the upstream fixtures, the gallery examples, the local
//! streaming fixtures (with those three, the stream fuzz corpus) and every recording, authored
//! and live, in both libraries. For each program:
//! - stream: one `Stream` and one `Runtime` fed one code point at a time (`push(c, false)` +
//!   `set_program(parsed, true)`, as the SDK adapter does), a state after every code point,
//!   then `push("", true)` + `stream_ended()`;
//! - prefix: a fresh batch parse of every prefix (a reply cut off at that character).
//!
//! The reference stores two hashes per state of a normalized canonical summary (see the end of
//! `scripts/diff-upstream.cjs`): `t` (root, errors, unresolved, orphans, incomplete) and `s`
//! (state). This test computes the same text with the same normalization and compares. A state
//! differs semantically when a hash differs; the test fails on a difference that
//! `known-mismatches-prefixes.json` does not list. Results:
//! `artifacts/test-results/differential-prefixes.json`.

#[path = "common/reference_env.rs"]
mod reference_env;

use std::collections::BTreeMap;
use std::sync::Arc;

use openui_gtk_tests::canonical::{fixture_functions, runtime_summary, summary_with};
use openui_gtk_tests::fixtures;
use openui_lang::runtime::{Functions, Runtime};
use openui_lang::{Library, Stream};
use serde_json::{Value as J, json};
use sha2::{Digest, Sha256};

// ---- canonical text (mirrors `canon` in scripts/diff-upstream.cjs) ------------------------------

/// A number as JavaScript's `Number#toString` writes it (shortest round-trip digits; fixed
/// notation for decimal exponents -6..21, else `d.ddde+N`).
fn js_number(x: f64) -> String {
    if !x.is_finite() {
        return "null".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    let e = format!("{x:e}"); // shortest digits, e.g. "-1.2345e3"
    let (neg, e) = e.strip_prefix('-').map_or((false, e.as_str()), |r| (true, r));
    let (mant, exp) = e.split_once('e').unwrap();
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n = exp.parse::<i32>().unwrap() + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let sign = if n > 0 { '+' } else { '-' };
        if k == 1 {
            format!("{digits}e{sign}{}", (n - 1).abs())
        } else {
            format!("{}.{}e{sign}{}", &digits[..1], &digits[1..], (n - 1).abs())
        }
    };
    if neg { format!("-{body}") } else { body }
}

/// A string as `JSON.stringify` writes it.
fn js_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn canon_into(v: &J, out: &mut String) {
    match v {
        J::Null => out.push_str("null"),
        J::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        J::Number(n) => out.push_str(&js_number(n.as_f64().unwrap_or(f64::NAN))),
        J::String(s) => js_string(s, out),
        J::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon_into(x, out);
            }
            out.push(']');
        }
        J::Object(o) => {
            // JS sorts keys by UTF-16 code units; every key here is ASCII, where that equals
            // byte order.
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                js_string(k, out);
                out.push(':');
                canon_into(&o[k], out);
            }
            out.push('}');
        }
    }
}

fn canon(v: &J) -> String {
    let mut s = String::new();
    canon_into(v, &mut s);
    s
}

fn hash12(text: &str) -> String {
    let d = Sha256::digest(text.as_bytes());
    d[..6].iter().map(|b| format!("{b:02x}")).collect()
}

fn sorted_set(v: &J) -> J {
    let mut items: Vec<String> = v
        .as_array()
        .map(|a| a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), String::from)).collect())
        .unwrap_or_default();
    items.sort();
    items.dedup();
    json!(items)
}

/// The (tree, state) hash pair of a summary, normalized like the reference.
fn pair(sum: &J) -> (String, String) {
    let mut errors: Vec<String> = sum["errors"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| {
                    let mut o = serde_json::Map::new();
                    for k in ["source", "code", "statementId", "component", "path"] {
                        o.insert(k.into(), e.get(k).cloned().unwrap_or(J::Null));
                    }
                    if o["path"] == json!("") {
                        o.insert("path".into(), J::Null);
                    }
                    canon(&J::Object(o))
                })
                .collect()
        })
        .unwrap_or_default();
    errors.sort();
    let tree = canon(&json!({
        "root": sum["root"],
        "incomplete": sum["incomplete"],
        "unresolved": sorted_set(&sum["unresolved"]),
        "orphans": sorted_set(&sum["orphans"]),
    }));
    let tree = format!("{},\"errors\":[{}]}}", &tree[..tree.len() - 1], errors.join(","));
    let state = if sum["state"].is_null() { json!({}) } else { sum["state"].clone() };
    (hash12(&tree), hash12(&canon(&state)))
}

/// Expands "hash*count" runs.
fn unrle(runs: &J) -> Vec<String> {
    let mut out = Vec::new();
    for r in runs.as_array().expect("hash runs") {
        let r = r.as_str().unwrap();
        match r.split_once('*') {
            Some((h, n)) => out.extend(std::iter::repeat_n(h.to_string(), n.parse().unwrap())),
            None => out.push(r.to_string()),
        }
    }
    out
}

// ---- corpus freshness ----------------------------------------------------------------------------

/// The program text of a case as the repository has it now, for the groups the older
/// `differential` test does not own (fixtures and gallery are checked there and here alike).
fn current_program(root: &std::path::Path, id: &str) -> Option<String> {
    if let Some(f) = id.strip_prefix("local/") {
        return std::fs::read_to_string(root.join("tests/fixtures/local/streaming").join(f)).ok();
    }
    if id.starts_with("recordings/") {
        let r = fixtures::read_json(&root.join(id));
        return Some(r["chunks"].as_array()?.iter().filter_map(|c| c["text"].as_str()).collect());
    }
    None
}

// ---- the test ------------------------------------------------------------------------------------

struct Known {
    case: String,
    phase: String,
    field: String,
    reason: String,
    hits: usize,
}

#[derive(Default)]
struct Tally {
    programs: usize,
    code_points: usize,
    states: usize,
    equal: usize,
    differ: usize,
    differ_known: usize,
}

#[test]
fn every_prefix_matches_upstream_reference() {
    let root = fixtures::repo_root();
    let dir = root.join("tests/fixtures/local/differential");
    let reference = fixtures::read_json(&dir.join("upstream-prefixes.json"));
    let header = &reference["header"];
    let cases = reference["cases"].as_array().expect("cases");
    let known_doc = fixtures::read_json(&dir.join("known-mismatches-prefixes.json"));
    let mut known: Vec<Known> = known_doc["mismatches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| Known {
            case: m["case"].as_str().unwrap().into(),
            phase: m["phase"].as_str().unwrap().into(),
            field: m["field"].as_str().unwrap().into(),
            reason: m["reason"].as_str().unwrap().into(),
            hits: 0,
        })
        .collect();

    let fixture_lib = fixtures::load_library(&fixtures::upstream_dir());
    let load = |p: &str| Arc::new(Library::from_text(&std::fs::read_to_string(root.join(p)).unwrap()).expect(p));
    let iui_lib = load("specs/intelligent-ui/library.json");
    let default_lib = load("specs/openui-default/library.json");
    let clock = header["environment"]["clockMs"].as_i64().expect("clockMs");
    let random = header["environment"]["random"].as_f64().expect("random");
    assert_eq!(header["environment"]["timeZone"], "America/New_York");
    let iui_functions = reference_env::intelligent_ui_functions(clock, random);
    let no_functions: Functions =
        Arc::new(|name: &str, _: &openui_lang::Map| Err(format!("no implementation of @{name}")));

    let mut groups: BTreeMap<String, Tally> = BTreeMap::new();
    let mut differences: Vec<J> = Vec::new();
    let mut new_differences: Vec<String> = Vec::new();

    for case in cases {
        let id = case["id"].as_str().unwrap();
        let group = case["group"].as_str().unwrap().to_string();
        let program = case["program"].as_str().unwrap();
        if let Some(now) = current_program(&root, id) {
            assert_eq!(now, program, "{id}: program changed; regenerate with scripts/diff-upstream.sh");
        }
        let (lib, funcs) = match case["library"].as_str().unwrap() {
            "fixture" => (&fixture_lib, fixture_functions()),
            "intelligent-ui" => (&iui_lib, iui_functions.clone()),
            "openui-default" => (&default_lib, no_functions.clone()),
            other => panic!("unknown library {other}"),
        };
        let chars: Vec<(usize, char)> = program.char_indices().collect();
        assert_eq!(chars.len() as u64, case["codePoints"].as_u64().unwrap(), "{id}: code points");
        let (stream_t, stream_s) = (unrle(&case["streamT"]), unrle(&case["streamS"]));
        let (prefix_t, prefix_s) = (unrle(&case["prefixT"]), unrle(&case["prefixS"]));
        assert_eq!(stream_t.len(), chars.len(), "{id}: stream hashes");
        assert_eq!(prefix_t.len(), chars.len(), "{id}: prefix hashes");

        let tally = groups.entry(group).or_default();
        tally.programs += 1;
        tally.code_points += chars.len();
        let mut check = |phase: &str, at: Option<usize>, up: (&str, &str), rs: (String, String)| {
            tally.states += 1;
            let mut fields = Vec::new();
            if up.0 != rs.0 {
                fields.push("tree");
            }
            if up.1 != rs.1 {
                fields.push("state");
            }
            if fields.is_empty() {
                tally.equal += 1;
                return;
            }
            tally.differ += 1;
            let mut all_known = true;
            for f in &fields {
                let hit = known.iter_mut().find(|k| {
                    (k.case == id || k.case.strip_suffix('*').is_some_and(|p| id.starts_with(p)))
                        && (k.phase == phase || k.phase == "*")
                        && k.field == *f
                });
                match hit {
                    Some(k) => k.hits += 1,
                    None => {
                        all_known = false;
                        let cut = at.map(|i| chars.get(i).map_or(program.len(), |c| c.0 + c.1.len_utf8()));
                        new_differences.push(format!("{id} [{phase} at code point {at:?}, byte {cut:?}] {f}"));
                    }
                }
            }
            if all_known {
                tally.differ_known += 1;
            }
            if differences.len() < 200 {
                differences
                    .push(json!({ "case": id, "phase": phase, "codePoint": at, "fields": fields, "known": all_known }));
            }
        };

        // Stream, one code point at a time.
        let mut stream = Stream::new();
        let mut rt = Runtime::new(lib.clone());
        rt.set_functions(funcs.clone());
        for (i, &(at, c)) in chars.iter().enumerate() {
            let _ = rt.set_program(stream.push(&program[at..at + c.len_utf8()], false, lib), true);
            let got = pair(&runtime_summary(&rt, lib, funcs.clone()));
            check("stream", Some(i), (&stream_t[i], &stream_s[i]), got);
        }
        let _ = rt.set_program(stream.push("", true, lib), true);
        let _ = rt.stream_ended();
        let got = pair(&runtime_summary(&rt, lib, funcs.clone()));
        let end = case["end"].as_array().unwrap();
        check("end", None, (end[0].as_str().unwrap(), end[1].as_str().unwrap()), got);

        // A fresh batch parse of every prefix.
        for (i, &(at, c)) in chars.iter().enumerate() {
            let got = pair(&summary_with(openui_lang::parse(&program[..at + c.len_utf8()], lib), lib, funcs.clone()));
            check("prefix", Some(i), (&prefix_t[i], &prefix_s[i]), got);
        }
    }

    let stale: Vec<String> = known
        .iter()
        .filter(|k| k.hits == 0)
        .map(|k| format!("{} [{}] {}: {}", k.case, k.phase, k.field, k.reason))
        .collect();
    let sum = |f: fn(&Tally) -> usize| groups.values().map(f).sum::<usize>();
    let doc = json!({
        "suite": "differential-prefixes",
        "reference": "tests/fixtures/local/differential/upstream-prefixes.json",
        "knownMismatches": "tests/fixtures/local/differential/known-mismatches-prefixes.json",
        "upstream": header["upstream"],
        "environment": header["environment"],
        "runtime": "crates/openui-gtk-lang (openui-gtk-lang 0.2.0: openui-lang 0.1.1 + patches)",
        "totals": {
            "programs": sum(|t| t.programs),
            "codePoints": sum(|t| t.code_points),
            "states": sum(|t| t.states),
            "equal": sum(|t| t.equal),
            "differ": sum(|t| t.differ),
            "differKnown": sum(|t| t.differ_known),
            "newDifferences": new_differences.len(),
        },
        "groups": groups.iter().map(|(g, t)| (g.clone(), json!({
            "programs": t.programs, "codePoints": t.code_points, "states": t.states,
            "equal": t.equal, "differ": t.differ, "differKnown": t.differ_known,
        }))).collect::<serde_json::Map<_, _>>(),
        "staleKnownMismatches": stale,
        "differences": differences,
        "knownReasons": known.iter().map(|k| json!({ "case": k.case, "phase": k.phase, "field": k.field, "states": k.hits, "reason": k.reason })).collect::<Vec<_>>(),
    });
    let out = root.join("artifacts/test-results");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("differential-prefixes.json"), serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    if !stale.is_empty() {
        eprintln!("known differences that no longer occur (remove them):\n  {}", stale.join("\n  "));
    }
    assert!(
        new_differences.is_empty(),
        "{} states differ from upstream (artifacts/test-results/differential-prefixes.json):\n{}",
        new_differences.len(),
        new_differences.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn js_number_matches_number_to_string() {
    for (x, want) in [
        (1.0, "1"),
        (-2.5, "-2.5"),
        (0.1, "0.1"),
        (1e21, "1e+21"),
        (1e20, "100000000000000000000"),
        (1.5e-7, "1.5e-7"),
        (0.000001, "0.000001"),
        (123456.789, "123456.789"),
        (-0.0, "0"),
        (2f64.powi(60), "1152921504606847000"),
    ] {
        assert_eq!(js_number(x), want, "{x}");
    }
}
