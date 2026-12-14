//! Streaming replay into a real GTK window: keyed reconcile vs rebuild-all.
//!
//!   xvfb-run -a cargo run --release -p openui-gtk-bench --bin bench-gtk -- --out artifacts/benchmarks
//!
//! For each workload and mode a program is replayed into an `OpenUiView` inside a visible
//! window (Xvfb + Cairo renderer when run headless: label it so). Per render the SDK reports
//! parse / tree build / GTK apply time (`RenderStats`); a tick callback on the window records
//! frame-clock times. Replays:
//! - `burst`: 64-byte network chunks every 1 ms (a fast model or a replayed recording),
//! - `60tps`: one ~4-byte token every 16.67 ms (60 tokens/s, a typical live model).
//!
//! After the stream ends, one statement is edited (`apply_patch`) and that render is timed
//! too (`edit_*`). Each case has one warmup run and `--repeats` measured runs.
//!
//! `--frame-cost` instead measures the cost of one update (one render: the parse of the text
//! since the last render, the tree build and every GTK call) at 200, 900 and 2,000 statements,
//! keyed (as shipped, placeholders on), burst replay; it writes `frame-cost.{json,md}`
//! (`scripts/frame-cost.sh`).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use openui_gtk::instrumentation::counters;
use openui_gtk::{Library, OpenUiView, RenderStats, ViewEvent, ViewOptions};
use openui_gtk_bench::{
    Workload, chart_like, chunks, cpu_ms, flat, form, machine_info, nested, round3, rss_kib, summary, table_like,
};
use serde_json::{Value as J, json};

const FRAME_MS: f64 = 1000.0 / 60.0;

struct Run {
    renders: Vec<(f64, RenderStats)>,
    frames: Vec<i64>,
    first_useful_ms: Option<f64>,
    settle_ms: f64,
    finish_stats: Option<RenderStats>,
    edit_stats: Option<RenderStats>,
    cpu_ms: f64,
    rss_kib: u64,
    hwm_kib: u64,
    moves: u64,
    mounted: usize,
}

fn iterate_until(deadline: Instant) {
    let ctx = glib::MainContext::default();
    while Instant::now() < deadline {
        if !ctx.iteration(false) {
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

fn settle(view: &OpenUiView) {
    let ctx = glib::MainContext::default();
    let start = Instant::now();
    loop {
        while ctx.iteration(false) {}
        if !view.render_scheduled() || start.elapsed() > Duration::from_secs(30) {
            break;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// An edit of one leaf: the last statement's first string gets a suffix.
fn edit_patch(src: &str) -> String {
    let line = src.lines().rev().find(|l| l.contains(" = ") && l.contains('"')).unwrap_or("");
    match line.find('"') {
        Some(q) => format!("{}\"edited {}\n", &line[..q], &line[q + 1..]),
        None => String::new(),
    }
}

fn replay(win: &gtk::Window, w: &Workload, rebuild_all: bool, mode: &str) -> Run {
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default().with_rebuild_all(rebuild_all));
    let scroller = gtk::ScrolledWindow::builder().child(&view.widget()).build();
    win.set_child(Some(&scroller));
    settle(&view);
    let renders: Rc<RefCell<Vec<(Instant, RenderStats)>>> = Rc::default();
    let r = renders.clone();
    view.on_event(move |ev| {
        if let ViewEvent::Rendered(s) = ev {
            r.borrow_mut().push((Instant::now(), *s));
        }
    });
    let frames: Rc<RefCell<Vec<i64>>> = Rc::default();
    let f = frames.clone();
    let tick = win.add_tick_callback(move |_, clock| {
        f.borrow_mut().push(clock.frame_time());
        glib::ControlFlow::Continue
    });
    let parts: Vec<&str> = match mode {
        "60tps" => chunks(&w.source, 4),
        _ => chunks(&w.source, 64),
    };
    let gap = match mode {
        "60tps" => Duration::from_micros(16_667),
        _ => Duration::from_millis(1),
    };
    let cpu0 = cpu_ms();
    let moves0 = counters().child_moves;
    let t0 = Instant::now();
    let mut next = t0;
    for p in &parts {
        iterate_until(next);
        view.push(p).unwrap();
        next += gap;
    }
    iterate_until(next);
    let n_before_finish = renders.borrow().len();
    view.finish().unwrap();
    settle(&view);
    let settle_ms = t0.elapsed().as_secs_f64() * 1e3;
    let finish_stats = renders.borrow().get(n_before_finish).map(|(_, s)| *s);
    let cpu = cpu_ms() - cpu0;
    let moves = counters().child_moves - moves0;
    // One edit after the stream.
    let n_before_edit = renders.borrow().len();
    let patch = edit_patch(&w.source);
    view.apply_patch(&patch).unwrap();
    settle(&view);
    let edit_stats = renders.borrow().get(n_before_edit).map(|(_, s)| *s);
    tick.remove();
    let (rss, hwm) = rss_kib();
    // Mounted widgets after each render: + created, - disposed, - replaced (a replacement
    // is counted in `created` too). The first useful widget is the first render that shows
    // the root and at least one child.
    let mut mounted_now: isize = 0;
    let first_useful_ms = renders.borrow().iter().find_map(|(t, s)| {
        mounted_now += s.created as isize - s.disposed as isize - s.replaced as isize;
        (mounted_now > 1).then(|| (*t - t0).as_secs_f64() * 1e3)
    });
    let mounted = view.mounted_count();
    win.set_child(None::<&gtk::Widget>);
    drop(view);
    settle_main();
    let renders = renders.borrow()[..n_before_edit].iter().map(|(t, s)| ((*t - t0).as_secs_f64() * 1e3, *s)).collect();
    Run {
        renders,
        frames: frames.borrow().clone(),
        first_useful_ms,
        settle_ms,
        finish_stats,
        edit_stats,
        cpu_ms: cpu,
        rss_kib: rss,
        hwm_kib: hwm,
        moves,
        mounted,
    }
}

fn settle_main() {
    iterate_until(Instant::now() + Duration::from_millis(30));
}

fn ms(us: u64) -> f64 {
    us as f64 / 1e3
}

fn summarize(w: &Workload, mode: &str, rebuild_all: bool, runs: &[Run]) -> J {
    let mut apply = Vec::new(); // build + GTK apply (the native update)
    let mut flush = Vec::new(); // parse + build + apply (one main-thread flush)
    let mut parse = Vec::new();
    let (mut created, mut updated, mut disposed, mut reused, mut skipped, mut renders) = (0, 0, 0, 0, 0, 0);
    let mut over_frame = 0;
    let mut frame_gaps = Vec::new();
    let mut missed_frames = 0;
    for r in runs {
        for (_, s) in &r.renders {
            apply.push(ms(s.build_us + s.apply_us));
            parse.push(ms(s.parse_us));
            let f = ms(s.parse_us + s.build_us + s.apply_us);
            if f > FRAME_MS {
                over_frame += 1;
            }
            flush.push(f);
            created += s.created;
            updated += s.updated;
            disposed += s.disposed + s.replaced;
            reused += s.reused;
            skipped += s.skipped;
            renders += 1;
        }
        for g in r.frames.windows(2) {
            let gap = (g[1] - g[0]) as f64 / 1e3;
            frame_gaps.push(gap);
            if gap > 1.5 * FRAME_MS {
                missed_frames += ((gap / FRAME_MS).round() as usize).saturating_sub(1);
            }
        }
    }
    let n = runs.len() as f64;
    let avg = |f: &dyn Fn(&Run) -> f64| runs.iter().map(f).sum::<f64>() / n;
    let fin = |f: &dyn Fn(&RenderStats) -> u64| {
        runs.iter().filter_map(|r| r.finish_stats.as_ref()).map(|s| ms(f(s))).collect::<Vec<_>>()
    };
    let edit = |f: &dyn Fn(&RenderStats) -> u64| {
        runs.iter().filter_map(|r| r.edit_stats.as_ref()).map(|s| ms(f(s))).collect::<Vec<_>>()
    };
    json!({
        "workload": w.name,
        "shape": w.shape,
        "statements": w.statements,
        "bytes": w.source.len(),
        "mode": if rebuild_all { "rebuild-all" } else { "keyed" },
        "replay": mode,
        "runs": runs.len(),
        "renders_per_run": round3(renders as f64 / n),
        "apply_ms": summary(&apply),
        "flush_ms": summary(&flush),
        "parse_ms": summary(&parse),
        "flushes_over_16_7ms": over_frame,
        "frame_gap_ms": summary(&frame_gaps),
        "missed_frames": missed_frames,
        "first_useful_widget_ms": round3(avg(&|r| r.first_useful_ms.unwrap_or(f64::NAN))),
        "total_settle_ms": round3(avg(&|r| r.settle_ms)),
        "finish_runtime_ms": summary(&fin(&|s| s.parse_us)),
        "finish_apply_ms": summary(&fin(&|s| s.build_us + s.apply_us)),
        "edit_apply_ms": summary(&edit(&|s| s.build_us + s.apply_us)),
        "edit_flush_ms": summary(&edit(&|s| s.parse_us + s.build_us + s.apply_us)),
        "widgets_per_run": {
            "created": created as f64 / n, "updated": updated as f64 / n, "destroyed": disposed as f64 / n,
            "reused": reused as f64 / n, "skipped": skipped as f64 / n,
            "child_moves": avg(&|r| r.moves as f64), "mounted_at_end": avg(&|r| r.mounted as f64),
        },
        "cpu_ms_per_run": round3(avg(&|r| r.cpu_ms)),
        "rss_kib_after": runs.last().map(|r| r.rss_kib),
        "rss_hwm_kib": runs.last().map(|r| r.hwm_kib),
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let repeats: usize = arg("--repeats").and_then(|s| s.parse().ok()).unwrap_or(3);
    let out_dir = arg("--out");
    let only = arg("--only");
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    gtk::init().expect("GTK (run under xvfb-run when headless)");
    let win = gtk::Window::builder().title("openui-gtk bench").default_width(900).default_height(1000).build();
    win.present();
    settle_main();

    if args.iter().any(|a| a == "--frame-cost") {
        frame_cost(&win, repeats, out_dir.as_deref());
        return;
    }
    let mut cases: Vec<(Workload, &str)> = Vec::new();
    for n in [20, 200, 2000] {
        cases.push((flat(n), "burst"));
        cases.push((nested(n), "burst"));
    }
    for n in [200, 2000] {
        cases.push((form(n), "burst"));
        cases.push((table_like(n), "burst"));
        cases.push((chart_like(n), "burst"));
    }
    for w in [flat(20), nested(20), form(20), flat(200), form(200)] {
        cases.push((w, "60tps"));
    }
    let mut results = Vec::new();
    for (w, mode) in &cases {
        if only.as_deref().is_some_and(|o| !w.name.contains(o)) {
            continue;
        }
        for rebuild_all in [false, true] {
            let reps = if *mode == "60tps" { repeats.min(2) } else { repeats };
            let _warmup = replay(&win, w, rebuild_all, mode);
            let runs: Vec<Run> = (0..reps).map(|_| replay(&win, w, rebuild_all, mode)).collect();
            let row = summarize(w, mode, rebuild_all, &runs);
            eprintln!(
                "{:<16} {:<5} {:<11} renders {:>6}  apply p50 {:>7} p95 {:>7} max {:>8}  flush p95 {:>8}  first {:>8} ms  settle {:>9} ms  edit {:>7} ms",
                w.name,
                mode,
                row["mode"].as_str().unwrap_or(""),
                row["renders_per_run"],
                row["apply_ms"]["p50"],
                row["apply_ms"]["p95"],
                row["apply_ms"]["max"],
                row["flush_ms"]["p95"],
                row["first_useful_widget_ms"],
                row["total_settle_ms"],
                row["edit_apply_ms"]["p50"],
            );
            results.push(row);
        }
    }
    let report = json!({
        "bench": "gtk-replay",
        "label": std::env::var("BENCH_DISPLAY_LABEL").unwrap_or_else(|_| "real GTK window; display not labelled".into()),
        "machine": machine_info(),
        "gtk": format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()),
        "warmup_runs": 1,
        "repeats": repeats,
        "replays": {
            "burst": "64-byte chunks every 1 ms",
            "60tps": "4-byte chunks (about one token) every 16.67 ms; at most 2 repeats",
        },
        "definitions": {
            "apply_ms": "per render: keyed render tree build + reconcile with all GTK calls",
            "flush_ms": "per render: apply plus the runtime parse of the text since the last render (one main-thread flush)",
            "first_useful_widget_ms": "first push to the first render after which the root and at least one child widget are mounted",
            "total_settle_ms": "first push to the end of the render after finish()",
            "missed_frames": "frames skipped on the window's frame clock (gaps over 1.5 frames, counted in frames)",
            "edit": "one statement edited with apply_patch after the stream",
        },
        "results": results,
    });
    if let Some(dir) = out_dir {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(format!("{dir}/gtk-replay.json"), serde_json::to_string_pretty(&report).unwrap()).unwrap();
        let mut csv = String::from(
            "workload,shape,statements,mode,replay,renders_per_run,apply_p50_ms,apply_p95_ms,apply_p99_ms,apply_max_ms,flush_p95_ms,flush_max_ms,flushes_over_16_7ms,missed_frames,first_useful_ms,settle_ms,finish_runtime_p50_ms,finish_apply_p50_ms,edit_apply_p50_ms,created,updated,destroyed,cpu_ms,rss_kib\n",
        );
        for r in report["results"].as_array().unwrap() {
            let g = |p: &[&str]| {
                let mut v = r;
                for k in p {
                    v = &v[*k];
                }
                match v {
                    J::String(s) => s.clone(),
                    J::Null => String::new(),
                    other => other.to_string(),
                }
            };
            let row = [
                g(&["workload"]),
                g(&["shape"]),
                g(&["statements"]),
                g(&["mode"]),
                g(&["replay"]),
                g(&["renders_per_run"]),
                g(&["apply_ms", "p50"]),
                g(&["apply_ms", "p95"]),
                g(&["apply_ms", "p99"]),
                g(&["apply_ms", "max"]),
                g(&["flush_ms", "p95"]),
                g(&["flush_ms", "max"]),
                g(&["flushes_over_16_7ms"]),
                g(&["missed_frames"]),
                g(&["first_useful_widget_ms"]),
                g(&["total_settle_ms"]),
                g(&["finish_runtime_ms", "p50"]),
                g(&["finish_apply_ms", "p50"]),
                g(&["edit_apply_ms", "p50"]),
                g(&["widgets_per_run", "created"]),
                g(&["widgets_per_run", "updated"]),
                g(&["widgets_per_run", "destroyed"]),
                g(&["cpu_ms_per_run"]),
                g(&["rss_kib_after"]),
            ];
            csv.push_str(&row.join(","));
            csv.push('\n');
        }
        std::fs::write(format!("{dir}/gtk-replay.csv"), csv).unwrap();
        eprintln!("wrote {dir}/gtk-replay.json and .csv");
    }
}

/// The frame-cost table: per-update flush p50/p95 at 200, 900 and 2,000 statements.
fn frame_cost(win: &gtk::Window, repeats: usize, out_dir: Option<&str>) {
    let mut rows = Vec::new();
    for n in [200, 900, 2000] {
        // `form` is built from 9-statement blocks.
        for w in [flat(n), nested(n), form(n / 9 * 9), table_like(n), chart_like(n)] {
            let _warmup = replay(win, &w, false, "burst");
            let runs: Vec<Run> = (0..repeats).map(|_| replay(win, &w, false, "burst")).collect();
            let row = summarize(&w, "burst", false, &runs);
            eprintln!(
                "{:<16} nodes {:>6}  flush p50 {:>8} p95 {:>8}  apply p95 {:>8}  renders {:>6}",
                w.name,
                row["widgets_per_run"]["mounted_at_end"],
                row["flush_ms"]["p50"],
                row["flush_ms"]["p95"],
                row["apply_ms"]["p95"],
                row["renders_per_run"],
            );
            rows.push(row);
        }
    }
    let report = json!({
        "bench": "frame-cost",
        "label": std::env::var("BENCH_DISPLAY_LABEL").unwrap_or_else(|_| "real GTK window; display not labelled".into()),
        "machine": machine_info(),
        "commit": std::env::var("BENCH_COMMIT").ok(),
        "gtk": format!("{}.{}.{}", gtk::major_version(), gtk::minor_version(), gtk::micro_version()),
        "warmup_runs": 1,
        "repeats": repeats,
        "replay": "burst: 64-byte chunks every 1 ms; keyed SDK as shipped (ViewOptions::default(), placeholders on)",
        "definitions": {
            "update_ms": "one render: the runtime parse of the text since the last render + render tree build + reconcile with every GTK call (flush_ms in gtk-replay.json)",
            "nodes": "widgets mounted at the end (one per rendered OpenUI node)",
        },
        "results": rows,
    });
    let mut md = String::from(
        "| Workload | Statements | Nodes mounted | Updates per stream | Update p50 | Update p95 | GTK apply p95 |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: |\n",
    );
    for r in report["results"].as_array().unwrap() {
        md.push_str(&format!(
            "| {} | {} | {} | {} | {:.2} ms | {:.2} ms | {:.2} ms |\n",
            r["shape"].as_str().unwrap_or(""),
            r["statements"],
            r["widgets_per_run"]["mounted_at_end"].as_f64().unwrap_or(0.0).round(),
            r["renders_per_run"].as_f64().unwrap_or(0.0).round(),
            r["flush_ms"]["p50"].as_f64().unwrap_or(f64::NAN),
            r["flush_ms"]["p95"].as_f64().unwrap_or(f64::NAN),
            r["apply_ms"]["p95"].as_f64().unwrap_or(f64::NAN),
        ));
    }
    print!("{md}");
    if let Some(dir) = out_dir {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(format!("{dir}/frame-cost.json"), serde_json::to_string_pretty(&report).unwrap()).unwrap();
        std::fs::write(format!("{dir}/frame-cost.md"), md).unwrap();
        eprintln!("wrote {dir}/frame-cost.json and .md");
    }
}
