//! Recordings shown in the Workbench: the repository's `recordings/` directory (authored
//! fixtures and any committed live recordings) plus recordings saved from the Live tab.

use std::path::{Path, PathBuf};

use openui_gtk::transport::{Recording, author_fixture};

/// The repository's `recordings/` directory (override with `OPENUI_RECORDINGS_DIR`).
pub fn repo_dir() -> PathBuf {
    std::env::var_os("OPENUI_RECORDINGS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../recordings")))
}

/// Committed live model recordings (`recordings/live/`, made with `scripts/record-live.sh`),
/// kept apart from the authored fixtures that the export and round-trip suites iterate.
pub fn live_dir() -> PathBuf {
    repo_dir().join("live")
}

/// Where the Live tab saves recordings: `$XDG_DATA_HOME/openui-gtk/recordings`.
pub fn user_dir() -> PathBuf {
    inventory::db::default_path().parent().map(|p| p.join("recordings")).unwrap_or_else(|| PathBuf::from("recordings"))
}

/// A loaded recording and the file it came from.
#[derive(Clone, Debug)]
pub struct Entry {
    pub recording: Recording,
    pub path: PathBuf,
}

/// Every valid recording in `dirs`, sorted by id. Invalid files are reported on stderr and
/// skipped (a tampered recording is never replayed).
pub fn load(dirs: &[PathBuf]) -> Vec<Entry> {
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        let mut paths: Vec<PathBuf> =
            rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
        paths.sort();
        for path in paths {
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Recording::from_json_str(&t)) {
                Ok(recording) => out.push(Entry { recording, path }),
                Err(e) => eprintln!("workbench: skipping {}: {e}", path.display()),
            }
        }
    }
    out
}

/// The authored fixtures: every authored program of the inventory, triage, sales and system
/// examples.
pub fn authored() -> Vec<Recording> {
    let mut out = Vec::new();
    for (id, title, prompt, source) in inventory::PROGRAMS {
        let mut r = author_fixture(id, &format!("Inventory: {title}"), prompt, source, inventory::tool_names());
        r.created = "2026-12-11".into();
        out.push(r);
    }
    for (id, title, prompt, source) in triage::PROGRAMS {
        let mut r = author_fixture(id, &format!("Triage: {title}"), prompt, source, triage::tool_names());
        r.created = "2026-12-11".into();
        out.push(r);
    }
    for (id, title, prompt, source) in sales::PROGRAMS {
        let host = if id.starts_with("ops") { "Ops" } else { "Sales" };
        let mut r = author_fixture(id, &format!("{host}: {title}"), prompt, source, sales::tool_names());
        r.created = "2026-12-12".into();
        out.push(r);
    }
    let system_tools: Vec<String> =
        system::tool_descriptors().iter().filter_map(|d| d["name"].as_str().map(String::from)).collect();
    for (id, title, source) in system::PROGRAMS {
        let prompt = match *id {
            "overview" => "Give me a live overview of this machine: CPU, memory, load and swap, refreshing on its own.",
            "processes" => "List the processes using the most memory or CPU, with a search box and a sort switch.",
            "storage" => "Show how full each disk is, with a meter per file system, and memory and swap usage.",
            _ => "Show system information.",
        };
        let mut r =
            author_fixture(&format!("system-{id}"), &format!("System: {title}"), prompt, source, system_tools.clone());
        r.created = "2026-12-11".into();
        out.push(r);
    }
    out
}

/// Writes the authored fixtures to `dir` (`<id>.json`).
pub fn write_authored(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let mut paths = Vec::new();
    for r in authored() {
        let path = dir.join(format!("{}.json", r.id));
        std::fs::write(&path, r.to_json_string())?;
        paths.push(path);
    }
    Ok(paths)
}
