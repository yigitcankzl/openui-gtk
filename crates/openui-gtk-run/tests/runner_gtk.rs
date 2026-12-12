//! The runner under Xvfb: tools the program calls but the runner does not provide render fine
//! and fail with a clear `tool-not-provided` diagnostic and banner (no crash), the binary's
//! `--dump-tree`, `--desktop` (temp XDG dir only) and argument errors.
//! Writes `artifacts/test-results/runner-gtk.json`.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use gtk::prelude::*;
use openui_gtk_run::{oui, runner};
use serde_json::{Value, json};

const PROGRAM: &str = r#"root = Col([Title("Stock"), Text("Items: " + items.count), Button("Restock", Action([@Run(save)])), outcome, Text(other.label)])
items = Query("list_items", {limit: 5}, {count: 0, rows: []})
save = Mutation("restock_item", {sku: "A-1", quantity: 5})
outcome = save.status == "error" ? Text(save.error, "sm", "danger") : Caption("Not run yet")
$t = "computed_tool"
other = Query($t, {}, {label: "computed name"})
"#;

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

fn walk(w: &gtk::Widget, f: &mut dyn FnMut(&gtk::Widget)) {
    f(w);
    let mut c = w.first_child();
    while let Some(k) = c {
        walk(&k, f);
        c = k.next_sibling();
    }
}

fn labels(w: &gtk::Widget) -> Vec<String> {
    let mut out = Vec::new();
    walk(w, &mut |w| {
        if let Some(l) = w.downcast_ref::<gtk::Label>()
            && l.is_mapped()
        {
            out.push(l.text().to_string());
        }
    });
    out
}

/// A child process environment without the session bus (GtkApplication would otherwise wait
/// for desktop portals that a headless session does not have).
fn command(exe: &str) -> Command {
    let mut c = Command::new(exe);
    c.env_remove("DBUS_SESSION_BUS_ADDRESS");
    c
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    gtk::init().expect("gtk init (run under xvfb-run)");
    let mut r = Report(Vec::new());

    // In process: the runner surface.
    let run = runner::build(PROGRAM);
    let window = gtk::Window::builder().default_width(900).default_height(600).child(&run.root).build();
    window.present();
    let settled = runner::settle(&run.view, Duration::from_secs(10));
    let shown = labels(&run.root);
    r.check(
        "renders with no tool provided: the query's declared defaults are shown",
        settled && shown.iter().any(|t| t == "Items: 0") && shown.iter().any(|t| t == "Stock"),
        format!("{shown:?}"),
    );
    let diags = run.view.diagnostics();
    let not_provided: Vec<_> = diags.iter().filter(|d| d.code == runner::NOT_PROVIDED).collect();
    r.check(
        "a query to a missing tool records a tool-not-provided diagnostic naming the tool",
        not_provided.iter().any(|d| d.message.contains("\"list_items\" is not provided by this host")),
        format!("{:?}", diags.iter().map(|d| (&d.code, &d.message)).collect::<Vec<_>>()),
    );
    r.check(
        "a tool with a computed name is refused by the SDK (tool-not-registered) and named too",
        diags.iter().any(|d| d.code == "tool-not-registered")
            && run.missing_tools().contains(&"computed_tool".to_string()),
        format!("{:?}", run.missing_tools()),
    );
    r.check(
        "the banner is visible and names the missing query tools",
        run.banner_visible()
            && run.banner.text().contains("Not provided by this host: list_items")
            && run.banner.text().contains("computed_tool"),
        run.banner.text().to_string(),
    );
    r.check(
        "the mutation is not called before the user acts",
        !run.missing_tools().contains(&"restock_item".to_string()),
        "",
    );
    let mut button = None;
    walk(&run.root, &mut |w| {
        if let Some(b) = w.downcast_ref::<gtk::Button>()
            && (b.label().as_deref() == Some("Restock") || labels(w).iter().any(|t| t == "Restock"))
        {
            button = Some(b.clone());
        }
    });
    if let Some(b) = &button {
        b.emit_clicked();
    }
    runner::settle(&run.view, Duration::from_secs(10));
    let shown = labels(&run.root);
    r.check(
        "clicking a button whose mutation is missing shows the not-provided error in the screen (no crash)",
        button.is_some()
            && shown.iter().any(|t| t.contains("\"restock_item\" is not provided by this host"))
            && run.missing_tools().contains(&"restock_item".to_string())
            && run.banner.text().contains("restock_item"),
        format!("{shown:?}"),
    );
    window.destroy();

    // The binary.
    let exe = env!("CARGO_BIN_EXE_openui-gtk-run");
    let tmp = std::env::temp_dir().join(format!("openui-runner-gtk-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("stock screen.oui");
    let header = oui::Header { title: Some("Stock \"screen\"".into()), ..Default::default() };
    std::fs::write(&file, oui::write(PROGRAM, Some(&header))).unwrap();
    let tree = tmp.join("tree.txt");
    let out = command(exe).arg("--dump-tree").arg(&tree).arg(&file).output().unwrap();
    let summary: Value =
        String::from_utf8_lossy(&out.stdout).lines().find_map(|l| serde_json::from_str(l).ok()).unwrap_or(Value::Null);
    r.check(
        "openui-gtk-run --dump-tree: exit 0, settled, mapped, title from the header, missing tools listed",
        out.status.success()
            && summary["settled"] == json!(true)
            && summary["mapped"] == json!(true)
            && summary["title"] == json!("Stock \"screen\"")
            && summary["root_component"] == json!("Col")
            && summary["missing_tools"].as_array().is_some_and(|a| a.contains(&json!("list_items")))
            && std::fs::read_to_string(&tree).is_ok_and(|t| t.contains("component: \"Col\"")),
        summary.to_string(),
    );
    let xdg = tmp.join("xdg data");
    let out = command(exe)
        .arg("--desktop")
        .arg(&file)
        .env("XDG_DATA_HOME", &xdg)
        .env("HOME", tmp.join("home"))
        .output()
        .unwrap();
    let launcher = xdg.join("applications/openui-gtk-run-stock-screen.desktop");
    let text = std::fs::read_to_string(&launcher).unwrap_or_default();
    r.check(
        "openui-gtk-run --desktop writes a launcher into $XDG_DATA_HOME/applications only (quoted Exec)",
        out.status.success()
            && text.contains("[Desktop Entry]")
            && text.contains("Name=Stock \"screen\"")
            && text.contains(&format!("Exec=\"{}\" \"{}\"", exe, file.display()))
            && !tmp.join("home").exists(),
        text.clone(),
    );
    let out = command(exe).arg("--no-such-flag").output().unwrap();
    let missing = command(exe).arg(tmp.join("missing.oui")).output().unwrap();
    r.check(
        "bad arguments and unreadable files exit with code 2 and a message",
        out.status.code() == Some(2) && missing.status.code() == Some(2) && !missing.stderr.is_empty(),
        "",
    );
    let _ = std::fs::remove_dir_all(&tmp);

    let passed = r.0.iter().filter(|c| c.1).count();
    let failed = r.0.len() - passed;
    let doc = json!({
        "suite": "runner-gtk", "passed": passed, "failed": failed, "skipped": 0,
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "checks": r.0.iter().map(|(n, ok, d)| json!({"check": n, "status": if *ok {"PASS"} else {"FAIL"}, "detail": d})).collect::<Vec<_>>(),
    });
    let root = std::env::var("OPENUI_REPO_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    std::fs::write(
        root.join("artifacts/test-results/runner-gtk.json"),
        serde_json::to_string_pretty(&doc).unwrap() + "\n",
    )
    .unwrap();
    println!("runner-gtk: {passed} passed, {failed} failed");
    if failed > 0 {
        std::process::exit(1);
    }
}
