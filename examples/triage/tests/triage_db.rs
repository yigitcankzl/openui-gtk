//! The demo tracker without GTK: seed, filters, transactions, persistence, reset scope.

use std::path::PathBuf;

use triage::{Filter, Tracker};

/// A temp database path removed (with its WAL files) on drop.
struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("openui-triage-{}-{name}.sqlite", std::process::id()));
        let t = TempDb(p);
        t.remove();
        t
    }

    fn remove(&self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        self.remove();
    }
}

fn filter(search: &str, status: &str, priority: &str, assignee: &str, area: &str) -> Filter {
    Filter {
        search: search.into(),
        status: status.into(),
        priority: priority.into(),
        assignee: assignee.into(),
        area: area.into(),
    }
}

fn all() -> Filter {
    filter("", "all", "", "", "")
}

#[test]
fn seed_is_deterministic_and_has_work_to_triage() {
    let (a, b) = (TempDb::new("seed-a"), TempDb::new("seed-b"));
    let x = Tracker::open(&a.0).unwrap().list_issues(&all(), 100).unwrap();
    let y = Tracker::open(&b.0).unwrap().list_issues(&all(), 100).unwrap();
    assert_eq!(x, y);
    assert_eq!(x.len(), 30);
    let count = |f: &dyn Fn(&serde_json::Value) -> bool| x.iter().filter(|r| f(r)).count();
    assert!(count(&|r| r["status"] == "new") >= 4, "a triage demo needs new issues");
    assert!(count(&|r| r["assignee"] == "") >= 3, "and unassigned ones");
    assert!(count(&|r| r["status"] == "closed") >= 1, "and closed ones");
    assert!(count(&|r| r["priority"] == "urgent") >= 1, "and urgent ones");
    assert!(x.iter().any(|r| r["id"] == "ISS-101" && r["title"] == "Undo skips the last pasted block"));
    // The seed's own close reasons satisfy the schema's CHECK (closed <=> reason).
    assert!(x.iter().all(|r| (r["status"] == "closed") == (r["close_reason"] != "")));
}

#[test]
fn filters_search_status_priority_assignee_area() {
    let t = TempDb::new("filters");
    let db = Tracker::open(&t.0).unwrap();
    let f = |search: &str, status: &str, priority: &str, assignee: &str, area: &str| {
        db.list_issues(&filter(search, status, priority, assignee, area), 100).unwrap()
    };
    let active = f("", "active", "", "", "");
    assert!(!active.is_empty() && active.iter().all(|r| r["status"] != "closed"));
    assert_eq!(f("", "", "", "", "").len(), active.len(), "empty status means active");
    let closed = f("", "closed", "", "", "");
    assert_eq!(active.len() + closed.len(), 30);
    let undo = f("undo", "all", "", "", "");
    assert_eq!(undo.len(), 1);
    assert_eq!(undo[0]["id"], "ISS-101");
    assert_eq!(f("iss-10", "all", "", "", "").len(), 9, "id search is case-insensitive (ISS-101..109)");
    assert!(f("", "all", "urgent", "", "").iter().all(|r| r["priority"] == "urgent"));
    assert!(f("", "all", "", "unassigned", "").iter().all(|r| r["assignee"] == ""));
    assert!(f("", "all", "", "casey", "").iter().all(|r| r["assignee"] == "Casey"));
    let docs = f("", "all", "", "", "Docs");
    assert_eq!(docs.len(), 6);
    assert!(docs.iter().all(|r| r["area"] == "Docs"));
    // Most urgent first.
    let rank = |p: &str| ["urgent", "high", "normal", "low"].iter().position(|x| *x == p).unwrap();
    let ranks: Vec<usize> = active.iter().map(|r| rank(r["priority"].as_str().unwrap())).collect();
    assert!(ranks.windows(2).all(|w| w[0] <= w[1]), "{ranks:?}");
}

#[test]
fn update_before_after_history_in_one_transaction() {
    let t = TempDb::new("update");
    let mut db = Tracker::open(&t.0).unwrap();
    let open = db.list_issues(&filter("", "active", "", "", ""), 100).unwrap();
    let id = open[0]["id"].as_str().unwrap().to_string();
    let before = (db.status(&id).unwrap(), db.assignee(&id).unwrap(), db.priority(&id).unwrap());
    let history = db.history_count().unwrap();
    let new_status = if before.0 == "blocked" { "triaged" } else { "blocked" };
    let new_assignee = if before.1 == "Emery" { "Devon" } else { "Emery" };
    let r = db.update_issue(&id, Some(new_status), Some(new_assignee), Some("low")).unwrap();
    let changed = 2 + usize::from(before.2 != "low");
    assert_eq!(r["changes"], changed);
    assert_eq!(
        (db.status(&id).unwrap(), db.assignee(&id).unwrap(), db.priority(&id).unwrap()),
        (new_status.to_string(), new_assignee.to_string(), "low".to_string())
    );
    assert_eq!(db.history_count().unwrap(), history + changed as i64);
    assert!(r["change_text"].as_str().unwrap().contains("Assignee: "));
    // Empty or missing fields keep the value; "unassigned" clears the assignee.
    let r = db.update_issue(&id, Some(""), None, Some("")).unwrap();
    assert_eq!((r["changes"].as_i64(), r["change_text"].as_str()), (Some(0), Some("Nothing changed.")));
    db.update_issue(&id, None, Some("unassigned"), None).unwrap();
    assert_eq!(db.assignee(&id).unwrap(), "");
    let history = db.history_count().unwrap();

    // Invalid writes change nothing.
    let errs = [
        db.update_issue(&id, Some("closed"), None, None).unwrap_err().code,
        db.update_issue(&id, Some("done"), None, None).unwrap_err().code,
        db.update_issue(&id, None, Some("Mallory"), None).unwrap_err().code,
        db.update_issue(&id, None, None, Some("p0")).unwrap_err().code,
        db.update_issue("ISS-999", Some("triaged"), None, None).unwrap_err().code,
    ];
    assert_eq!(errs, ["invalid", "invalid", "invalid", "invalid", "not-found"]);
    assert_eq!(db.history_count().unwrap(), history);
    assert_eq!(db.assignee(&id).unwrap(), "");
}

#[test]
fn comments_and_close() {
    let t = TempDb::new("close");
    let mut db = Tracker::open(&t.0).unwrap();
    let id = db.list_issues(&filter("", "active", "", "", ""), 1).unwrap()[0]["id"].as_str().unwrap().to_string();
    let n = db.comment_count(&id).unwrap();
    let r = db.add_comment(&id, "  Reproduced on build 42.  ").unwrap();
    assert_eq!(r["comments"], n + 1);
    let detail = db.issue(&id).unwrap();
    let last = detail["comment_list"].as_array().unwrap().last().unwrap().clone();
    assert_eq!((last["author"].as_str(), last["body"].as_str()), (Some("You (demo)"), Some("Reproduced on build 42.")));
    assert_eq!(db.add_comment(&id, "   ").unwrap_err().code, "invalid");
    assert_eq!(db.add_comment(&id, &"x".repeat(501)).unwrap_err().code, "invalid");
    assert_eq!(db.comment_count(&id).unwrap(), n + 1);

    assert_eq!(db.close(&id, "because").unwrap_err().code, "invalid");
    assert_ne!(db.status(&id).unwrap(), "closed");
    let r = db.close(&id, "duplicate").unwrap();
    assert_eq!(r["reason_label"], "Duplicate");
    assert_eq!(db.status(&id).unwrap(), "closed");
    assert_eq!(db.issue(&id).unwrap()["history"][0]["new"], "closed");
    assert_eq!(db.close(&id, "fixed").unwrap_err().code, "conflict");
    assert_eq!(db.update_issue(&id, Some("triaged"), None, None).unwrap_err().code, "conflict");
    assert!(db.list_issues(&filter("", "active", "", "", ""), 100).unwrap().iter().all(|r| r["id"] != id.as_str()));
    // Nothing picked yet is not an error.
    assert_eq!(db.issue("").unwrap()["found"], false);
    assert_eq!(db.issue("ISS-999").unwrap_err().code, "not-found");
}

#[test]
fn changes_persist_across_restart_and_reset_touches_only_the_demo_file() {
    let t = TempDb::new("persist");
    let other = TempDb::new("persist-other");
    std::fs::write(&other.0, b"not the demo tracker").unwrap();
    let seeded;
    {
        let mut db = Tracker::open(&t.0).unwrap();
        seeded = db.issue("ISS-110").unwrap();
        db.update_issue("ISS-110", Some("in_progress"), Some("Blake"), Some("urgent")).unwrap();
        db.add_comment("ISS-110", "Persisted?").unwrap();
        db.close("ISS-111", "wont_fix").ok();
    }
    {
        let mut db = Tracker::open(&t.0).unwrap();
        let after = db.issue("ISS-110").unwrap();
        assert_eq!(
            (after["status"].as_str(), after["assignee"].as_str(), after["priority"].as_str()),
            (Some("in_progress"), Some("Blake"), Some("urgent")),
            "restart keeps the update"
        );
        assert_eq!(after["comments"], seeded["comments"].as_i64().unwrap() + 1);
        assert_eq!(db.status("ISS-111").unwrap(), "closed");
        db.reset().unwrap();
        let reset = db.issue("ISS-110").unwrap();
        assert_eq!(
            (&reset["status"], &reset["assignee"], &reset["priority"], &reset["comments"]),
            (&seeded["status"], &seeded["assignee"], &seeded["priority"], &seeded["comments"]),
            "reset restores the seed"
        );
        assert_eq!(db.history_count().unwrap(), 0);
    }
    assert_eq!(std::fs::read(&other.0).unwrap(), b"not the demo tracker");
    let db = Tracker::open(&t.0).unwrap();
    assert_eq!(db.issue("ISS-110").unwrap()["status"], seeded["status"], "reset persisted");
}

#[test]
fn summary_totals_match_issues() {
    let t = TempDb::new("summary");
    let db = Tracker::open(&t.0).unwrap();
    let s = db.summary().unwrap();
    let active = db.list_issues(&filter("", "active", "", "", ""), 100).unwrap();
    assert_eq!(s["totals"]["active"], active.len());
    assert_eq!(s["totals"]["active"].as_u64().unwrap() + s["totals"]["closed"].as_u64().unwrap(), 30);
    let open: u64 = s["workload"].as_array().unwrap().iter().map(|p| p["open"].as_u64().unwrap()).sum();
    assert_eq!(open as usize, active.len(), "workload covers every active issue, unassigned included");
    assert_eq!(s["people"].as_array().unwrap().len(), 5);
    let by_status: u64 = s["statuses"].as_array().unwrap().iter().map(|p| p["count"].as_u64().unwrap()).sum();
    assert_eq!(by_status, 30);
}

#[test]
fn confirmation_text_names_the_issue() {
    let (heading, body, approve) =
        triage::confirmation_text("close_issue", &serde_json::json!({"id": "ISS-104", "reason": "duplicate"})).unwrap();
    assert_eq!(heading, "Close ISS-104?");
    assert!(body.contains("a duplicate"));
    assert_eq!(approve, "Close issue");
    assert!(triage::confirmation_text("update_issue", &serde_json::json!({})).is_none());
}
