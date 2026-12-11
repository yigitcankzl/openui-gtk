//! Headless cost of the vendored runtime (`openui-lang`) while a program streams: no GTK.
//!
//! For each workload the program is streamed in chunks of about one token (4 bytes) and, per
//! chunk, the three runtime stages are timed separately: `Stream::push` (parse), the runtime's
//! `set_program` (state + evaluation bookkeeping) and `tree()` (evaluate the element tree).
//! The same stream is also replayed with the chunks of one 16 ms frame joined (`--per-frame`
//! simulation at 60 tokens/s would join 1 token; at "as fast as possible" every chunk joins).
//!
//!   cargo run --release -p openui-gtk-bench --bin bench-parser -- [--sizes 20,200,2000] [--out DIR]

use std::sync::Arc;
use std::time::Instant;

use openui_gtk_bench::{Workload, chart_like, chunks, flat, form, machine_info, nested, summary, table_like};
use openui_lang::runtime::Runtime;
use openui_lang::{Library, Stream};
use serde_json::{Value as J, json};

fn lib() -> Arc<Library> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../specs/intelligent-ui/library.json");
    let text = std::fs::read_to_string(root).expect("library spec");
    Arc::new(Library::from_text(&text).expect("valid library"))
}

struct Costs {
    parse: Vec<f64>,
    eval: Vec<f64>,
    tree: Vec<f64>,
    total_ms: f64,
}

fn stream(lib: &Arc<Library>, parts: &[&str]) -> Costs {
    let mut s = Stream::new();
    let mut rt = Runtime::new(lib.clone());
    let (mut parse, mut eval, mut tree) = (Vec::new(), Vec::new(), Vec::new());
    let t0 = Instant::now();
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let a = Instant::now();
        let parsed = s.push(part, false, lib);
        let b = Instant::now();
        let _ = rt.set_program(parsed, true);
        let c = Instant::now();
        let _ = std::hint::black_box(rt.tree());
        let d = Instant::now();
        parse.push((b - a).as_secs_f64() * 1e3);
        eval.push((c - b).as_secs_f64() * 1e3);
        tree.push((d - c).as_secs_f64() * 1e3);
        if last {
            let parsed = s.push("", true, lib);
            let _ = rt.set_program(parsed, true);
            let _ = rt.stream_ended();
            let _ = std::hint::black_box(rt.tree());
        }
    }
    Costs { parse, eval, tree, total_ms: t0.elapsed().as_secs_f64() * 1e3 }
}

fn batch(lib: &Arc<Library>, src: &str) -> (f64, f64, f64) {
    let a = Instant::now();
    let mut s = Stream::new();
    let parsed = s.push(src, true, lib);
    let b = Instant::now();
    let mut rt = Runtime::new(lib.clone());
    let _ = rt.set_program(parsed, false);
    let c = Instant::now();
    let _ = std::hint::black_box(rt.tree());
    let d = Instant::now();
    let ms = |x: std::time::Duration| x.as_secs_f64() * 1e3;
    (ms(b - a), ms(c - b), ms(d - c))
}

/// Where one full-buffer parse spends its time (what every streamed chunk pays again).
fn breakdown(lib: &Arc<Library>, src: &str) -> serde_json::Value {
    use openui_lang::parse::{build, insert, statements};
    let ms = |x: std::time::Duration| x.as_secs_f64() * 1e3;
    let a = Instant::now();
    let prepared = openui_lang::source::prepare(src);
    let b = Instant::now();
    let list = statements(&prepared);
    let c = Instant::now();
    let mut map = indexmap_from(list, insert);
    let count = map.len();
    let d = Instant::now();
    let cloned = map.clone();
    let e = Instant::now();
    let parsed = build(std::mem::take(&mut map), false, count, lib, None);
    let f = Instant::now();
    std::hint::black_box((cloned, parsed));
    json!({ "prepare": ms(b - a), "statements": ms(c - b), "map": ms(d - c), "clone_done": ms(e - d), "build": ms(f - e) })
}

fn indexmap_from<S, M: Default>(list: Vec<S>, insert: fn(&mut M, S)) -> M {
    let mut m = M::default();
    for s in list {
        insert(&mut m, s);
    }
    m
}

/// The cost of one more token at `points` evenly spaced positions of the stream.
fn sampled_token_costs(lib: &Arc<Library>, parts: &[&str], points: usize, tokens: usize) -> Vec<J> {
    let mut out = Vec::new();
    for k in 1..=points {
        let at = (parts.len() * k / points).saturating_sub(tokens);
        let mut s = Stream::new();
        let mut rt = Runtime::new(lib.clone());
        let prefix: String = parts[..at].concat();
        let _ = rt.set_program(s.push(&prefix, false, lib), true);
        let (mut p, mut e, mut t) = (0.0, 0.0, 0.0);
        let n = parts[at..].len().min(tokens).max(1);
        for part in parts[at..].iter().take(tokens) {
            let a = Instant::now();
            let parsed = s.push(part, false, lib);
            let b = Instant::now();
            let _ = rt.set_program(parsed, true);
            let c = Instant::now();
            let _ = std::hint::black_box(rt.tree());
            let d = Instant::now();
            p += (b - a).as_secs_f64() * 1e3;
            e += (c - b).as_secs_f64() * 1e3;
            t += (d - c).as_secs_f64() * 1e3;
        }
        out.push(json!({
            "position_pct": k * 100 / points,
            "parse": p / n as f64, "eval_set_program": e / n as f64, "tree": t / n as f64,
        }));
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let sizes: Vec<usize> =
        arg("--sizes").unwrap_or_else(|| "20,200,2000".into()).split(',').filter_map(|s| s.parse().ok()).collect();
    let out_dir = arg("--out");
    let repeats: usize = arg("--repeats").and_then(|s| s.parse().ok()).unwrap_or(3);
    let lib = lib();
    let mut workloads: Vec<Workload> = Vec::new();
    for &n in &sizes {
        workloads.extend([flat(n), nested(n), form(n), table_like(n), chart_like(n)]);
    }
    let mut results = Vec::new();
    let mut csv = String::from(
        "workload,shape,statements,bytes,chunks_4b,batch_parse_ms,batch_eval_ms,batch_tree_ms,build_ms,prepare_ms,token_parse_at_end_ms,token_eval_at_end_ms,token_tree_at_end_ms,stream_total_4b_ms,stream_total_16tok_ms,stream_total_per_line_ms\n",
    );
    for w in &workloads {
        let token_chunks = chunks(&w.source, 4);
        // Warmup, then the batch reference (best of `repeats`).
        let _ = batch(&lib, &w.source);
        let mut best = (f64::MAX, f64::MAX, f64::MAX);
        for _ in 0..repeats {
            let (p, e, t) = batch(&lib, &w.source);
            best = (best.0.min(p), best.1.min(e), best.2.min(t));
        }
        let (bp, be, bt) = best;
        let parts = breakdown(&lib, &w.source);
        let sampled = sampled_token_costs(&lib, &token_chunks, 10, 5);
        // Whole streams only when they finish in reasonable time (the per-chunk cost grows
        // with the program: the total is quadratic).
        let estimate_s = token_chunks.len() as f64 * (bp + be + bt) / 2.0 / 1e3;
        let full = estimate_s < 40.0;
        let (mut totals, mut per_frame, mut per_line, mut per_chunk) = (Vec::new(), None, None, None);
        if full {
            for _ in 0..repeats {
                let c = stream(&lib, &token_chunks);
                totals.push(c.total_ms);
                per_chunk = Some(c);
            }
            let joined: Vec<String> = token_chunks.chunks(16).map(|g| g.concat()).collect();
            let joined_refs: Vec<&str> = joined.iter().map(String::as_str).collect();
            per_frame = Some(stream(&lib, &joined_refs).total_ms);
        }
        if (w.source.lines().count() as f64 * (bp + be + bt) / 2.0 / 1e3) < 40.0 {
            let lines: Vec<String> = w.source.split_inclusive('\n').map(str::to_string).collect();
            let line_refs: Vec<&str> = lines.iter().map(String::as_str).collect();
            per_line = Some(stream(&lib, &line_refs).total_ms);
        }
        let at_end = sampled.last().cloned().unwrap_or(json!(null));
        let row = json!({
            "workload": w.name,
            "shape": w.shape,
            "statements": w.statements,
            "bytes": w.source.len(),
            "chunks_4b": token_chunks.len(),
            "batch_ms": { "parse": bp, "eval_set_program": be, "tree": bt },
            "full_buffer_parse_breakdown_ms": parts,
            "token_cost_by_position_ms": sampled,
            "per_chunk_ms_full_stream": per_chunk.as_ref().map(|c| json!({
                "parse": summary(&c.parse), "eval_set_program": summary(&c.eval), "tree": summary(&c.tree)
            })),
            "stream_total_ms_4b": if totals.is_empty() { J::Null } else { summary(&totals) },
            "stream_total_ms_16_tokens_per_parse": per_frame,
            "stream_total_ms_per_line": per_line,
        });
        eprintln!(
            "{:<18} chunks {:>6}  batch {:.2}+{:.2}+{:.2} ms (build {:.2})  one token at the end: {}  stream total 4B {:?} 16tok {:?} line {:?}",
            w.name,
            token_chunks.len(),
            bp,
            be,
            bt,
            parts["build"].as_f64().unwrap_or(0.0),
            at_end,
            totals.first(),
            per_frame,
            per_line,
        );
        let f = |v: &J| v.as_f64().map_or(String::new(), |x| format!("{x:.4}"));
        csv.push_str(&format!(
            "{},{},{},{},{},{:.4},{:.4},{:.4},{},{},{},{},{},{},{},{}\n",
            w.name,
            w.shape,
            w.statements,
            w.source.len(),
            token_chunks.len(),
            bp,
            be,
            bt,
            f(&parts["build"]),
            f(&parts["prepare"]),
            f(&at_end["parse"]),
            f(&at_end["eval_set_program"]),
            f(&at_end["tree"]),
            totals.first().map_or(String::new(), |x| format!("{x:.2}")),
            per_frame.map_or(String::new(), |x| format!("{x:.2}")),
            per_line.map_or(String::new(), |x| format!("{x:.2}")),
        ));
        results.push(row);
    }
    let report = json!({
        "bench": "parser",
        "label": "headless, no GTK: vendored openui-lang Stream + Runtime only",
        "machine": machine_info(),
        "repeats": repeats,
        "warmup": "one batch parse per workload before timing",
        "chunking": "4-byte chunks (about one token), split on UTF-8 boundaries",
        "token_cost_by_position": "the text up to each of 10 evenly spaced positions is pushed in one call (not timed), then 5 single-token pushes are timed (mean per token): the cost of one more token as the program grows",
        "full_stream": "every token pushed and parsed separately; only run when it finishes within about 40 s",
        "results": results,
    });
    if let Some(dir) = out_dir {
        std::fs::create_dir_all(&dir).expect("output dir");
        let name = std::env::var("BENCH_PARSER_FILE").unwrap_or_else(|_| "parser.json".into());
        let path = format!("{dir}/{name}");
        std::fs::write(&path, serde_json::to_string_pretty(&report).expect("json")).expect("write");
        std::fs::write(path.replace(".json", ".csv"), &csv).expect("write csv");
        eprintln!("wrote {path}");
    }
}
