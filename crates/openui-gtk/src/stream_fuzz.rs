//! Seeded stream fuzz over the real fixture corpus, through the SDK's own pipeline without
//! GTK: `Adapter::push`/`sync`/`finish` (lazy parse, as the session drives it) and
//! `session::render_tree_for` (annotation and key dedupe), i.e. exactly the tree the
//! reconciler would get. GTK widgets are covered by the separate `gtk_stream` suite.
//!
//! Corpus: the 59 upstream L1 cases (their library and `@Upper`), the 71 gallery examples
//! and the local streaming fixtures (Intelligent UI library), plus saved regressions.
//!
//! Per run (one program, one seed) a strategy is drawn: per-character chunks, random
//! character chunks, random *byte* chunks through [`Utf8Decoder`] (multibyte splits), line
//! chunks, a truncated stream (malformed EOF), a cancellation, or an edit merge after the
//! stream. Renders ("frames") happen at random points. Checks:
//! - intermediate: at every render the tree equals the tree of the same prefix pushed in one
//!   chunk (split independence), keys are unique, and no panic;
//! - final: after `finish` the tree equals a batch `set_program` of the same text, and the
//!   state equals the batch state after normalization (see `normalize_state`);
//! - cancellation: the tree when cancelled equals the one-chunk prefix; reset + the full
//!   program equals batch;
//! - edit merge: `apply_patch` after the stream equals a batch of the merged text.
//!
//! `OPENUI_FUZZ_SEEDS` sets seeds per program (default 12, fast); `scripts/fuzz.sh` runs the
//! full count (≥ 10,000 runs) and writes `artifacts/test-results/stream-fuzz.json` through
//! `OPENUI_FUZZ_REPORT`. A failing run prints its seed and input; save it in
//! `tests/fixtures/local/streaming/regressions.json` (replayed on every run).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{Value as J, json};

use crate::decoder::Utf8Decoder;
use crate::library::Library;
use crate::node::RenderNode;
use crate::runtime_adapter::Adapter;
use crate::session::render_tree_for;

const STRATEGIES: [&str; 8] =
    ["chars", "random-chars", "random-bytes", "lines", "truncated", "cancel", "edit-merge", "random-bytes-1-3"];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Program {
    id: String,
    source: String,
    lib: Library,
}

fn fixture_library() -> Library {
    let text = std::fs::read_to_string(repo().join("tests/fixtures/upstream/1.0/library.json")).expect("library");
    Library::from_json_str(&text).expect("fixture library").with_function("Upper", |args| {
        Ok(match args.values().next() {
            Some(J::String(s)) => J::String(s.to_uppercase()),
            Some(J::Null) | None => J::Null,
            Some(other) => J::String(other.to_string().to_uppercase()),
        })
    })
}

fn corpus() -> Vec<Program> {
    let mut out = Vec::new();
    let fixtures = repo().join("tests/fixtures/upstream/1.0");
    let flib = fixture_library();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for area in std::fs::read_dir(&fixtures).expect("fixtures").flatten() {
        if area.path().is_dir() {
            for case in std::fs::read_dir(area.path()).expect("area").flatten() {
                if case.path().is_dir() {
                    dirs.push(case.path());
                }
            }
        }
    }
    dirs.sort();
    for d in dirs {
        let source = if let Ok(text) = std::fs::read_to_string(d.join("input.oui")) {
            text
        } else if let Ok(text) = std::fs::read_to_string(d.join("chunks.json")) {
            let chunks: Vec<String> = serde_json::from_str(&text).expect("chunks.json");
            chunks.concat()
        } else {
            continue;
        };
        let id = d.strip_prefix(&fixtures).unwrap().display().to_string();
        out.push(Program { id: format!("upstream/{id}"), source, lib: flib.clone() });
    }
    let ilib = Library::intelligent_ui();
    let gallery = repo().join("crates/openui-gtk-demo/gallery");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&gallery).expect("gallery").flatten().map(|e| e.path()).collect();
    files.sort();
    for f in files {
        let text = std::fs::read_to_string(&f).expect("gallery file");
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let mut n = 0;
        let mut cur: Option<String> = None;
        let flush = |cur: &mut Option<String>, n: &mut usize, out: &mut Vec<Program>| {
            if let Some(src) = cur.take() {
                out.push(Program { id: format!("gallery/{name}#{n}"), source: src, lib: ilib.clone() });
                *n += 1;
            }
        };
        for line in text.lines() {
            if line.starts_with("--- ") {
                flush(&mut cur, &mut n, &mut out);
                cur = Some(String::new());
            } else if let Some(c) = cur.as_mut() {
                c.push_str(line);
                c.push('\n');
            }
        }
        flush(&mut cur, &mut n, &mut out);
    }
    let local = repo().join("tests/fixtures/local/streaming");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&local)
        .expect("local streaming fixtures")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "oui"))
        .collect();
    files.sort();
    for f in files {
        let source = std::fs::read_to_string(&f).expect("fixture");
        out.push(Program {
            id: format!("local/{}", f.file_name().unwrap().to_string_lossy()),
            source,
            lib: ilib.clone(),
        });
    }
    out
}

/// SplitMix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

fn seed_for(id: &str, k: u64) -> u64 {
    // FNV-1a of the program id, mixed with the run index: stable across runs and platforms.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h ^ k.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// Byte offsets (on char boundaries) cutting `text` into chunks of 1..=max chars.
fn char_cuts(text: &str, rng: &mut Rng, max: usize) -> Vec<usize> {
    let idx: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    let mut cuts = Vec::new();
    let mut at = 0;
    while at + 1 < idx.len() {
        at = (at + 1 + rng.below(max)).min(idx.len() - 1);
        cuts.push(idx[at]);
    }
    cuts
}

fn byte_chunks<'a>(bytes: &'a [u8], rng: &mut Rng, max: usize) -> Vec<&'a [u8]> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let n = (1 + rng.below(max)).min(bytes.len() - at);
        out.push(&bytes[at..at + n]);
        at += n;
    }
    out
}

/// What one render shows: the tree and the state.
#[derive(Debug)]
struct Shot {
    tree: Option<RenderNode>,
    state: serde_json::Map<String, J>,
    codes: Vec<String>,
}

fn shoot(a: &Adapter) -> Shot {
    let (tree, diags) = render_tree_for(a, &HashMap::new());
    let mut codes: Vec<String> = diags.into_iter().map(|d| d.code).collect();
    codes.sort();
    Shot { tree, state: a.state_snapshot(), codes }
}

fn one_chunk(lib: &Library, prefix: &str) -> Shot {
    let mut a = Adapter::new(lib.clone());
    a.push(prefix);
    a.sync();
    shoot(&a)
}

fn batch(lib: &Library, text: &str) -> Shot {
    let mut a = Adapter::new(lib.clone());
    a.set_program(text);
    shoot(&a)
}

fn keys_unique(tree: &Option<RenderNode>) -> bool {
    fn walk(n: &RenderNode, seen: &mut HashSet<String>) -> bool {
        seen.insert(n.key.as_str().to_string()) && n.children().iter().all(|c| walk(c.node, seen))
    }
    tree.as_ref().is_none_or(|t| walk(t, &mut HashSet::new()))
}

/// The state store keeps every `$name` ever declared (upstream `store.ts` does the same:
/// "keys are never deleted: declarations can briefly disappear while streaming"), so a
/// streamed run can hold a key the batch run never saw (`$items = Query` read as a state
/// declaration for one chunk). Normalization: drop keys the batch state does not have when
/// their streamed value is null. Returns the normalized state and how many keys it dropped.
fn normalize_state(streamed: &serde_json::Map<String, J>, batch: &serde_json::Map<String, J>) -> (J, usize) {
    let mut out = serde_json::Map::new();
    let mut dropped = 0;
    for (k, v) in streamed {
        if !batch.contains_key(k) && v.is_null() {
            dropped += 1;
            continue;
        }
        out.insert(k.clone(), v.clone());
    }
    (J::Object(out), dropped)
}

#[derive(Default)]
struct Tally {
    runs: usize,
    by_strategy: HashMap<&'static str, usize>,
    renders_checked: usize,
    chunks: usize,
    multibyte_splits: usize,
    normalized_state_keys: usize,
    failures: Vec<J>,
}

/// One seeded run. Returns failure descriptions (empty when it passed).
fn run(p: &Program, seed: u64, strategy: &'static str, t: &mut Tally) -> Vec<String> {
    let mut rng = Rng(seed);
    let mut fails = Vec::new();
    let full = p.source.as_str();
    // The text actually streamed (a truncated run stops early) and the chunks.
    let (text, chunks): (String, Vec<String>) = match strategy {
        "chars" => {
            let cuts = char_cuts(full, &mut rng, 1);
            (full.to_string(), cut(full, &cuts))
        }
        "random-chars" | "cancel" | "edit-merge" => {
            let cuts = char_cuts(full, &mut rng, 24);
            (full.to_string(), cut(full, &cuts))
        }
        "lines" => (full.to_string(), full.split_inclusive('\n').map(str::to_string).collect()),
        "truncated" => {
            let idx: Vec<usize> = full.char_indices().map(|(i, _)| i).collect();
            let end = if idx.is_empty() { 0 } else { idx[rng.below(idx.len())] };
            let text = full[..end].to_string();
            let cuts = char_cuts(&text, &mut rng, 12);
            let chunks = cut(&text, &cuts);
            (text, chunks)
        }
        _ => {
            // Bytes, possibly cutting inside a character, through the streaming decoder.
            let max = if strategy == "random-bytes-1-3" { 3 } else { 16 };
            let mut dec = Utf8Decoder::new();
            let mut chunks = Vec::new();
            for b in byte_chunks(full.as_bytes(), &mut rng, max) {
                if std::str::from_utf8(b).is_err() {
                    t.multibyte_splits += 1;
                }
                chunks.push(dec.decode(b));
            }
            chunks.push(dec.finish());
            if dec.replacements() != 0 {
                fails.push(format!("decoder replaced {} characters of valid UTF-8", dec.replacements()));
            }
            (full.to_string(), chunks)
        }
    };
    if chunks.concat() != text {
        fails.push("chunks do not join to the text".into());
        return fails;
    }
    t.chunks += chunks.len();
    let cancel_at = (strategy == "cancel").then(|| rng.below(chunks.len().max(1)));
    let mut a = Adapter::new(p.lib.clone());
    let mut pushed = String::new();
    for (i, c) in chunks.iter().enumerate() {
        a.push(c);
        pushed.push_str(c);
        let last = i + 1 == chunks.len();
        let frame = rng.below(4) == 0 || cancel_at == Some(i) || (last && rng.below(2) == 0);
        if frame {
            a.sync();
            let shot = shoot(&a);
            t.renders_checked += 1;
            if !keys_unique(&shot.tree) {
                fails.push(format!("render after chunk {i}: duplicate keys"));
            }
            let reference = one_chunk(&p.lib, &pushed);
            if shot.tree != reference.tree {
                fails.push(format!(
                    "render after chunk {i} ({} bytes): tree differs from the one-chunk prefix",
                    pushed.len()
                ));
            }
        }
        if cancel_at == Some(i) {
            // Cancelled: what is shown stays; reset + the whole program equals batch.
            a.reset();
            a.set_program(full);
            let got = shoot(&a);
            let want = batch(&p.lib, full);
            if got.tree != want.tree || got.state != want.state {
                fails.push("reset + set_program after cancel differs from batch".into());
            }
            return fails;
        }
    }
    a.finish();
    let got = shoot(&a);
    let want = batch(&p.lib, &text);
    if !keys_unique(&got.tree) {
        fails.push("final tree: duplicate keys".into());
    }
    if got.tree != want.tree {
        fails.push("final tree differs from batch".into());
    }
    let (state, dropped) = normalize_state(&got.state, &want.state);
    t.normalized_state_keys += dropped;
    if state != J::Object(want.state.clone()) {
        fails.push(format!("final state differs from batch: {} vs {}", state, J::Object(want.state.clone())));
    }
    if got.codes != want.codes {
        fails.push(format!("final diagnostics differ from batch: {:?} vs {:?}", got.codes, want.codes));
    }
    if strategy == "edit-merge" {
        // The reference is the same edit on the batch path: `set_program` of the whole text,
        // then the patch. (A fresh batch of the merged text is not a reference: the store
        // keeps state declared by the program before the edit, as upstream's does.)
        let patch = make_patch(full, &mut rng);
        a.apply_patch(&patch);
        let got = shoot(&a);
        let mut b = Adapter::new(p.lib.clone());
        b.set_program(full);
        b.apply_patch(&patch);
        let want = shoot(&b);
        if got.tree != want.tree {
            fails.push(format!("tree after edit merge differs from the batch path (patch {patch:?})"));
        }
        if got.state != want.state {
            fails.push(format!("state after edit merge differs from the batch path (patch {patch:?})"));
        }
        if b.source() != openui_lang::merge::merge(full, &patch) {
            fails.push("merged text differs from openui_lang::merge".into());
        }
    }
    fails
}

fn cut(text: &str, cuts: &[usize]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    for &c in cuts {
        if c > at {
            out.push(text[at..c].to_string());
            at = c;
        }
    }
    if at < text.len() {
        out.push(text[at..].to_string());
    }
    out
}

/// An edit (spec section 7): re-declares one statement with its first string literal
/// changed, or adds a new statement.
fn make_patch(full: &str, rng: &mut Rng) -> String {
    let stmts: Vec<&str> = full
        .lines()
        .filter(|l| {
            let head = l.split('=').next().unwrap_or("");
            l.contains(" = ")
                && !head.trim().is_empty()
                && head.trim().chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$')
        })
        .collect();
    if stmts.is_empty() || rng.below(3) == 0 {
        return format!("fuzzAdded{} = \"added by the fuzz edit\"\n", rng.below(1000));
    }
    let line = stmts[rng.below(stmts.len())];
    match line.find('"') {
        Some(q) => format!("{}\"edited {}{}\n", &line[..q], rng.below(100), &line[q + 1..]),
        None => format!("{line}\n"),
    }
}

fn run_all(seeds: u64) -> Tally {
    let corpus = corpus();
    let mut t = Tally::default();
    // Saved regressions first.
    let reg =
        std::fs::read_to_string(repo().join("tests/fixtures/local/streaming/regressions.json")).expect("regressions");
    let reg: J = serde_json::from_str(&reg).expect("regressions.json");
    let ilib = Library::intelligent_ui();
    for r in reg["regressions"].as_array().into_iter().flatten() {
        let p = Program {
            id: r["id"].as_str().unwrap_or("regression").to_string(),
            source: r["source"].as_str().unwrap_or("").to_string(),
            lib: if r["library"] == "fixture" { fixture_library() } else { ilib.clone() },
        };
        let seed = r["seed"].as_u64().unwrap_or(0);
        let strategy =
            STRATEGIES.iter().copied().find(|s| *s == r["strategy"].as_str().unwrap_or("")).unwrap_or("chars");
        let fails = run(&p, seed, strategy, &mut t);
        t.runs += 1;
        if !fails.is_empty() {
            t.failures
                .push(json!({ "id": p.id, "seed": seed, "strategy": strategy, "source": p.source, "failures": fails }));
        }
    }
    for p in &corpus {
        for k in 0..seeds {
            let seed = seed_for(&p.id, k);
            let strategy = STRATEGIES[(k as usize) % STRATEGIES.len()];
            let fails = run(p, seed, strategy, &mut t);
            t.runs += 1;
            *t.by_strategy.entry(strategy).or_default() += 1;
            if !fails.is_empty() {
                t.failures.push(
                    json!({ "id": p.id, "seed": seed, "strategy": strategy, "source": p.source, "failures": fails }),
                );
            }
        }
    }
    t
}

#[test]
fn stream_fuzz() {
    let seeds: u64 = std::env::var("OPENUI_FUZZ_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
    let started = std::time::Instant::now();
    let t = run_all(seeds);
    let programs = corpus().len();
    let report = json!({
        "suite": "stream-fuzz (headless: SDK adapter + render tree, no GTK)",
        "seeds_per_program": seeds,
        "programs": programs,
        "runs": t.runs,
        "runs_by_strategy": t.by_strategy,
        "chunks_pushed": t.chunks,
        "renders_checked": t.renders_checked,
        "byte_chunks_splitting_a_character": t.multibyte_splits,
        "normalized_state_keys": t.normalized_state_keys,
        "failures": t.failures.len(),
        "failing_runs": t.failures,
        "seconds": started.elapsed().as_secs_f64(),
    });
    if let Ok(path) = std::env::var("OPENUI_FUZZ_REPORT") {
        std::fs::write(path, serde_json::to_string_pretty(&report).unwrap()).expect("write fuzz report");
    }
    eprintln!(
        "stream fuzz: {} runs over {programs} programs, {} renders checked, {} failures",
        t.runs,
        t.renders_checked,
        t.failures.len()
    );
    assert!(t.failures.is_empty(), "{}", serde_json::to_string_pretty(&t.failures[..t.failures.len().min(5)]).unwrap());
}

/// One specific property per local streaming fixture (see its README).
#[test]
fn stream_fixture_expectations() {
    let lib = Library::intelligent_ui();
    let read = |name: &str| std::fs::read_to_string(repo().join("tests/fixtures/local/streaming").join(name)).unwrap();
    let texts = |shot: &Shot| -> Vec<String> {
        fn walk(n: &RenderNode, out: &mut Vec<String>) {
            for k in ["text", "title", "label", "code"] {
                if let Some(s) = n.str_prop(k) {
                    out.push(s.to_string());
                }
            }
            n.children().iter().for_each(|c| walk(c.node, out));
        }
        let mut out = Vec::new();
        if let Some(t) = &shot.tree {
            walk(t, &mut out);
        }
        out
    };

    // Multibyte: every byte split through the decoder gives the batch tree.
    let src = read("multibyte.oui");
    let want = batch(&lib, &src);
    for cutpos in 0..=src.len() {
        let mut d = Utf8Decoder::new();
        let mut a = Adapter::new(lib.clone());
        a.push(&d.decode(&src.as_bytes()[..cutpos]));
        a.sync();
        a.push(&d.decode(&src.as_bytes()[cutpos..]));
        a.push(&d.finish());
        a.finish();
        assert_eq!(shoot(&a).tree, want.tree, "multibyte split at byte {cutpos}");
    }
    assert!(texts(&want).iter().any(|t| t.contains("日本語")));

    // CRLF equals LF.
    let crlf = read("crlf.oui");
    assert_eq!(batch(&lib, &crlf).tree, batch(&lib, &crlf.replace("\r\n", "\n")).tree);
    assert_eq!(texts(&batch(&lib, &crlf)), ["first line", "CRLF", "second"]);

    // Escaped quotes survive.
    let t = texts(&batch(&lib, &read("escaped-quotes.oui")));
    assert!(t.contains(&"She said \"hi\" and left \\ back".to_string()), "{t:?}");

    // Fence: only the fenced statements.
    let t = texts(&batch(&lib, &read("fence.oui")));
    assert_eq!(t, ["inside a fence"]);

    // Duplicate assignment: the later definition, in place of the first.
    let t = texts(&batch(&lib, &read("duplicate-assignment.oui")));
    assert_eq!(t, ["second definition wins", "y"]);

    // Forward references resolve.
    let t = texts(&batch(&lib, &read("forward-refs.oui")));
    assert_eq!(t, ["Forward references", "one", "two", "defined before list"]);

    // Multiline: while the list is open the root is partial; when closed it is complete.
    let src = read("multiline.oui");
    let mut a = Adapter::new(lib.clone());
    a.push(&src[..src.find("card\n])").unwrap()]);
    a.sync();
    assert!(shoot(&a).tree.is_some_and(|r| r.partial), "open multiline list renders as partial");
    a.push(&src[src.find("card\n])").unwrap()..]);
    a.finish();
    assert_eq!(texts(&shoot(&a)), ["Multiline", "open"]);

    // Truncated EOF: the open string is closed, its text kept.
    let t = texts(&batch(&lib, &read("truncated-eof.oui")));
    assert_eq!(t, ["Truncated at the end", "this string never clo"]);

    // Comments are ignored.
    assert_eq!(texts(&batch(&lib, &read("comments.oui"))), ["after comments"]);

    // Unknown components: dropped with a diagnostic.
    let shot = batch(&lib, &read("unknown-components.oui"));
    assert_eq!(texts(&shot), ["known"]);
    assert!(shot.codes.iter().any(|c| c == "unknown-component"), "{:?}", shot.codes);

    // Form state equals the declared defaults.
    let shot = batch(&lib, &read("form-state.oui"));
    assert_eq!(shot.state.get("$level"), Some(&json!(5)));
    assert_eq!(shot.state.get("$name"), Some(&json!("")));

    // Deep nesting renders all levels.
    assert_eq!(texts(&batch(&lib, &read("deep-nesting.oui"))), ["deep"]);
}
