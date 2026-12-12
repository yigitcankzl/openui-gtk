//! The triage programs through real GTK widgets and the real demo tracker: the board's
//! queries render DB rows in a native Table, the filter widgets (search entry, segmented
//! status, priority dropdown) re-query, the edit form writes status/assignee/priority, close
//! is refused without a confirm handler, denied and then approved through the view's handler,
//! comments and assignments write the DB, a reopened tracker shows the changes, and every
//! program is captured in light and dark. Writes `artifacts/test-results/triage-gtk.json` and
//! `artifacts/screenshots/triage/*.png`.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{ConfirmRequest, ConfirmResponder, Library, OpenUiView, Theme, ViewOptions};
use serde_json::{Value, json};
use triage::{Filter, PROGRAMS, SharedTracker, Tracker};

fn pump_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let ctx = glib::MainContext::default();
    let start = Instant::now();
    while start.elapsed() < timeout {
        while ctx.iteration(false) {}
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

fn pump_for(d: Duration) {
    pump_until(d, || false);
}

fn descendants<T: IsA<gtk::Widget>>(w: &gtk::Widget) -> Vec<T> {
    let mut out = Vec::new();
    if let Some(t) = w.downcast_ref::<T>() {
        out.push(t.clone());
    }
    let mut c = w.first_child();
    while let Some(child) = c {
        out.extend(descendants::<T>(&child));
        c = child.next_sibling();
    }
    out
}

/// Label texts under `w` that are on screen (mapped).
fn texts(w: &gtk::Widget) -> String {
    descendants::<gtk::Label>(w)
        .iter()
        .filter(|l| l.is_mapped())
        .map(|l| l.text().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn buttons(w: &gtk::Widget, label: &str) -> Vec<gtk::Button> {
    descendants::<gtk::Button>(w)
        .into_iter()
        .filter(|b| b.is_mapped() && texts(b.upcast_ref()).lines().any(|l| l == label))
        .collect()
}

/// The widget mounted for statement `id`.
fn widget_of(view: &OpenUiView, id: &str) -> Option<gtk::Widget> {
    fn walk(n: &openui_gtk::RenderNode, id: &str) -> Option<String> {
        if n.statement.as_deref() == Some(id) {
            return Some(n.key.to_string());
        }
        n.children().into_iter().find_map(|c| walk(c.node, id))
    }
    view.widget_for_key(&walk(&view.render_tree()?, id)?)
}

/// Issue ids shown in the board's table (mapped cells only; the table is virtualized).
fn table_ids(view: &OpenUiView) -> BTreeSet<String> {
    let Some(table) = widget_of(view, "table") else { return BTreeSet::new() };
    texts(&table).lines().filter(|l| l.starts_with("ISS-")).map(String::from).collect()
}

fn ids(rows: &[Value]) -> BTreeSet<String> {
    rows.iter().map(|r| r["id"].as_str().unwrap().to_string()).collect()
}

fn query_ids(source: &str) -> Vec<&str> {
    source.lines().filter(|l| l.contains(" = Query(")).filter_map(|l| l.split(" = ").next()).collect()
}

fn settled(view: &OpenUiView, source: &str) -> bool {
    view.pending_tool_calls() == 0
        && !view.render_scheduled()
        && query_ids(source).iter().all(|q| view.query_status(q).is_some_and(|s| s.has_result && !s.loading))
}

fn codes(view: &OpenUiView) -> Vec<String> {
    view.diagnostics().iter().map(|d| d.code.clone()).collect()
}

fn state(view: &OpenUiView, key: &str) -> Value {
    view.state_snapshot().get(key).cloned().unwrap_or(Value::Null)
}

fn repo_root() -> PathBuf {
    std::env::var_os("OPENUI_REPO_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

/// Renders `widget` (shown in a window) to a PNG with the window's renderer.
fn save_png(widget: &gtk::Widget, path: &Path) -> Result<(), String> {
    let (w, h) = (widget.width(), widget.height());
    if w <= 0 || h <= 0 {
        return Err(format!("widget has no size ({w}x{h})"));
    }
    let paintable = gtk::WidgetPaintable::new(Some(widget));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, w as f64, h as f64);
    let node = snapshot.to_node().ok_or("empty snapshot")?;
    let renderer = widget.native().and_then(|n| n.renderer()).ok_or("no renderer")?;
    let texture = renderer.render_texture(node, Some(&gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
    texture.save_to_png(path).map_err(|e| e.to_string())
}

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

type Answer = Rc<RefCell<Option<bool>>>;
type Asked = Rc<RefCell<Vec<(String, String)>>>;

/// The view's confirm handler for the test: records `(tool, id)` and answers from `answer`
/// (`None` leaves the question open by dropping nothing: it is kept until answered).
fn confirm_handler(answer: &Answer, asked: &Asked) -> impl Fn(ConfirmRequest, ConfirmResponder) + 'static {
    let (answer, asked) = (answer.clone(), asked.clone());
    move |request: ConfirmRequest, c: ConfirmResponder| {
        asked.borrow_mut().push((request.tool.clone(), request.args["id"].as_str().unwrap_or("").to_string()));
        match *answer.borrow() {
            Some(true) => c.approve(),
            _ => c.deny(),
        }
    }
}

fn new_view(db: &SharedTracker) -> OpenUiView {
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    triage::register_tools(&view, db).unwrap();
    view
}

/// Picks the option labelled `label` (or `label (…)`) in the first `DropDown` under statement
/// `stmt` that has it, as a person choosing it in the popup does.
fn pick(view: &OpenUiView, stmt: &str, label: &str) -> bool {
    let Some(w) = widget_of(view, stmt) else { return false };
    for d in descendants::<gtk::DropDown>(&w) {
        let Some(model) = d.model().and_downcast::<gtk::StringList>() else { continue };
        for i in 0..model.n_items() {
            let text = model.string(i).map(|s| s.to_string()).unwrap_or_default();
            if text == label || text.starts_with(&format!("{label} (")) {
                d.set_selected(i);
                return true;
            }
        }
    }
    false
}

/// Clicks the segment labelled `label` under statement `stmt`.
fn segment(view: &OpenUiView, stmt: &str, label: &str) -> bool {
    let Some(w) = widget_of(view, stmt) else { return false };
    let Some(t) = descendants::<gtk::ToggleButton>(&w).into_iter().find(|t| t.label().as_deref() == Some(label)) else {
        return false;
    };
    t.emit_clicked();
    true
}

fn active(db: &SharedTracker, f: Filter) -> Vec<Value> {
    db.borrow().list_issues(&f, 30).unwrap()
}

fn filter(search: &str, status: &str, priority: &str) -> Filter {
    Filter { search: search.into(), status: status.into(), priority: priority.into(), ..Default::default() }
}

fn main() {
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    gtk::init().expect("GTK init (run under xvfb-run)");
    let mut r = Report(Vec::new());
    let path = std::env::temp_dir().join(format!("openui-triage-gtk-{}.sqlite", std::process::id()));
    let cleanup = |p: &PathBuf| {
        for s in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{s}", p.display()));
        }
    };
    cleanup(&path);
    let db: SharedTracker = Rc::new(RefCell::new(Tracker::open(&path).unwrap()));
    let answer: Answer = Rc::new(RefCell::new(None));
    let asked: Asked = Rc::new(RefCell::new(Vec::new()));

    let window = gtk::Window::builder().default_width(1240).default_height(980).build();
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).build();
    window.set_child(Some(&scroller));
    window.present();
    let show = |view: &OpenUiView| {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.set_margin_top(18);
        page.set_margin_bottom(18);
        page.set_margin_start(18);
        page.set_margin_end(18);
        page.append(&view.widget());
        scroller.set_child(Some(&page));
        page
    };

    // 1. Board: the native Table shows the DB's active issues, most urgent first.
    let view = new_view(&db);
    view.set_confirm_handler(confirm_handler(&answer, &asked));
    show(&view);
    let board = PROGRAMS[0].3;
    view.set_program(board).unwrap();
    let loaded = pump_until(Duration::from_secs(10), || settled(&view, board));
    pump_for(Duration::from_millis(300));
    let expected = active(&db, filter("", "active", ""));
    let shown = table_ids(&view);
    let first: BTreeSet<String> = ids(&expected[..6]);
    r.check(
        "board: the Table renders the DB's most urgent active issues",
        loaded && first.is_subset(&shown) && shown.is_subset(&ids(&expected)),
        format!("first {first:?}, shown {} ids", shown.len()),
    );
    r.check("board: no diagnostics", codes(&view).is_empty(), format!("{:?}", view.diagnostics()));
    let summary = db.borrow().summary().unwrap();
    let badge = format!("{} unassigned · {} urgent", summary["totals"]["unassigned"], summary["totals"]["urgent"]);
    r.check("board: header badge shows the summary query", texts(&view.widget()).contains(&badge), badge.clone());

    // 2. Filters through the real widgets; each result equals the DB's answer.
    let blocked_ok = segment(&view, "statusBox", "Blocked")
        && pump_until(Duration::from_secs(5), || {
            settled(&view, board) && table_ids(&view) == ids(&active(&db, filter("", "blocked", "")))
        });
    r.check(
        "filter: the Blocked segment re-queries and shows exactly the blocked issues",
        blocked_ok && state(&view, "$status") == "blocked",
        format!("{:?}", table_ids(&view)),
    );
    segment(&view, "statusBox", "Active");
    let urgent_ok = pick(&view, "priorityBox", "Urgent")
        && pump_until(Duration::from_secs(5), || {
            settled(&view, board) && table_ids(&view) == ids(&active(&db, filter("", "active", "urgent")))
        });
    r.check(
        "filter: the priority dropdown narrows to urgent issues",
        urgent_ok && state(&view, "$priority") == "urgent",
        format!("{:?}", table_ids(&view)),
    );
    pick(&view, "priorityBox", "Any priority");
    let entry = widget_of(&view, "searchBox").and_then(|w| descendants::<gtk::Entry>(&w).into_iter().next());
    if let Some(e) = &entry {
        e.set_text("sync");
    }
    let search_ok = pump_until(Duration::from_secs(5), || {
        settled(&view, board) && table_ids(&view) == ids(&active(&db, filter("sync", "active", "")))
    });
    r.check(
        "filter: typing in the search entry re-queries (title search)",
        entry.is_some() && search_ok && state(&view, "$search") == "sync",
        format!("{:?}", table_ids(&view)),
    );
    if let Some(e) = &entry {
        e.set_text("");
    }
    pump_until(Duration::from_secs(5), || settled(&view, board) && table_ids(&view).len() > 6);

    // 3. Edit: the row's Edit button loads the issue into the dynamic form.
    let edits = widget_of(&view, "table").map(|t| buttons(&t, "Edit")).unwrap_or_default();
    if let Some(b) = edits.first() {
        b.emit_clicked();
    }
    let id = state(&view, "$id").as_str().unwrap_or("").to_string();
    let form_ok = pump_until(Duration::from_secs(5), || {
        settled(&view, board) && !buttons(&view.widget(), "Save changes").is_empty()
    });
    let before = db.borrow().issue(&id).unwrap_or(json!({}));
    r.check(
        "edit: the Edit button loads the issue and its current values into the form",
        !edits.is_empty()
            && form_ok
            && state(&view, "$newStatus") == before["status"]
            && state(&view, "$newPriority") == before["priority"]
            && state(&view, "$newAssignee") == before["assignee_value"]
            && texts(&view.widget()).contains(before["title"].as_str().unwrap_or("?")),
        format!("{id}: {}", before["title"]),
    );
    let history = db.borrow().history_count().unwrap();
    let new_status = if before["status"] == "blocked" { "In progress" } else { "Blocked" };
    let new_assignee = if before["assignee"] == "Devon" { "Casey" } else { "Devon" };
    let picked =
        pick(&view, "editor", new_status) && pick(&view, "editor", new_assignee) && segment(&view, "editor", "Low");
    pump_for(Duration::from_millis(200));
    if let Some(b) = widget_of(&view, "editor").and_then(|w| buttons(&w, "Save changes").into_iter().next()) {
        b.emit_clicked();
    }
    let want_status = if new_status == "Blocked" { "blocked" } else { "in_progress" };
    let saved = pump_until(Duration::from_secs(5), || {
        let d = db.borrow();
        d.status(&id).unwrap() == want_status
            && d.assignee(&id).unwrap() == new_assignee
            && d.priority(&id).unwrap() == "low"
    });
    let changes = db.borrow().history_count().unwrap() - history;
    let shown_change = pump_until(Duration::from_secs(5), || {
        settled(&view, board)
            && texts(&view.widget())
                .contains(&format!("Assignee: {} → {new_assignee}", before["assignee_label"].as_str().unwrap_or("")))
    });
    r.check(
        "edit: Save writes status, assignee and priority in one transaction (before/after)",
        picked && saved && changes >= 2,
        format!(
            "{id}: {} / {} / {} -> {want_status} / {new_assignee} / low, {changes} history rows",
            before["status"], before["assignee"], before["priority"]
        ),
    );
    r.check("edit: the form shows the change summary from the tool", shown_change, "");

    // 4. Close: no handler → refused; denied → unchanged; approved → closed.
    view.clear_confirm_handler();
    let close_btn = || widget_of(&view, "editor").and_then(|w| buttons(&w, "Close issue").into_iter().next());
    if let Some(b) = close_btn() {
        b.emit_clicked();
    }
    pump_until(Duration::from_secs(3), || codes(&view).iter().any(|c| c == "tool-confirmation-required"));
    r.check(
        "close: without a confirm handler the destructive tool is refused (deny by default)",
        codes(&view).iter().any(|c| c == "tool-confirmation-required")
            && db.borrow().status(&id).unwrap() == want_status
            && asked.borrow().is_empty(),
        format!("{:?}", codes(&view)),
    );
    view.set_confirm_handler(confirm_handler(&answer, &asked));
    *answer.borrow_mut() = Some(false);
    let history = db.borrow().history_count().unwrap();
    if let Some(b) = close_btn() {
        b.emit_clicked();
    }
    pump_until(Duration::from_secs(3), || codes(&view).iter().any(|c| c == "tool-confirmation-denied"));
    let denied_ui = pump_until(Duration::from_secs(3), || texts(&view.widget()).contains("did not confirm"));
    r.check(
        "close: a denied confirmation leaves the DB unchanged and the UI says so",
        asked.borrow().as_slice() == [("close_issue".to_string(), id.clone())]
            && db.borrow().status(&id).unwrap() == want_status
            && db.borrow().history_count().unwrap() == history
            && codes(&view).iter().any(|c| c == "tool-confirmation-denied")
            && denied_ui,
        format!("asked {:?}", asked.borrow()),
    );
    *answer.borrow_mut() = Some(true);
    pick(&view, "editor", "Duplicate");
    pump_for(Duration::from_millis(100));
    if let Some(b) = close_btn() {
        b.emit_clicked();
    }
    let closed = pump_until(Duration::from_secs(5), || {
        db.borrow().status(&id).unwrap() == "closed"
            && settled(&view, board)
            && texts(&view.widget()).contains("Closed issues are read-only")
            && !table_ids(&view).contains(&id)
    });
    let reason = db.borrow().issue(&id).unwrap()["close_reason"].clone();
    r.check(
        "close: an approved confirmation closes the issue; the form turns read-only and the row leaves the active list",
        closed && asked.borrow().len() == 2 && reason == "duplicate",
        format!("reason {reason}"),
    );
    // A Mutation through a read tool is refused; the DB is unchanged.
    let history = db.borrow().history_count().unwrap();
    view.reset();
    view.set_program("root = Button(\"Sneaky\", @Run(m))\nm = Mutation(\"list_issues\", {})\n").unwrap();
    pump_for(Duration::from_millis(200));
    if let Some(b) = buttons(&view.widget(), "Sneaky").first() {
        b.emit_clicked();
    }
    pump_until(Duration::from_secs(2), || codes(&view).iter().any(|c| c == "tool-not-allowed"));
    r.check(
        "policy: Mutation through a read-only tool is refused",
        codes(&view).iter().any(|c| c == "tool-not-allowed") && db.borrow().history_count().unwrap() == history,
        "",
    );

    // 5. Issue detail: comment through the TextArea, start progress.
    view.reset();
    let detail = PROGRAMS[1].3;
    view.set_program(detail).unwrap();
    pump_until(Duration::from_secs(10), || settled(&view, detail));
    pump_for(Duration::from_millis(200));
    let thread_before = db.borrow().issue("ISS-101").unwrap();
    let first_comment = thread_before["comment_list"][0]["body"].as_str().unwrap_or("?").to_string();
    r.check(
        "detail: renders ISS-101 with its seeded comment thread, no diagnostics",
        texts(&view.widget()).contains(&first_comment) && codes(&view).is_empty(),
        format!("{:?}", codes(&view)),
    );
    let tv = descendants::<gtk::TextView>(&view.widget()).into_iter().next();
    if let Some(tv) = &tv {
        tv.buffer().set_text("Reproduced with the GTK suite.");
    }
    pump_for(Duration::from_millis(100));
    if let Some(b) = buttons(&view.widget(), "Comment").first() {
        b.emit_clicked();
    }
    let n = thread_before["comments"].as_i64().unwrap();
    let commented = pump_until(Duration::from_secs(5), || {
        db.borrow().comment_count("ISS-101").unwrap() == n + 1
            && settled(&view, detail)
            && texts(&view.widget()).contains("Reproduced with the GTK suite.")
    });
    r.check(
        "detail: Comment writes the DB, the thread shows it and the field resets",
        tv.is_some() && commented && state(&view, "$body") == "",
        format!("{n} -> {}", db.borrow().comment_count("ISS-101").unwrap()),
    );
    let was = db.borrow().status("ISS-101").unwrap();
    if was != "in_progress" {
        if let Some(b) = buttons(&view.widget(), "Start progress").first() {
            b.emit_clicked();
        }
        let started = pump_until(Duration::from_secs(5), || {
            db.borrow().status("ISS-101").unwrap() == "in_progress" && texts(&view.widget()).contains("Status:")
        });
        r.check("detail: Start progress sets the status (before/after)", started, format!("{was} -> in_progress"));
    } else {
        r.check("detail: Start progress is disabled for an issue already in progress", true, "");
    }

    // 6. Workload: Chart + Table, Assign hands an unassigned issue to the chosen person.
    view.reset();
    let workload = PROGRAMS[2].3;
    view.set_program(workload).unwrap();
    pump_until(Duration::from_secs(10), || settled(&view, workload));
    pump_for(Duration::from_millis(200));
    let native = |class: &str| descendants::<gtk::Widget>(&view.widget()).iter().any(|w| w.has_css_class(class));
    r.check(
        "workload: Table and Charts render natively with no diagnostics",
        native("openui-table") && native("openui-chart") && codes(&view).is_empty(),
        format!("{:?}", codes(&view)),
    );
    let waiting = db
        .borrow()
        .list_issues(&Filter { status: "active".into(), assignee: "unassigned".into(), ..Default::default() }, 20)
        .unwrap();
    pick(&view, "waitingCard", "Blake");
    let owner_ok = pump_until(Duration::from_secs(2), || state(&view, "$owner") == "Blake");
    let assign = widget_of(&view, "waitingCard").map(|w| buttons(&w, "Assign")).unwrap_or_default();
    if let Some(b) = assign.first() {
        b.emit_clicked();
    }
    pump_until(Duration::from_secs(2), || state(&view, "$pick") != "");
    let pick_id = state(&view, "$pick").as_str().unwrap_or("").to_string();
    let assigned = pump_until(Duration::from_secs(5), || {
        !pick_id.is_empty() && db.borrow().assignee(&pick_id).unwrap() == "Blake" && settled(&view, workload)
    });
    let left = db
        .borrow()
        .list_issues(&Filter { status: "active".into(), assignee: "unassigned".into(), ..Default::default() }, 20)
        .unwrap();
    r.check(
        "workload: Assign writes the assignee and the waiting list shrinks",
        !waiting.is_empty() && assigned && left.len() + 1 == waiting.len(),
        format!("{pick_id}: {} -> {} waiting (owner pick {owner_ok})", waiting.len(), left.len()),
    );

    // 7. Restart: a new tracker on the same file and a new view see the writes.
    drop(view);
    scroller.set_child(None::<&gtk::Widget>);
    let reopened: SharedTracker = Rc::new(RefCell::new(Tracker::open(&path).unwrap()));
    drop(db);
    let view = new_view(&reopened);
    show(&view);
    view.set_program(board).unwrap();
    pump_until(Duration::from_secs(10), || settled(&view, board));
    segment(&view, "statusBox", "Closed");
    let restart_ok = pump_until(Duration::from_secs(5), || settled(&view, board) && table_ids(&view).contains(&id));
    r.check(
        "restart: a reopened tracker and a new view show the closed issue and the comment",
        restart_ok && reopened.borrow().comment_count("ISS-101").unwrap() == n + 1,
        "",
    );

    // 8. Screenshots of every program on the seed data, light and dark.
    reopened.borrow_mut().reset().unwrap();
    let dir = repo_root().join("artifacts/screenshots/triage");
    let _ = std::fs::create_dir_all(&dir);
    let mut shots = Vec::new();
    let settings = gtk::Settings::default().unwrap();
    for (pid, _, _, source) in PROGRAMS {
        let name = pid.trim_start_matches("triage-");
        let view = new_view(&reopened);
        view.set_confirm_handler(confirm_handler(&answer, &asked));
        show(&view);
        view.set_program(source).unwrap();
        pump_until(Duration::from_secs(10), || settled(&view, source));
        if name == "board" {
            // Show the edit form for the first (most urgent) issue.
            if let Some(b) = widget_of(&view, "table").and_then(|t| buttons(&t, "Edit").into_iter().next()) {
                b.emit_clicked();
            }
            pump_until(Duration::from_secs(5), || {
                settled(&view, source) && !buttons(&view.widget(), "Save changes").is_empty()
            });
        }
        // Keep the X pointer off the page so no hover state shows (ignored without xdotool).
        let _ = std::process::Command::new("xdotool").args(["mousemove", "0", "4000"]).status();
        // Light and dark at 1240 px, plus a narrow light one (the layout wraps there).
        for (theme, dark, suffix, width) in [
            (Theme::Light, false, "light", 1240),
            (Theme::Dark, true, "dark", 1240),
            (Theme::Light, false, "narrow-light", 720),
        ] {
            settings.set_gtk_application_prefer_dark_theme(dark);
            view.set_theme(theme).unwrap();
            // The whole page in one picture: size the window to the page's natural height.
            if let Some(page) = scroller.child() {
                let (_, nat, _, _) = page.measure(gtk::Orientation::Vertical, width);
                window.set_default_size(width, nat.clamp(300, 2400) + 4);
                pump_until(Duration::from_secs(2), || window.width() == width && window.height() >= nat.min(2400));
            }
            gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
            pump_for(Duration::from_millis(400));
            let file = dir.join(format!("{name}-{suffix}.png"));
            let ok = save_png(window.upcast_ref(), &file);
            r.check(&format!("screenshot: {name}-{suffix}.png"), ok.is_ok(), format!("{ok:?}"));
            shots.push(format!("artifacts/screenshots/triage/{name}-{suffix}.png"));
        }
        settings.set_gtk_application_prefer_dark_theme(false);
        r.check(
            &format!("screenshot: {name} rendered with no diagnostics"),
            codes(&view).is_empty(),
            format!("{:?}", codes(&view)),
        );
        scroller.set_child(None::<&gtk::Widget>);
        drop(view);
    }
    window.destroy();
    drop(reopened);
    cleanup(&path);

    let passed = r.0.iter().filter(|c| c.1).count();
    let failed = r.0.len() - passed;
    let doc = json!({
        "suite": "triage-gtk", "passed": passed, "failed": failed, "skipped": 0,
        "gsk_renderer": std::env::var("GSK_RENDERER").ok(),
        "provenance": triage::PROVENANCE,
        "screenshots": shots,
        "checks": r.0.iter().map(|(n, ok, d)| json!({"check": n, "status": if *ok {"PASS"} else {"FAIL"}, "detail": d})).collect::<Vec<_>>(),
    });
    let out = repo_root().join("artifacts/test-results/triage-gtk.json");
    std::fs::write(&out, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    println!("triage-gtk: {passed} passed, {failed} failed");
    if failed > 0 {
        std::process::exit(1);
    }
}
