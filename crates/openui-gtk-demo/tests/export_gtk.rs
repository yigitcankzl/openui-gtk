//! "Export and use" end to end under Xvfb.
//!
//! 1. The Workbench's Export actions are off while nothing is rendered or a stream runs.
//! 2. Round trip: every recording is replayed in the real Workbench, exported to `.oui`, opened
//!    by the `openui-gtk-run` binary, and the runner's render tree must equal the tree of the
//!    same program in a fresh view of the Workbench's library with no host tools (neither side
//!    answers tools, so queries show their declared defaults on both).
//! 3. The headless CLI (`--replay ID --export-oui --export-app --dump-tree`).
//! 4. Export as Rust app for an inventory and a triage recording (and an adversarial program):
//!    `cargo build --offline` of each generated project (path dependency on this checkout,
//!    this target directory), then `--check` and a few seconds of a real window found by
//!    xdotool.
//!
//! Writes `artifacts/test-results/export-gtk.json`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use adw::prelude::*;
use openui_gtk::ToolKind;
use openui_gtk::transport::Provenance;
use openui_gtk_demo::studio::StreamState;
use openui_gtk_demo::{export, pump_until, workbench};
use openui_gtk_run::app::{self, AppOptions, SdkDependency};
use openui_gtk_run::{oui, runner};
use serde_json::{Value, json};

/// Quotes, backslashes, raw-string breakers, non-ASCII, keyword and non-identifier names.
const ADVERSARIAL: &str = r####"root = Col([Title("Quotes \" and \\ backslash, \"# and \"### and ünïcödé ✓ 🚀"), Text(q.note), Button("Delete all", Action([@Run(m)]))])
$x = "it's \"quoted\""
q = Query("weird \"tool\"#\\name", {type: "a", self: 1, "1st": true, "ünï key": null, match: $x}, {note: "r#\"raw\"# and \"##"})
m = Mutation("delete-all.items", {match: $x, fn: 2})
"####;
const ADVERSARIAL_TITLE: &str = "Adversarial \"#\" \\ ✓";

struct Report(Vec<(String, bool, String)>);

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        println!(
            "{} {name}{}",
            if ok { "PASS" } else { "FAIL" },
            if detail.is_empty() { String::new() } else { format!(" -- {detail}") }
        );
        self.0.push((name.into(), ok, detail));
    }
}

/// Children run without the session bus: a GtkApplication would otherwise wait ~25 s for
/// desktop portals that a headless session does not provide.
fn command(exe: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(exe);
    c.env_remove("DBUS_SESSION_BUS_ADDRESS");
    c
}

fn summary(stdout: &[u8]) -> Value {
    String::from_utf8_lossy(stdout).lines().rev().find_map(|l| serde_json::from_str(l).ok()).unwrap_or(Value::Null)
}

fn package_name(dir: &Path) -> String {
    let toml = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
    toml.lines()
        .find_map(|l| l.strip_prefix("name = \"").and_then(|r| r.strip_suffix('"')))
        .unwrap_or_default()
        .to_string()
}

fn regex_escape(s: &str) -> String {
    s.chars().fold(String::new(), |mut out, c| {
        if "\\.+*?()|[]{}^$".contains(c) {
            out.push('\\');
        }
        out.push(c);
        out
    })
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    let tmp = std::env::temp_dir().join(format!("openui-export-gtk-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    unsafe { std::env::set_var("XDG_DATA_HOME", tmp.join("xdg")) };
    let demo_exe = PathBuf::from(env!("CARGO_BIN_EXE_openui-gtk-demo"));
    let bin_dir = demo_exe.parent().unwrap().to_path_buf();
    let target_dir = bin_dir.parent().unwrap().to_path_buf();
    let runner_exe = bin_dir.join("openui-gtk-run");
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    adw::init().expect("libadwaita init (run under xvfb-run)");
    let mut r = Report(Vec::new());
    r.check(
        "the openui-gtk-run binary is built next to the Workbench",
        runner_exe.is_file(),
        format!("{} (cargo build -p openui-gtk-run)", runner_exe.display()),
    );

    let db = tmp.join("inventory.sqlite");
    let wb = workbench::build(&db).expect("workbench");
    let window = adw::Window::builder().default_width(1480).default_height(920).content(&wb.root).build();
    window.present();
    pump_until(Duration::from_secs(2), || window.width() > 0);

    // 1. Disabled while nothing is rendered.
    wb.stack.set_visible_child_name("gallery");
    let off_gallery = !wb.export_enabled();
    wb.stack.set_visible_child_name("recordings");
    let off_idle = !wb.export_enabled() && wb.exportable().is_none();
    r.check(
        "Export actions are disabled while nothing is rendered (gallery, idle recordings tab)",
        off_gallery && off_idle,
        "",
    );
    r.check(
        "the header bar has an Export menu with Save program (.oui)… and Export as Rust app…",
        wb.export_button.label().as_deref() == Some("Export")
            && wb.export_button.menu_model().is_some_and(|m| {
                let labels: Vec<String> = (0..m.n_items())
                    .filter_map(|i| m.item_attribute_value(i, "label", None).and_then(|v| v.get::<String>()))
                    .collect();
                labels == ["Save program (.oui)…", "Export as Rust app…"]
            }),
        "",
    );

    // 2. Round trip for every recording.
    // The authored fixtures (live recordings in recordings/live/ are model output; the
    // default-library ones have Export off, checked below).
    let ids: Vec<String> = wb
        .entries
        .borrow()
        .iter()
        .filter(|e| e.recording.provenance == Provenance::AuthoredFixture)
        .map(|e| e.recording.id.clone())
        .collect();
    let mut references = std::collections::HashMap::new();
    let (mut equal, mut exact, mut headers, mut runner_ok, mut enabled) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for id in ids.iter() {
        let i = wb.entries.borrow().iter().position(|e| &e.recording.id == id).unwrap();
        let rec = wb.entries.borrow()[i].recording.clone();
        wb.set_speed(0.0);
        wb.play_recording(i);
        pump_until(Duration::from_secs(30), || wb.replay.stream_state() == StreamState::Done);
        runner::settle(&wb.replay.view, Duration::from_secs(10));
        if wb.export_enabled() {
            enabled.push(id.clone());
        }
        let path = tmp.join(format!("{id}.oui"));
        let written = wb.export_oui_to(&path);
        let parsed = oui::parse(&std::fs::read_to_string(&path).unwrap_or_default());
        if written.is_ok() && parsed.program == rec.full_text() && parsed.program == wb.replay.source_text() {
            exact.push(id.clone());
        }
        let h = parsed.header.clone().unwrap_or_default();
        if h.source.as_deref() == Some(&format!("recording {id} (authored fixture, not model output)"))
            && h.title.as_deref() == Some(rec.title.as_str())
            && h.generated_by.as_deref().is_some_and(|g| g.starts_with("openui-gtk-demo "))
            && h.tools == openui_gtk_run::tool_list(&parsed.program)
            && !h.tools.is_empty()
        {
            headers.push(id.clone());
        }
        let reference = export::reference_tree(&wb.library, &parsed.program);
        let tree = tmp.join(format!("{id}.runner.txt"));
        let out = command(&runner_exe).arg("--dump-tree").arg(&tree).arg(&path).output();
        let s = out.as_ref().map(|o| summary(&o.stdout)).unwrap_or(Value::Null);
        let queries: Vec<String> = openui_gtk::program_tools(&parsed.program)
            .into_iter()
            .filter(|t| t.kind == ToolKind::Query)
            .map(|t| t.name)
            .collect();
        if out.as_ref().is_ok_and(|o| o.status.success())
            && s["settled"] == json!(true)
            && s["mapped"] == json!(true)
            && s["title"] == json!(rec.title)
            && queries.iter().all(|q| s["missing_tools"].as_array().is_some_and(|a| a.contains(&json!(q))))
        {
            runner_ok.push(id.clone());
        }
        let theirs = std::fs::read_to_string(&tree).unwrap_or_default();
        if !reference.is_empty() && reference.contains("component: ") && theirs == reference {
            equal.push(id.clone());
        } else {
            let at = theirs.lines().zip(reference.lines()).position(|(a, b)| a != b);
            eprintln!(
                "{id}: trees differ at line {at:?} ({} vs {} lines)",
                theirs.lines().count(),
                reference.lines().count()
            );
        }
        references.insert(id.clone(), reference);
    }
    let n = ids.len();
    r.check(
        "Export actions are enabled once a replay has rendered (every recording)",
        enabled.len() == n,
        format!("{}/{n}", enabled.len()),
    );
    r.check(
        "Save program (.oui): the file's program is the recording's text byte for byte (every recording)",
        exact.len() == n && n == 11,
        format!("{}/{n}", exact.len()),
    );
    r.check(
        "the .oui header carries title, generator, provenance (authored fixture) and the tools list",
        headers.len() == n,
        format!("{}/{n}", headers.len()),
    );
    r.check(
        "openui-gtk-run opens every exported .oui: settled, mapped, header title, every query tool reported missing",
        runner_ok.len() == n,
        format!("{}/{n}", runner_ok.len()),
    );
    r.check(
        "round trip: the runner's render tree equals the Workbench library's tree of the exported program (every recording)",
        equal.len() == n,
        format!("{}/{n} equal: {equal:?}", equal.len()),
    );

    // Disabled while streaming, enabled again after a cancel that left a render.
    let restock = ids.iter().position(|i| i == "inventory-restock").unwrap();
    wb.set_speed(1.0);
    wb.play_recording(restock);
    pump_until(Duration::from_secs(10), || wb.replay.view.render_tree().is_some());
    let off_streaming = !wb.export_enabled() && wb.replay.stream_state() == StreamState::Streaming;
    wb.cancel_stream();
    pump_until(Duration::from_millis(300), || false);
    r.check(
        "Export is disabled while a stream runs and enabled after a cancel that left a render",
        off_streaming && wb.export_enabled(),
        format!("{:?}", wb.replay.stream_state()),
    );
    // The Live tab has nothing rendered.
    wb.stack.set_visible_child_name("live");
    let off_live = !wb.export_enabled();
    wb.stack.set_visible_child_name("recordings");
    r.check("Export is disabled on the empty Live tab", off_live, "");

    // Export as Rust app from the Workbench (in process) for the inventory restock board.
    wb.set_speed(0.0);
    wb.play_recording(restock);
    pump_until(Duration::from_secs(30), || wb.replay.stream_state() == StreamState::Done);
    runner::settle(&wb.replay.view, Duration::from_secs(10));
    let inventory_app = tmp.join("inventory-restock-app");
    let made = wb.export_app_to(&inventory_app);
    let again = wb.export_app_to(&inventory_app);
    r.check(
        "Export as Rust app writes Cargo.toml, src/main.rs, src/tools.rs, README.md and refuses a non-empty folder",
        made.is_ok()
            && ["Cargo.toml", "src/main.rs", "src/tools.rs", "README.md", ".gitignore"]
                .iter()
                .all(|f| inventory_app.join(f).is_file())
            && again.is_err(),
        format!("{again:?}"),
    );
    window.destroy();
    drop(wb);

    // 3. The headless CLI.
    let cli_app = tmp.join("triage-board-app");
    let cli_oui = tmp.join("cli-triage.oui");
    let cli_tree = tmp.join("cli-triage.tree.txt");
    let out = command(&demo_exe)
        .arg("--db")
        .arg(tmp.join("cli.sqlite"))
        .args(["--replay", "triage-board", "--export-oui"])
        .arg(&cli_oui)
        .arg("--export-app")
        .arg(&cli_app)
        .arg("--dump-tree")
        .arg(&cli_tree)
        .output()
        .unwrap();
    let cli_program = oui::parse(&std::fs::read_to_string(&cli_oui).unwrap_or_default()).program;
    r.check(
        "CLI --replay triage-board --export-oui --export-app --dump-tree: exit 0, same program, same tree",
        out.status.success()
            && Some(&cli_program)
                == std::fs::read_to_string(tmp.join("triage-board.oui")).ok().map(|t| oui::parse(&t).program).as_ref()
            && cli_app.join("src/tools.rs").is_file()
            && std::fs::read_to_string(&cli_tree).ok().as_ref() == references.get("triage-board"),
        String::from_utf8_lossy(&out.stderr)
            .lines()
            .filter(|l| !l.contains("EGL") && !l.contains("ccessib"))
            .collect::<Vec<_>>()
            .join(" | "),
    );
    let bad = command(&demo_exe)
        .arg("--db")
        .arg(tmp.join("cli.sqlite"))
        .args(["--replay", "no-such-recording"])
        .output()
        .unwrap();
    r.check(
        "CLI --replay with an unknown id fails with a message",
        !bad.status.success() && !bad.stderr.is_empty(),
        "",
    );
    let triage_tools = std::fs::read_to_string(cli_app.join("src/tools.rs")).unwrap_or_default();
    r.check(
        "triage app: close_issue (destructive-looking) is registered with ToolOptions::destructive(); queries are query-only",
        triage_tools.contains("\"close_issue\",\n        sync_tool(|call| close_issue(CloseIssueArgs::from_json(&call.args))),\n        ToolOptions::default().destructive(),")
            && triage_tools.contains("\"update_issue\",\n        sync_tool(|call| update_issue(UpdateIssueArgs::from_json(&call.args))),\n        ToolOptions::default().mutations_only(),")
            && triage_tools.contains("\"list_issues\",\n        sync_tool(|call| list_issues(ListIssuesArgs::from_json(&call.args))),\n        ToolOptions::default().queries_only(),")
            && !triage_tools.contains("todo!"),
        "",
    );

    // An adversarial program through the same generator.
    let adversarial_app = tmp.join("adversarial-app");
    let options = AppOptions {
        name: "adversarial-app".into(),
        title: ADVERSARIAL_TITLE.into(),
        sdk: SdkDependency::Path(repo.join("crates/openui-gtk")),
        header: None,
    };
    let _ = app::write(&adversarial_app, ADVERSARIAL, &options);

    // 4. Build and run the generated projects.
    let cargo = option_env!("CARGO").unwrap_or("cargo");
    let lock = repo.join("Cargo.lock");
    for (label, dir, title, program) in [
        ("inventory restock", &inventory_app, "Inventory: Restock board".to_string(), None),
        ("triage board", &cli_app, "Triage: Triage queue".to_string(), Some(cli_program.clone())),
        ("adversarial", &adversarial_app, ADVERSARIAL_TITLE.to_string(), Some(ADVERSARIAL.to_string())),
    ] {
        let name = package_name(dir);
        // The repository's lockfile pins the same dependency versions (cargo drops the rest),
        // so the build reuses this target directory's compiled dependencies.
        let _ = std::fs::copy(&lock, dir.join("Cargo.lock"));
        let start = Instant::now();
        let build = Command::new("nice")
            .args(["-n", "10", cargo, "build", "--offline", "--quiet"])
            .current_dir(dir)
            .env("CARGO_TARGET_DIR", &target_dir)
            .output()
            .unwrap();
        let secs = start.elapsed().as_secs_f64();
        let stderr = String::from_utf8_lossy(&build.stderr).to_string();
        r.check(
            &format!("{label} app: cargo build --offline of the generated project succeeds with no warnings"),
            build.status.success() && !stderr.contains("warning"),
            format!("{secs:.1} s{}", if stderr.is_empty() { String::new() } else { format!(": {stderr}") }),
        );
        let exe = bin_dir.join(&name);
        let check = command(&exe).arg("--check").output();
        let s = check.as_ref().map(|o| summary(&o.stdout)).unwrap_or(Value::Null);
        let program_len = program.as_ref().map(|p| json!(p.len()));
        r.check(
            &format!("{label} app --check: window mapped with its title, root widget is the OpenUiView, root component Col, every tool registered (no error diagnostics)"),
            check.as_ref().is_ok_and(|o| o.status.success())
                && s["window"] == json!(title)
                && s["mapped"] == json!(true)
                && s["root_widget_is_view"] == json!(true)
                && s["root_component"] == json!("Col")
                && s["mounted_widgets"].as_u64().is_some_and(|n| n >= 3)
                && s["errors"] == json!([])
                && program_len.is_none_or(|l| s["program_bytes"] == l),
            s.to_string(),
        );
        // A real window for a few seconds.
        let mut child = command(&exe).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_secs(3));
        let found = Command::new("xdotool")
            .args(["search", "--onlyvisible", "--name", &format!("^{}$", regex_escape(&title))])
            .output()
            .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
            .unwrap_or(false);
        let alive = matches!(child.try_wait(), Ok(None));
        let _ = child.kill();
        let _ = child.wait();
        r.check(
            &format!("{label} app runs for 3 s with a visible window of that title (xdotool)"),
            found && alive,
            format!("window found {found}, still running {alive}"),
        );
        let _ = std::fs::remove_file(&exe);
    }

    let _ = std::fs::remove_dir_all(&tmp);
    let passed = r.0.iter().filter(|c| c.1).count();
    let failed = r.0.len() - passed;
    let doc = json!({
        "suite": "export-gtk", "passed": passed, "failed": failed, "skipped": 0,
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "note": "round trip compares render trees with no host tools on either side (queries on their declared defaults); generated apps built offline against this checkout",
        "checks": r.0.iter().map(|(n, ok, d)| json!({"check": n, "status": if *ok {"PASS"} else {"FAIL"}, "detail": d})).collect::<Vec<_>>(),
    });
    let root = std::env::var("OPENUI_REPO_ROOT").map(PathBuf::from).unwrap_or(repo);
    std::fs::write(
        root.join("artifacts/test-results/export-gtk.json"),
        serde_json::to_string_pretty(&doc).unwrap() + "\n",
    )
    .unwrap();
    println!("export-gtk: {passed} passed, {failed} failed");
    if failed > 0 {
        std::process::exit(1);
    }
}
