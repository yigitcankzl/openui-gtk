//! A read-only system inspector for `openui-gtk` hosts.
//!
//! [`register_tools`] allowlists five tools that read `/proc` (and `statvfs` for mounted file
//! systems) and return JSON shaped for OpenUI Lang programs: rows ready for `@Each`, numbers
//! rounded, display strings preformatted. Every tool is query-only, so a `Mutation` can never
//! call one (`tool-not-allowed`). Nothing here changes the system, and the process tool never
//! reads command lines or environments.
//!
//! [`PROGRAMS`] are hand-written ([`PROVENANCE`]) programs that lay the same tools out in
//! different ways; [`tool_descriptors`] describes the tools for a model prompt.

pub mod procfs;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use openui_gtk::{OpenUiView, ToolCall, ToolOptions, sync_tool};
use procfs::{format_bytes, format_duration, round1};
use serde_json::{Value, json};

/// Where the programs in [`PROGRAMS`] come from.
pub const PROVENANCE: &str = "authored fixture";

/// `(id, title, source)` of the authored programs (`examples/system/programs/<id>.oui`).
pub const PROGRAMS: &[(&str, &str, &str)] = &[
    ("overview", "Overview", include_str!("../programs/overview.oui")),
    ("processes", "Processes", include_str!("../programs/processes.oui")),
    ("storage", "Storage", include_str!("../programs/storage.oui")),
];

/// How long a tool may take before the call fails with `tool-timeout`.
const TOOL_TIMEOUT: Duration = Duration::from_secs(5);

/// The keys of one `processes` row. Nothing else is ever returned per process.
#[cfg(test)]
const PROCESS_ROW_KEYS: &[&str] =
    &["pid", "name", "state", "stateLabel", "threads", "rssBytes", "rss", "cpu", "cpuLabel"];

struct ToolSpec {
    name: &'static str,
    description: &'static str,
    input: Value,
    output: Value,
}

fn no_args() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

fn tool_specs() -> Vec<ToolSpec> {
    let s = |d: &str| json!({"type": "string", "description": d});
    let n = |d: &str| json!({"type": "number", "description": d});
    let flag = json!({"type": "boolean", "description": "false when the data could not be read; see note"});
    let note = s("empty, or why something is missing");
    vec![
        ToolSpec {
            name: "system_overview",
            description: "Host name, OS, kernel release, uptime, load averages, CPU model and logical core count.",
            input: no_args(),
            output: json!({"type": "object", "properties": {
                "available": flag, "note": note,
                "hostname": s("host name"), "os": s("OS pretty name"), "kernel": s("kernel release"),
                "uptimeSeconds": n("seconds since boot"), "uptime": s("uptime like \"3d 4h 12m\""),
                "cpuModel": s("CPU model name"), "cores": n("logical cores"),
                "load1": n("1-minute load average"), "load5": n("5-minute load average"),
                "load15": n("15-minute load average"), "loadLabel": s("\"0.52 / 0.61 / 0.70\""),
                "loadPerCore": n("1-minute load divided by cores, 2 decimals")
            }}),
        },
        ToolSpec {
            name: "cpu_usage",
            description: "Overall and per-core CPU busy percent since the previous call (the first call reports usage since boot and sets sinceBoot).",
            input: no_args(),
            output: json!({"type": "object", "properties": {
                "available": flag, "note": note,
                "sinceBoot": {"type": "boolean", "description": "true when the numbers cover the time since boot"},
                "overall": n("busy percent, 1 decimal"), "overallLabel": s("\"12.3%\""), "coreCount": n("logical cores"),
                "cores": {"type": "array", "items": {"type": "object", "properties": {
                    "name": s("cpu0, cpu1, ..."), "label": s("\"CPU 0\""), "busy": n("busy percent, 1 decimal"),
                    "busyLabel": s("\"12.3%\"")}}}
            }}),
        },
        ToolSpec {
            name: "memory",
            description: "Physical memory and swap from /proc/meminfo (used = total - available).",
            input: no_args(),
            output: json!({"type": "object", "properties": {
                "available": flag, "note": note,
                "totalBytes": n("bytes"), "usedBytes": n("bytes"), "availBytes": n("bytes"),
                "total": s("\"15.0 GiB\""), "used": s("\"7.4 GiB\""), "avail": s("\"7.6 GiB\""),
                "percent": n("used percent, 1 decimal"), "percentLabel": s("\"49%\""),
                "swap": {"type": "object", "properties": {
                    "enabled": {"type": "boolean"}, "totalBytes": n("bytes"), "usedBytes": n("bytes"),
                    "total": s("display size"), "used": s("display size"), "free": s("display size"),
                    "percent": n("used percent, 1 decimal"), "percentLabel": s("\"12%\"")}}
            }}),
        },
        ToolSpec {
            name: "disks",
            description: "Mounted block file systems (no pseudo, loop or overlay mounts) with size, used, free and used percent.",
            input: no_args(),
            output: json!({"type": "object", "properties": {
                "available": flag, "note": note, "count": n("number of rows"),
                "rows": {"type": "array", "items": {"type": "object", "properties": {
                    "mount": s("mount point"), "device": s("block device"), "fsType": s("file system type"),
                    "sizeBytes": n("bytes"), "usedBytes": n("bytes"), "freeBytes": n("bytes available to users"),
                    "size": s("display size"), "used": s("display size"), "free": s("display size"),
                    "percent": n("used percent like df, 1 decimal"), "percentLabel": s("\"71%\"")}}}
            }}),
        },
        ToolSpec {
            name: "processes",
            description: "Running processes (pid, command name, state, threads, resident memory, CPU percent where 100 = one full core). Never returns command lines or environments.",
            input: json!({"type": "object", "properties": {
                "search": {"type": ["string", "null"], "maxLength": 64, "description": "case-insensitive substring of the command name"},
                "sort": {"type": ["string", "null"], "enum": ["memory", "cpu", "name", null], "description": "default memory"},
                "limit": {"type": ["integer", "null"], "minimum": 1, "maximum": 50, "description": "rows, default 15"}
            }, "additionalProperties": false}),
            output: json!({"type": "object", "properties": {
                "available": flag, "note": note,
                "sampledSince": s("\"last call\", or \"process start\" on the first call"),
                "total": n("processes seen"), "matched": n("processes matching search"),
                "rows": {"type": "array", "items": {"type": "object", "properties": {
                    "pid": n("process id"), "name": s("command name (comm)"), "state": s("R, S, D, Z, T, I"),
                    "stateLabel": s("\"Running\", \"Sleeping\", ..."), "threads": n("thread count"),
                    "rssBytes": n("resident memory bytes"), "rss": s("display size"),
                    "cpu": n("CPU percent, 1 decimal"), "cpuLabel": s("\"3.2%\"")}}}
            }}),
        },
    ]
}

/// `{name, description, inputSchema, outputSchema, annotations: {readOnlyHint: true}}` per tool.
pub fn tool_descriptors() -> Vec<Value> {
    tool_specs()
        .into_iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": t.input,
                "outputSchema": t.output,
                "annotations": {"readOnlyHint": true}
            })
        })
        .collect()
}

/// Allowlists the read-only tools on `view`: query-only, argument schema checked, 5 s timeout.
/// Each call to this function gets its own CPU sampling state.
pub fn register_tools(view: &OpenUiView) -> openui_gtk::Result<()> {
    let cpu = Rc::new(RefCell::new(CpuSampler::default()));
    let procs = Rc::new(RefCell::new(ProcessSampler::default()));
    for spec in tool_specs() {
        let options = ToolOptions::default().queries_only().with_input_schema(spec.input).with_timeout(TOOL_TIMEOUT);
        let (cpu, procs) = (cpu.clone(), procs.clone());
        let name = spec.name;
        view.register_tool_with(
            name,
            sync_tool(move |call: &ToolCall| {
                Ok(match name {
                    "system_overview" => system_overview(),
                    "cpu_usage" => cpu.borrow_mut().sample(),
                    "memory" => memory(),
                    "disks" => disks(),
                    _ => procs.borrow_mut().sample(&call.args),
                })
            }),
            options,
        )?;
    }
    Ok(())
}

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn unavailable(note: String) -> Value {
    json!({"available": false, "note": note})
}

fn percent_label(p: f64) -> String {
    format!("{}%", p.round())
}

fn sysconf(name: libc::c_int, fallback: u64) -> u64 {
    // SAFETY: sysconf has no preconditions; it returns -1 for unknown names.
    let v = unsafe { libc::sysconf(name) };
    if v > 0 { v as u64 } else { fallback }
}

fn system_overview() -> Value {
    let mut missing = Vec::new();
    let mut get = |path: &str| {
        let v = read(path);
        if v.is_none() {
            missing.push(path.to_string());
        }
        v
    };
    let hostname = get("/proc/sys/kernel/hostname").map(|s| s.trim().to_string());
    let kernel = get("/proc/sys/kernel/osrelease").map(|s| s.trim().to_string());
    let uptime = get("/proc/uptime").as_deref().and_then(procfs::parse_uptime);
    let load = get("/proc/loadavg").as_deref().and_then(procfs::parse_loadavg);
    let cpuinfo = get("/proc/cpuinfo");
    let cores = get("/proc/stat").map(|s| procfs::parse_cpu_times(&s).iter().filter(|c| c.name != "cpu").count());
    let os = read("/etc/os-release").as_deref().and_then(procfs::parse_os_pretty_name);
    let cpu_model = cpuinfo.as_deref().and_then(procfs::parse_cpu_model);
    let (l1, l5, l15) = load.unwrap_or_default();
    let cores_n = cores.unwrap_or(0);
    json!({
        "available": missing.is_empty(),
        "note": if missing.is_empty() { String::new() } else { format!("could not read {}", missing.join(", ")) },
        "hostname": hostname.unwrap_or_else(|| "unknown".into()),
        "os": os.unwrap_or_else(|| "Linux".into()),
        "kernel": kernel.unwrap_or_else(|| "unknown".into()),
        "uptimeSeconds": uptime.map(f64::round),
        "uptime": uptime.map(format_duration).unwrap_or_else(|| "unknown".into()),
        "cpuModel": cpu_model.unwrap_or_else(|| "Unknown CPU model".into()),
        "cores": cores_n,
        "load1": l1, "load5": l5, "load15": l15,
        "loadLabel": load.map(|_| format!("{l1:.2} / {l5:.2} / {l15:.2}")).unwrap_or_else(|| "unknown".into()),
        "loadPerCore": if cores_n > 0 { (l1 / cores_n as f64 * 100.0).round() / 100.0 } else { 0.0 },
    })
}

/// Keeps the previous `/proc/stat` sample so each call reports usage since the last one
/// without sleeping on the main thread.
#[derive(Default)]
struct CpuSampler {
    prev: Option<Vec<procfs::CpuTimes>>,
    last: Option<Value>,
}

impl CpuSampler {
    fn sample(&mut self) -> Value {
        let Some(now) = read("/proc/stat").map(|s| procfs::parse_cpu_times(&s)).filter(|t| !t.is_empty()) else {
            return unavailable("could not read /proc/stat".into());
        };
        let prev = self.prev.as_ref();
        let delta = |t: &procfs::CpuTimes| {
            prev.and_then(|p| p.iter().find(|x| x.name == t.name)).and_then(|p| procfs::busy_percent(p, t))
        };
        // Two calls in the same clock tick: no new sample yet, repeat the last answer.
        if prev.is_some()
            && delta(&now[0]).is_none()
            && let Some(last) = &self.last
        {
            return last.clone();
        }
        let since_boot = prev.is_none();
        let busy = |t: &procfs::CpuTimes| round1(delta(t).unwrap_or_else(|| procfs::busy_percent_since_boot(t)));
        let overall = now.iter().find(|t| t.name == "cpu").map(&busy).unwrap_or(0.0);
        let cores: Vec<Value> = now
            .iter()
            .filter(|t| t.name != "cpu")
            .map(|t| {
                let b = busy(t);
                let label = format!("CPU {}", t.name.trim_start_matches("cpu"));
                json!({"name": t.name, "label": label, "busy": b, "busyLabel": format!("{b:.1}%")})
            })
            .collect();
        let out = json!({
            "available": true,
            "sinceBoot": since_boot,
            "note": if since_boot { "First sample: average usage since boot." } else { "" },
            "overall": overall,
            "overallLabel": format!("{overall:.1}%"),
            "coreCount": cores.len(),
            "cores": cores,
        });
        self.prev = Some(now);
        self.last = Some(out.clone());
        out
    }
}

fn memory() -> Value {
    let Some(m) = read("/proc/meminfo").map(|s| procfs::parse_meminfo(&s)) else {
        return unavailable("could not read /proc/meminfo".into());
    };
    let Some(&total) = m.get("MemTotal") else { return unavailable("MemTotal missing from /proc/meminfo".into()) };
    let (avail, note) = match m.get("MemAvailable") {
        Some(&a) => (a, ""),
        None => (
            m.get("MemFree").copied().unwrap_or(0) + m.get("Cached").copied().unwrap_or(0),
            "MemAvailable missing: estimated as MemFree + Cached",
        ),
    };
    let used = total.saturating_sub(avail);
    let pct = |u: u64, t: u64| if t == 0 { 0.0 } else { round1(u as f64 / t as f64 * 100.0) };
    let percent = pct(used, total);
    let swap_total = m.get("SwapTotal").copied().unwrap_or(0);
    let swap_free = m.get("SwapFree").copied().unwrap_or(0);
    let swap_used = swap_total.saturating_sub(swap_free);
    let swap_pct = pct(swap_used, swap_total);
    json!({
        "available": true,
        "note": note,
        "totalBytes": total, "usedBytes": used, "availBytes": avail,
        "total": format_bytes(total), "used": format_bytes(used), "avail": format_bytes(avail),
        "percent": percent, "percentLabel": percent_label(percent),
        "swap": {
            "enabled": swap_total > 0,
            "totalBytes": swap_total, "usedBytes": swap_used,
            "total": format_bytes(swap_total), "used": format_bytes(swap_used), "free": format_bytes(swap_free),
            "percent": swap_pct, "percentLabel": percent_label(swap_pct),
        },
    })
}

/// `(size, used, available-to-users)` bytes of the file system mounted at `path`.
fn statvfs(path: &str) -> Option<(u64, u64, u64)> {
    let c = std::ffi::CString::new(path).ok()?;
    // SAFETY: `c` is a valid NUL-terminated path and `st` is a properly sized out-parameter.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let frsize = st.f_frsize as u64;
    let size = st.f_blocks as u64 * frsize;
    let used = (st.f_blocks as u64).saturating_sub(st.f_bfree as u64) * frsize;
    Some((size, used, st.f_bavail as u64 * frsize))
}

fn disks() -> Value {
    let Some(text) = read("/proc/mounts") else { return unavailable("could not read /proc/mounts".into()) };
    let mut skipped = Vec::new();
    let rows: Vec<Value> = procfs::parse_block_mounts(&text)
        .into_iter()
        .filter_map(|m| {
            let Some((size, used, free)) = statvfs(&m.mount).filter(|(size, ..)| *size > 0) else {
                skipped.push(m.mount);
                return None;
            };
            // Like df: used / (used + available to unprivileged users).
            let percent = if used + free == 0 { 0.0 } else { round1(used as f64 / (used + free) as f64 * 100.0) };
            Some(json!({
                "mount": m.mount, "device": m.device, "fsType": m.fs_type,
                "sizeBytes": size, "usedBytes": used, "freeBytes": free,
                "size": format_bytes(size), "used": format_bytes(used), "free": format_bytes(free),
                "percent": percent, "percentLabel": percent_label(percent),
            }))
        })
        .collect();
    let note = if skipped.is_empty() { String::new() } else { format!("could not stat {}", skipped.join(", ")) };
    json!({"available": true, "note": note, "count": rows.len(), "rows": rows})
}

/// Keeps each process's previous CPU time so `cpu` is the share since the last call.
#[derive(Default)]
struct ProcessSampler {
    /// pid → (start ticks, cpu ticks) at the previous call.
    prev: HashMap<u32, (u64, u64)>,
    /// Aggregate `/proc/stat` ticks at the previous call.
    prev_total: Option<u64>,
}

impl ProcessSampler {
    fn sample(&mut self, args: &Value) -> Value {
        let search = args.get("search").and_then(Value::as_str).unwrap_or("").trim().to_lowercase();
        let sort = args.get("sort").and_then(Value::as_str).unwrap_or("memory");
        let limit = args.get("limit").and_then(Value::as_f64).map_or(15, |n| n.clamp(1.0, 50.0) as usize);
        let Ok(dir) = std::fs::read_dir("/proc") else { return unavailable("could not read /proc".into()) };
        let cpu_times = read("/proc/stat").map(|s| procfs::parse_cpu_times(&s)).unwrap_or_default();
        let total_ticks = cpu_times.iter().find(|t| t.name == "cpu").map(|t| t.total);
        let cores = cpu_times.iter().filter(|t| t.name != "cpu").count().max(1) as f64;
        let hz = sysconf(libc::_SC_CLK_TCK, 100) as f64;
        let page = sysconf(libc::_SC_PAGESIZE, 4096);
        let uptime_ticks = read("/proc/uptime").as_deref().and_then(procfs::parse_uptime).map(|s| s * hz);
        // Wall-clock ticks of one core since the previous call.
        let wall = match (self.prev_total, total_ticks) {
            (Some(a), Some(b)) if b > a => Some((b - a) as f64 / cores),
            _ => None,
        };

        let mut all = Vec::new();
        let mut next = HashMap::new();
        for entry in dir.flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
            // Only the stat file: never cmdline, environ or anything else per process.
            let Some(p) = read(&format!("/proc/{pid}/stat")).as_deref().and_then(procfs::parse_pid_stat) else {
                continue;
            };
            next.insert(pid, (p.start_ticks, p.cpu_ticks));
            let cpu = match (wall, self.prev.get(&pid)) {
                (Some(w), Some(&(start, ticks))) if start == p.start_ticks => {
                    p.cpu_ticks.saturating_sub(ticks) as f64 / w * 100.0
                }
                (Some(w), _) => p.cpu_ticks as f64 / w * 100.0,
                (None, _) => match uptime_ticks {
                    Some(up) if up > p.start_ticks as f64 => p.cpu_ticks as f64 / (up - p.start_ticks as f64) * 100.0,
                    _ => 0.0,
                },
            };
            all.push((p, round1(cpu.min(cores * 100.0))));
        }
        let since = if wall.is_some() { "last call" } else { "process start" };
        self.prev = next;
        self.prev_total = total_ticks;

        let total = all.len();
        all.retain(|(p, _)| search.is_empty() || p.comm.to_lowercase().contains(&search));
        let matched = all.len();
        match sort {
            "cpu" => all.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.rss_pages.cmp(&a.0.rss_pages))),
            "name" => {
                all.sort_by(|a, b| a.0.comm.to_lowercase().cmp(&b.0.comm.to_lowercase()).then(a.0.pid.cmp(&b.0.pid)))
            }
            _ => all.sort_by(|a, b| b.0.rss_pages.cmp(&a.0.rss_pages).then(a.0.pid.cmp(&b.0.pid))),
        }
        let rows: Vec<Value> = all
            .into_iter()
            .take(limit)
            .map(|(p, cpu)| {
                let rss = p.rss_pages * page;
                json!({
                    "pid": p.pid, "name": p.comm, "state": p.state.to_string(),
                    "stateLabel": procfs::state_label(p.state), "threads": p.threads,
                    "rssBytes": rss, "rss": format_bytes(rss), "cpu": cpu, "cpuLabel": format!("{cpu:.1}%"),
                })
            })
            .collect();
        json!({
            "available": true,
            "note": format!("CPU is the share of one core since the {since}; 100% = one full core."),
            "sampledSince": since,
            "total": total,
            "matched": matched,
            "rows": rows,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_rows_hold_only_the_allowed_keys() {
        let mut s = ProcessSampler::default();
        for args in [json!({}), json!({"sort": "cpu", "limit": 50}), json!({"search": "", "sort": "name", "limit": 3})]
        {
            let out = s.sample(&args);
            assert_eq!(out["available"], true);
            let rows = out["rows"].as_array().unwrap();
            assert!(!rows.is_empty());
            for row in rows {
                let mut keys: Vec<&str> = row.as_object().unwrap().keys().map(String::as_str).collect();
                keys.sort_unstable();
                let mut allowed = PROCESS_ROW_KEYS.to_vec();
                allowed.sort_unstable();
                assert_eq!(keys, allowed);
            }
            let text = out.to_string();
            assert!(!text.contains("cmdline") && !text.contains("environ"));
            // No environment value leaks into the output.
            for var in ["HOME", "PATH"] {
                let v = std::env::var(var).unwrap_or_default();
                assert!(v.is_empty() || !text.contains(&v), "${var} leaked");
            }
        }
        assert_eq!(s.sample(&json!({}))["sampledSince"], "last call");
    }

    #[test]
    fn process_search_sort_and_limit() {
        let mut s = ProcessSampler::default();
        let me = std::fs::read_to_string("/proc/self/stat").unwrap();
        let comm = procfs::parse_pid_stat(&me).unwrap().comm;
        let out = s.sample(&json!({"search": comm.to_uppercase(), "sort": "name", "limit": 50}));
        let rows = out["rows"].as_array().unwrap();
        assert!(rows.iter().all(|r| r["name"].as_str().unwrap().to_lowercase().contains(&comm.to_lowercase())));
        assert!(rows.iter().any(|r| r["pid"] == std::process::id()));
        let out = s.sample(&json!({"sort": "memory", "limit": 5}));
        let rss: Vec<u64> = out["rows"].as_array().unwrap().iter().map(|r| r["rssBytes"].as_u64().unwrap()).collect();
        assert_eq!(rss.len(), 5);
        assert!(rss.windows(2).all(|w| w[0] >= w[1]));
    }

    #[test]
    fn cpu_sampler_reports_since_boot_first() {
        let mut s = CpuSampler::default();
        let first = s.sample();
        assert_eq!(first["sinceBoot"], true);
        let cores =
            std::fs::read_to_string("/proc/cpuinfo").unwrap().lines().filter(|l| l.starts_with("processor")).count();
        assert_eq!(first["coreCount"], cores);
        std::thread::sleep(Duration::from_millis(30));
        let second = s.sample();
        assert_eq!(second["sinceBoot"], false);
        let o = second["overall"].as_f64().unwrap();
        assert!((0.0..=100.0).contains(&o));
    }

    #[test]
    fn memory_and_disks_are_real_and_consistent() {
        let m = memory();
        let total = procfs::parse_meminfo(&std::fs::read_to_string("/proc/meminfo").unwrap())["MemTotal"];
        assert_eq!(m["totalBytes"], total);
        assert_eq!(m["total"], format_bytes(total));
        let d = disks();
        let rows = d["rows"].as_array().unwrap();
        assert!(rows.iter().any(|r| r["mount"] == "/"), "the root file system is listed: {d}");
        for r in rows {
            assert!(r["sizeBytes"].as_u64().unwrap() >= r["usedBytes"].as_u64().unwrap());
        }
        let o = system_overview();
        assert_eq!(o["available"], true, "{o}");
        assert!(o["cores"].as_u64().unwrap() >= 1);
    }

    #[test]
    fn descriptors_and_programs() {
        let d = tool_descriptors();
        let names: Vec<&str> = d.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["system_overview", "cpu_usage", "memory", "disks", "processes"]);
        assert!(d.iter().all(|t| t["annotations"]["readOnlyHint"] == true && t["inputSchema"]["type"] == "object"));
        assert!(PROGRAMS.len() >= 3);
        for (id, _, source) in PROGRAMS {
            assert!(source.contains("root = "), "{id}");
            assert!(!source.contains("Mutation("), "{id} is read-only");
        }
    }
}
