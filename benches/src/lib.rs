//! Deterministic benchmark workloads and small measurement helpers shared by the bench binaries.
//!
//! Every program uses the pinned Intelligent UI library (`specs/intelligent-ui/library.json`)
//! and is written the way a model streams it: the root first, then the statements it refers
//! to (forward references), one statement per line.

use std::fmt::Write as _;

/// A named program of a given size.
#[derive(Clone, Debug)]
pub struct Workload {
    pub name: String,
    pub shape: &'static str,
    pub statements: usize,
    pub source: String,
}

/// A tiny deterministic generator (SplitMix64), so workloads and splits never depend on a crate.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next_u64() % n }
    }
}

const WORDS: &[&str] = &[
    "alpha", "build", "cache", "delta", "event", "frame", "graph", "house", "input", "joule", "kernel", "layout",
    "metric", "node", "output", "parser", "query", "render", "state", "token", "update", "value", "widget",
];

fn words(rng: &mut Rng, n: usize) -> String {
    let mut s = String::new();
    for i in 0..n {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(WORDS[rng.below(WORDS.len() as u64) as usize]);
    }
    s
}

/// `n` statements: a root `Col` listing `n - 1` leaf statements (Text, Badge, Title, Caption).
pub fn flat(n: usize) -> Workload {
    let mut rng = Rng::new(0xF1A7 ^ n as u64);
    let n = n.max(2);
    let ids: Vec<String> = (1..n).map(|i| format!("s{i}")).collect();
    let mut src = format!("root = Col([{}])\n", ids.join(", "));
    for (i, id) in ids.iter().enumerate() {
        let text = words(&mut rng, 4);
        let line = match i % 4 {
            0 => format!("{id} = Text(\"{text} {i}\")"),
            1 => format!("{id} = Badge(\"{text}\", \"info\")"),
            2 => format!("{id} = Title(\"{text}\", \"md\")"),
            _ => format!("{id} = Caption(\"{text} {i}\")"),
        };
        src.push_str(&line);
        src.push('\n');
    }
    Workload { name: format!("flat-{n}"), shape: "flat", statements: n, source: src }
}

/// `n` statements in a tree of branching factor 4: inner statements are `Card`/`Col`/`Row`,
/// leaves are `Text`. Depth grows as log4(n).
pub fn nested(n: usize) -> Workload {
    let mut rng = Rng::new(0x4E57 ^ n as u64);
    let n = n.max(2);
    // Statement i has children 4i+1..4i+4 (heap layout), all < n.
    let mut src = String::new();
    for i in 0..n {
        let id = if i == 0 { "root".to_string() } else { format!("n{i}") };
        let kids: Vec<String> = (4 * i + 1..=4 * i + 4).filter(|&c| c < n).map(|c| format!("n{c}")).collect();
        let line = if kids.is_empty() {
            format!("{id} = Text(\"{} {i}\")", words(&mut rng, 3))
        } else {
            match i % 3 {
                0 => format!("{id} = Col([{}])", kids.join(", ")),
                1 => format!("{id} = Card([{}])", kids.join(", ")),
                _ => format!("{id} = Row([{}])", kids.join(", ")),
            }
        };
        src.push_str(&line);
        src.push('\n');
    }
    Workload { name: format!("nested-{n}"), shape: "nested", statements: n, source: src }
}

/// A form of about `n` statements: `$state` declarations and bound inputs (Input, Select,
/// Checkbox, Slider) grouped in Cards inside a `Form`, plus a submit button.
pub fn form(n: usize) -> Workload {
    let n = n.max(6);
    // Each field uses 2 statements ($state + control); groups of 4 fields share a Card (1).
    let fields = (n - 3) * 4 / 9;
    let groups = fields.div_ceil(4).max(1);
    let mut src = String::new();
    let group_ids: Vec<String> = (0..groups).map(|g| format!("g{g}")).collect();
    let _ = writeln!(src, "root = Form([{}, submit])", group_ids.join(", "));
    for g in 0..groups {
        let ids: Vec<String> = (g * 4..((g + 1) * 4).min(fields)).map(|f| format!("f{f}")).collect();
        let _ = writeln!(src, "g{g} = Card([Title(\"Section {g}\", \"sm\"), {}])", ids.join(", "));
    }
    for f in 0..fields {
        let line = match f % 4 {
            0 => format!("$v{f} = \"\"\nf{f} = Input($v{f}, \"Field {f}\", \"text\", \"Type here\")"),
            1 => format!("$v{f} = \"b\"\nf{f} = Select($v{f}, [\"a\", \"b\", \"c\"], \"Choice {f}\")"),
            2 => format!("$v{f} = false\nf{f} = Checkbox($v{f}, \"Option {f}\")"),
            _ => format!("$v{f} = 5\nf{f} = Slider($v{f}, 0, 10, 1, \"Level {f}\")"),
        };
        src.push_str(&line);
        src.push('\n');
    }
    src.push_str("submit = Button(\"Submit\", @ToAssistant(\"submit\"))\n");
    let statements = src.lines().count();
    Workload { name: format!("form-{statements}"), shape: "form", statements, source: src }
}

/// A table-like grid: one `Row` statement per row with four cells (`Text`, `Text`, `Badge`,
/// `Caption`). The data `Table` widget is not on this branch (M3), so a grid of real text
/// widgets stands in for it; the name says so.
pub fn table_like(n: usize) -> Workload {
    let mut rng = Rng::new(0x7AB1E ^ n as u64);
    let n = n.max(3);
    let rows: Vec<String> = (1..n - 1).map(|i| format!("r{i}")).collect();
    let mut src = format!("root = Card([head, {}])\n", rows.join(", "));
    src.push_str("head = Row([Label(\"Name\"), Label(\"Owner\"), Label(\"Status\"), Label(\"Updated\")])\n");
    for (i, id) in rows.iter().enumerate() {
        let status = ["ok", "late", "failed"][i % 3];
        let tone = ["success", "warning", "danger"][i % 3];
        let _ = writeln!(
            src,
            "{id} = Row([Text(\"{}\"), Text(\"{}\"), Badge(\"{status}\", \"{tone}\"), Caption(\"{} min ago\")])",
            words(&mut rng, 2),
            words(&mut rng, 1),
            rng.below(60)
        );
    }
    Workload { name: format!("table-like-{n}"), shape: "table-like", statements: n, source: src }
}

/// A chart-like dashboard: a data statement and one bar per series point, each a `Row` with a
/// label, a percent-width `Box` bar and a value computed by library functions (`@Round`). The
/// Cairo `Chart` widget is not on this branch (M3); this exercises the same data flow
/// (numbers → derived values → many small widgets) with real widgets.
pub fn chart_like(n: usize) -> Workload {
    let mut rng = Rng::new(0xC4A7 ^ n as u64);
    let n = n.max(4);
    let points = n - 2;
    let values: Vec<String> = (0..points).map(|_| format!("{}", 5 + rng.below(95))).collect();
    let bars: Vec<String> = (0..points).map(|i| format!("b{i}")).collect();
    let mut src = format!("root = Card([Title(\"Throughput\", \"md\"), {}])\n", bars.join(", "));
    let _ = writeln!(src, "data = [{}]", values.join(", "));
    for i in 0..points {
        let _ = writeln!(
            src,
            "b{i} = Row([Caption(\"P{i}\"), Box([], \"row\", 0, 1), Badge(\"\" + @Round(data[{i}] * 1.5, 1), \"info\")])"
        );
    }
    Workload { name: format!("chart-like-{n}"), shape: "chart-like", statements: n, source: src }
}

/// Splits `text` into streaming chunks of about `bytes` bytes, never inside a UTF-8 character
/// (the SDK's `push` takes `&str`; byte-level splits are tested separately by the decoder).
pub fn chunks(text: &str, bytes: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + bytes.max(1)).min(text.len());
        while !text.is_char_boundary(end) {
            end += 1;
        }
        out.push(&text[start..end]);
        start = end;
    }
    out
}

/// Percentile (nearest rank) of sorted values.
pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// p50/p95/p99/max/mean of a sample, as JSON.
pub fn summary(values: &[f64]) -> serde_json::Value {
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 };
    serde_json::json!({
        "n": v.len(),
        "p50": round3(percentile(&v, 50.0)),
        "p95": round3(percentile(&v, 95.0)),
        "p99": round3(percentile(&v, 99.0)),
        "max": round3(v.last().copied().unwrap_or(0.0)),
        "mean": round3(mean),
    })
}

pub fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Process CPU time (user + system) in milliseconds.
pub fn cpu_ms() -> f64 {
    // /proc/self/stat fields 14 and 15 are utime and stime in clock ticks (USER_HZ = 100 on Linux).
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let after = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
    let f: Vec<&str> = after.split_whitespace().collect();
    let ticks = |i: usize| f.get(i).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    (ticks(11) + ticks(12)) * 10.0
}

/// (VmRSS, VmHWM) in KiB.
pub fn rss_kib() -> (u64, u64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    (field("VmRSS:"), field("VmHWM:"))
}

/// Machine and build facts recorded with every result file.
pub fn machine_info() -> serde_json::Value {
    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let model = cpuinfo.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split(':').nth(1)).map(str::trim);
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0);
    let mem = std::fs::read_to_string("/proc/meminfo")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("MemTotal"))
        .map(|l| l.split_whitespace().nth(1).unwrap_or("").to_string());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    serde_json::json!({
        "cpu": model,
        "logical_cpus": cpus,
        "mem_total_kib": mem,
        "kernel": kernel.trim(),
        "loadavg": std::fs::read_to_string("/proc/loadavg").unwrap_or_default().trim(),
        "commit": std::env::var("BENCH_COMMIT").ok(),
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "display": std::env::var("BENCH_DISPLAY_LABEL").ok(),
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
    })
}

/// All workloads at the standard sizes.
pub fn standard(sizes: &[usize]) -> Vec<Workload> {
    let mut out = Vec::new();
    for &n in sizes {
        out.push(flat(n));
        out.push(nested(n));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workloads_have_the_requested_statement_counts() {
        for n in [20, 200, 2000] {
            for w in [flat(n), nested(n), table_like(n)] {
                assert_eq!(w.source.lines().count(), n, "{}", w.name);
            }
            let c = chart_like(n);
            assert_eq!(c.source.lines().count(), n, "{}", c.name);
            let f = form(n);
            assert!(f.statements.abs_diff(n) <= n / 10 + 3, "{} has {}", f.name, f.statements);
        }
    }

    #[test]
    fn chunks_respect_char_boundaries() {
        let s = "a€bç😀d";
        for n in 1..6 {
            assert_eq!(chunks(s, n).concat(), s);
        }
    }
}
