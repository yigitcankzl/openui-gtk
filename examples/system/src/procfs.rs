//! Pure parsers for the `/proc` text formats the tools read, plus number formatting.
//! Nothing here touches the file system, so every parser is unit-tested with fixed text.

use std::collections::HashMap;

/// One `cpu`/`cpuN` line of `/proc/stat`, in clock ticks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpuTimes {
    /// `cpu` for the aggregate line, `cpu0`, `cpu1`, ... per logical core.
    pub name: String,
    pub busy: u64,
    pub total: u64,
}

/// Parses the `cpu*` lines of `/proc/stat`. The aggregate line comes first when present.
/// Busy time is user + nice + system + irq + softirq + steal; idle time is idle + iowait.
/// `guest`/`guest_nice` are already counted in user/nice and are ignored.
pub fn parse_cpu_times(stat: &str) -> Vec<CpuTimes> {
    stat.lines()
        .filter(|l| l.starts_with("cpu"))
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let name = it.next()?.to_string();
            let v: Vec<u64> = it.map(|x| x.parse().unwrap_or(0)).collect();
            if v.len() < 4 {
                return None;
            }
            let at = |i: usize| v.get(i).copied().unwrap_or(0);
            let busy = at(0) + at(1) + at(2) + at(5) + at(6) + at(7);
            let idle = at(3) + at(4);
            Some(CpuTimes { name, busy, total: busy + idle })
        })
        .collect()
}

/// Busy percent between two samples of the same CPU line (`None` when no time passed).
pub fn busy_percent(prev: &CpuTimes, now: &CpuTimes) -> Option<f64> {
    let total = now.total.checked_sub(prev.total)?;
    if total == 0 {
        return None;
    }
    let busy = now.busy.saturating_sub(prev.busy);
    Some((busy as f64 / total as f64 * 100.0).clamp(0.0, 100.0))
}

/// Busy percent since boot for one CPU line.
pub fn busy_percent_since_boot(t: &CpuTimes) -> f64 {
    if t.total == 0 { 0.0 } else { t.busy as f64 / t.total as f64 * 100.0 }
}

/// `/proc/meminfo` as bytes per key (`MemTotal`, `MemAvailable`, `SwapFree`, ...).
pub fn parse_meminfo(text: &str) -> HashMap<String, u64> {
    text.lines()
        .filter_map(|l| {
            let (key, rest) = l.split_once(':')?;
            let mut it = rest.split_whitespace();
            let n: u64 = it.next()?.parse().ok()?;
            let factor = match it.next() {
                Some("kB") => 1024,
                None => 1,
                Some(_) => return None,
            };
            Some((key.trim().to_string(), n * factor))
        })
        .collect()
}

/// One line of `/proc/mounts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountEntry {
    pub device: String,
    pub mount: String,
    pub fs_type: String,
}

/// File system types that never hold user data on a block device.
const PSEUDO_FS: &[&str] = &[
    "proc",
    "sysfs",
    "devtmpfs",
    "devpts",
    "tmpfs",
    "securityfs",
    "cgroup",
    "cgroup2",
    "pstore",
    "bpf",
    "debugfs",
    "tracefs",
    "configfs",
    "fusectl",
    "mqueue",
    "hugetlbfs",
    "autofs",
    "binfmt_misc",
    "efivarfs",
    "ramfs",
    "nsfs",
    "rpc_pipefs",
    "overlay",
    "squashfs",
    "fuse.portal",
    "fuse.gvfsd-fuse",
    "fuse.snapfuse",
];

/// Decodes the octal escapes `/proc/mounts` uses for spaces, tabs, newlines and backslashes.
pub fn unescape_mount_field(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 4], 8)
        {
            out.push(v);
            i += 4;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Real mounted block file systems: a `/dev/...` device (no loop devices, which are snap or
/// image mounts), a non-pseudo type, one entry per device (the shortest mount point wins, so
/// bind mounts and subvolumes of one device are not counted twice).
pub fn parse_block_mounts(text: &str) -> Vec<MountEntry> {
    let mut out: Vec<MountEntry> = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(device), Some(mount), Some(fs_type)) = (it.next(), it.next(), it.next()) else { continue };
        if !device.starts_with("/dev/") || device.starts_with("/dev/loop") || PSEUDO_FS.contains(&fs_type) {
            continue;
        }
        let entry = MountEntry {
            device: unescape_mount_field(device),
            mount: unescape_mount_field(mount),
            fs_type: fs_type.to_string(),
        };
        match out.iter_mut().find(|e| e.device == entry.device) {
            Some(e) if entry.mount.len() < e.mount.len() => *e = entry,
            Some(_) => {}
            None => out.push(entry),
        }
    }
    out
}

/// The fields of `/proc/[pid]/stat` the tools use (`man 5 proc`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PidStat {
    pub pid: u32,
    /// The command name (`comm`, at most 15 bytes, may hold spaces and parentheses).
    pub comm: String,
    pub state: char,
    /// User + system CPU time in clock ticks.
    pub cpu_ticks: u64,
    pub threads: u64,
    /// Start time after boot in clock ticks.
    pub start_ticks: u64,
    pub rss_pages: u64,
}

/// Parses one `/proc/[pid]/stat` line. `comm` is everything between the first `(` and the
/// LAST `)`, so names like `a) (b` parse correctly.
pub fn parse_pid_stat(line: &str) -> Option<PidStat> {
    let open = line.find('(')?;
    let close = line.rfind(')')?;
    if close < open {
        return None;
    }
    let pid = line[..open].trim().parse().ok()?;
    let comm = line[open + 1..close].to_string();
    // Fields after comm, numbered from 3 (state) as in proc(5).
    let rest: Vec<&str> = line[close + 1..].split_whitespace().collect();
    let field = |n: usize| -> Option<u64> { rest.get(n - 3)?.parse().ok() };
    Some(PidStat {
        pid,
        comm,
        state: rest.first()?.chars().next()?,
        cpu_ticks: field(14)? + field(15)?,
        threads: field(20)?,
        start_ticks: field(22)?,
        rss_pages: field(24)?,
    })
}

/// A human label for a process state letter.
pub fn state_label(state: char) -> &'static str {
    match state {
        'R' => "Running",
        'S' => "Sleeping",
        'D' => "Disk wait",
        'Z' => "Zombie",
        'T' => "Stopped",
        't' => "Traced",
        'I' => "Idle",
        'X' => "Dead",
        _ => "Other",
    }
}

/// `(load1, load5, load15)` from `/proc/loadavg`.
pub fn parse_loadavg(text: &str) -> Option<(f64, f64, f64)> {
    let mut it = text.split_whitespace().map(|x| x.parse::<f64>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

/// Seconds since boot from `/proc/uptime`.
pub fn parse_uptime(text: &str) -> Option<f64> {
    text.split_whitespace().next()?.parse().ok()
}

/// The CPU model from `/proc/cpuinfo` (`model name` on x86, `Model`/`Hardware` elsewhere).
pub fn parse_cpu_model(cpuinfo: &str) -> Option<String> {
    ["model name", "Model", "Hardware", "cpu model"].iter().find_map(|want| {
        cpuinfo.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == *want && !v.trim().is_empty()).then(|| v.split_whitespace().collect::<Vec<_>>().join(" "))
        })
    })
}

/// `PRETTY_NAME` from an os-release file.
pub fn parse_os_pretty_name(text: &str) -> Option<String> {
    text.lines().find_map(|l| Some(l.strip_prefix("PRETTY_NAME=")?.trim_matches('"').to_string()))
}

/// Rounds to one decimal place.
pub fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Binary units with one decimal: `512 B`, `3.2 KiB`, `7.4 GiB`.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit + 1 < UNITS.len() {
        v /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", UNITS[unit]) }
}

/// `3d 4h 12m`, `5h 2m`, `7m`.
pub fn format_duration(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    let (d, h, m) = (s / 86_400, s % 86_400 / 3_600, s % 3_600 / 60);
    match (d, h) {
        (0, 0) => format!("{m}m"),
        (0, _) => format!("{h}h {m}m"),
        _ => format!("{d}d {h}h {m}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAT: &str = "cpu  100 20 30 800 50 0 10 0 5 0\ncpu0 60 10 20 400 10 0 5 0 0 0\ncpu1 40 10 10 400 40 0 5 0 0 0\nintr 12345 1 2\nctxt 999\nbtime 1700000000\n";

    #[test]
    fn cpu_lines_parse_with_aggregate_first() {
        let t = parse_cpu_times(STAT);
        assert_eq!(t.len(), 3);
        assert_eq!(t[0], CpuTimes { name: "cpu".into(), busy: 160, total: 1010 });
        assert_eq!(t[1].name, "cpu0");
        assert_eq!(t[1].busy, 95);
        assert_eq!(t[1].total, 505);
        assert_eq!(t[2].busy, 65);
    }

    #[test]
    fn cpu_busy_percent_uses_deltas() {
        let a = CpuTimes { name: "cpu0".into(), busy: 100, total: 1000 };
        let b = CpuTimes { name: "cpu0".into(), busy: 150, total: 1200 };
        assert_eq!(busy_percent(&a, &b), Some(25.0));
        assert_eq!(busy_percent(&b, &b), None);
        assert_eq!(busy_percent(&b, &a), None, "a counter going back (hotplug) is not a sample");
        assert_eq!(busy_percent_since_boot(&a), 10.0);
    }

    #[test]
    fn meminfo_parses_to_bytes() {
        let m = parse_meminfo(
            "MemTotal:       16000000 kB\nMemFree:         1000000 kB\nMemAvailable:    8000000 kB\nHugePages_Total:       0\nSwapTotal:       2097148 kB\nSwapFree:        2097148 kB\n",
        );
        assert_eq!(m["MemTotal"], 16_000_000 * 1024);
        assert_eq!(m["MemAvailable"], 8_000_000 * 1024);
        assert_eq!(m["HugePages_Total"], 0);
        assert_eq!(m["SwapFree"], 2_097_148 * 1024);
    }

    #[test]
    fn mounts_keep_real_block_filesystems_only() {
        let text = "sysfs /sys sysfs rw 0 0\nproc /proc proc rw 0 0\ntmpfs /run tmpfs rw 0 0\n\
/dev/nvme0n1p2 / ext4 rw,relatime 0 0\n/dev/loop3 /snap/core/1 squashfs ro 0 0\n\
/dev/nvme0n1p1 /boot/efi vfat rw 0 0\n/dev/sda1 /media/My\\040Disk ext4 rw 0 0\n\
/dev/nvme0n1p2 /var/snap/bind ext4 rw 0 0\noverlay /var/lib/docker/x overlay rw 0 0\n";
        let m = parse_block_mounts(text);
        let mounts: Vec<&str> = m.iter().map(|e| e.mount.as_str()).collect();
        assert_eq!(mounts, ["/", "/boot/efi", "/media/My Disk"]);
        assert_eq!(m[1].fs_type, "vfat");
        assert_eq!(unescape_mount_field("a\\011b\\134c"), "a\tb\\c");
        assert_eq!(unescape_mount_field("tail\\04"), "tail\\04");
    }

    #[test]
    fn pid_stat_handles_spaces_and_parens_in_comm() {
        let line = "4242 (Web Content (x) y) S 1 4242 4242 0 -1 4194560 5000 0 0 0 120 30 0 0 20 0 27 0 987654 2000000000 51200 18446744073709551615 1 1 0 0 0 0 0 4096 0 0 0 0 17 3 0 0 0 0 0";
        let p = parse_pid_stat(line).unwrap();
        assert_eq!(p.pid, 4242);
        assert_eq!(p.comm, "Web Content (x) y");
        assert_eq!(p.state, 'S');
        assert_eq!(p.cpu_ticks, 150);
        assert_eq!(p.threads, 27);
        assert_eq!(p.start_ticks, 987654);
        assert_eq!(p.rss_pages, 51200);
        assert!(parse_pid_stat("garbage").is_none());
        assert!(parse_pid_stat("12 (short) R 1 2").is_none());
    }

    #[test]
    fn small_files_parse() {
        assert_eq!(parse_loadavg("2.84 3.35 4.05 3/1921 1621447\n"), Some((2.84, 3.35, 4.05)));
        assert_eq!(parse_uptime("125641.22 1735029.55\n"), Some(125641.22));
        assert_eq!(
            parse_cpu_model("processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Intel(R)  Core(TM) i7\n")
                .as_deref(),
            Some("Intel(R) Core(TM) i7")
        );
        assert_eq!(parse_cpu_model("processor : 0\n"), None);
        assert_eq!(
            parse_os_pretty_name("NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 24.04.4 LTS\"\n").as_deref(),
            Some("Ubuntu 24.04.4 LTS")
        );
    }

    #[test]
    fn formatting() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(7_945_689_498), "7.4 GiB");
        assert_eq!(format_bytes(1536), "1.5 KiB");
        assert_eq!(format_duration(125_641.0), "1d 10h 54m");
        assert_eq!(format_duration(3_720.0), "1h 2m");
        assert_eq!(format_duration(59.0), "0m");
        assert_eq!(round1(12.345), 12.3);
        assert_eq!(state_label('Z'), "Zombie");
    }
}
