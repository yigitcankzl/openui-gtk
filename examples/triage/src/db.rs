//! The demo issue tracker: a SQLite file with synthetic, seeded data.
//!
//! Schema: `issues` (one row per issue; status, priority and the close reason are CHECK
//! constraints), `comments` and `history` (an append-only log of field changes). Every write
//! runs in one transaction that changes the issue and appends its history or comment row, so a
//! failure leaves both untouched.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};

/// Product areas in seed order (also the `Select` options of the authored programs).
pub const AREAS: &[&str] = &["Editor", "Sync", "Accounts", "Search", "Docs"];
/// Synthetic team members issues can be assigned to.
pub const PEOPLE: &[&str] = &["Avery", "Blake", "Casey", "Devon", "Emery"];
/// Statuses an open issue can have; `closed` is only reachable through [`Tracker::close`].
pub const OPEN_STATUSES: &[&str] = &["new", "triaged", "in_progress", "blocked"];
/// Priorities, most urgent first.
pub const PRIORITIES: &[&str] = &["urgent", "high", "normal", "low"];
/// Reasons accepted by [`Tracker::close`].
pub const CLOSE_REASONS: &[&str] = &["fixed", "duplicate", "wont_fix", "cannot_reproduce"];
/// The author of comments written through the tools.
pub const COMMENT_AUTHOR: &str = "You (demo)";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS issues (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    area TEXT NOT NULL,
    priority TEXT NOT NULL CHECK (priority IN ('urgent', 'high', 'normal', 'low')),
    status TEXT NOT NULL CHECK (status IN ('new', 'triaged', 'in_progress', 'blocked', 'closed')),
    assignee TEXT NOT NULL DEFAULT '',
    reporter TEXT NOT NULL,
    created TEXT NOT NULL,
    updated TEXT NOT NULL,
    close_reason TEXT NOT NULL DEFAULT '',
    CHECK ((status = 'closed') = (close_reason != ''))
);
CREATE TABLE IF NOT EXISTS comments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    issue_id TEXT NOT NULL REFERENCES issues(id),
    author TEXT NOT NULL,
    body TEXT NOT NULL CHECK (length(body) BETWEEN 1 AND 500),
    at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    issue_id TEXT NOT NULL REFERENCES issues(id),
    field TEXT NOT NULL,
    old TEXT NOT NULL,
    new TEXT NOT NULL,
    at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

const COLUMNS: &str = "i.id, i.title, i.area, i.priority, i.status, i.assignee, i.reporter, i.created, i.updated, \
     i.close_reason, (SELECT COUNT(*) FROM comments c WHERE c.issue_id = i.id)";

/// A failure the tools report to the program (and so to people).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbError {
    /// `not-found`, `invalid`, `conflict` or `storage`.
    pub code: &'static str,
    pub message: String,
}

impl DbError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::new("storage", e.to_string())
    }
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

pub type DbResult<T> = Result<T, DbError>;

/// Filters of `list_issues`. Empty or `all` means no filter.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Matches the title or the id, case-insensitive.
    pub search: String,
    /// `active` (default: everything not closed), `all`, or one status.
    pub status: String,
    /// One priority.
    pub priority: String,
    /// `unassigned` or a person.
    pub assignee: String,
    /// One area.
    pub area: String,
}

/// One issue row as read from the database.
#[derive(Debug, Clone)]
struct Issue {
    id: String,
    title: String,
    area: String,
    priority: String,
    status: String,
    assignee: String,
    reporter: String,
    created: String,
    updated: String,
    close_reason: String,
    comments: i64,
}

impl Issue {
    fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Issue {
            id: r.get(0)?,
            title: r.get(1)?,
            area: r.get(2)?,
            priority: r.get(3)?,
            status: r.get(4)?,
            assignee: r.get(5)?,
            reporter: r.get(6)?,
            created: r.get(7)?,
            updated: r.get(8)?,
            close_reason: r.get(9)?,
            comments: r.get(10)?,
        })
    }

    fn to_json(&self) -> Value {
        let (priority_label, priority_tone) = priority_style(&self.priority);
        let (status_label, status_tone) = status_style(&self.status);
        json!({
            "found": true,
            "id": self.id, "title": self.title, "area": self.area,
            "priority": self.priority, "priority_label": priority_label, "priority_tone": priority_tone,
            "status": self.status, "status_label": status_label, "status_tone": status_tone,
            "assignee": self.assignee,
            "assignee_value": if self.assignee.is_empty() { "unassigned" } else { self.assignee.as_str() },
            "assignee_label": if self.assignee.is_empty() { "Unassigned" } else { self.assignee.as_str() },
            "reporter": self.reporter, "created": self.created, "updated": self.updated,
            "opened_label": short_date(&self.created), "updated_label": short_date(&self.updated),
            "close_reason": self.close_reason, "close_reason_label": reason_label(&self.close_reason),
            "comments": self.comments,
        })
    }
}

/// The open demo tracker.
pub struct Tracker {
    conn: Connection,
    path: PathBuf,
}

impl std::fmt::Debug for Tracker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tracker").field("path", &self.path).finish()
    }
}

/// `$XDG_DATA_HOME/openui-gtk/triage-demo.sqlite` (or `~/.local/share/...`).
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("openui-gtk").join("triage-demo.sqlite")
}

impl Tracker {
    /// Opens (creating and seeding when new) the demo tracker at `path`.
    pub fn open(path: &Path) -> DbResult<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| DbError::new("storage", e.to_string()))?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        conn.execute_batch(SCHEMA)?;
        let mut t = Tracker { conn, path: path.to_path_buf() };
        let seeded: Option<String> =
            t.conn.query_row("SELECT value FROM meta WHERE key = 'seeded'", [], |r| r.get(0)).optional()?;
        if seeded.is_none() {
            t.reset()?;
        }
        Ok(t)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Drops every row and writes the seed data again (only this demo file is touched).
    pub fn reset(&mut self) -> DbResult<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM history", [])?;
        tx.execute("DELETE FROM comments", [])?;
        tx.execute("DELETE FROM issues", [])?;
        tx.execute("DELETE FROM sqlite_sequence WHERE name IN ('history', 'comments')", []).ok();
        let (issues, comments) = seed();
        for i in &issues {
            tx.execute(
                "INSERT INTO issues (id, title, area, priority, status, assignee, reporter, created, updated, close_reason)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9)",
                params![i.id, i.title, i.area, i.priority, i.status, i.assignee, i.reporter, i.created, i.close_reason],
            )?;
        }
        for (issue, author, body, at) in &comments {
            tx.execute(
                "INSERT INTO comments (issue_id, author, body, at) VALUES (?1, ?2, ?3, ?4)",
                params![issue, author, body, at],
            )?;
        }
        tx.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('seeded', 'v1')", [])?;
        tx.commit()?;
        Ok(())
    }

    fn all(&self) -> DbResult<Vec<Issue>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {COLUMNS} FROM issues i"))?;
        let rows = stmt.query_map([], Issue::from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn get(tx: &Connection, id: &str) -> DbResult<Issue> {
        tx.query_row(&format!("SELECT {COLUMNS} FROM issues i WHERE i.id = ?1"), [id], Issue::from_row)
            .optional()?
            .ok_or_else(|| DbError::new("not-found", format!("No issue {id}.")))
    }

    /// Issues matching `filter`: most urgent first, then new and blocked before the rest.
    pub fn list_issues(&self, filter: &Filter, limit: usize) -> DbResult<Vec<Value>> {
        let search = filter.search.trim().to_lowercase();
        let any = |s: &str| s.trim().is_empty() || s.eq_ignore_ascii_case("all");
        let mut rows: Vec<Issue> = self
            .all()?
            .into_iter()
            .filter(|i| match filter.status.trim() {
                "" | "active" => i.status != "closed",
                "all" => true,
                s => i.status == s,
            })
            .filter(|i| any(&filter.priority) || i.priority == filter.priority.trim())
            .filter(|i| match filter.assignee.trim() {
                a if any(a) => true,
                "unassigned" => i.assignee.is_empty(),
                a => i.assignee.eq_ignore_ascii_case(a),
            })
            .filter(|i| any(&filter.area) || i.area.eq_ignore_ascii_case(filter.area.trim()))
            .filter(|i| {
                search.is_empty() || i.title.to_lowercase().contains(&search) || i.id.to_lowercase().contains(&search)
            })
            .collect();
        rows.sort_by_key(|i| (rank(PRIORITIES, &i.priority), status_rank(&i.status), i.id.clone()));
        Ok(rows.iter().take(limit).map(Issue::to_json).collect())
    }

    /// One issue with its comments and change history. An empty id gives `{found: false}`
    /// (nothing picked yet), so a program can show a placeholder without an error.
    pub fn issue(&self, id: &str) -> DbResult<Value> {
        if id.trim().is_empty() {
            return Ok(json!({"found": false, "id": "", "title": "", "comment_list": [], "history": []}));
        }
        let mut v = Self::get(&self.conn, id)?.to_json();
        let mut stmt = self.conn.prepare("SELECT author, body, at FROM comments WHERE issue_id = ?1 ORDER BY id")?;
        let comments: Vec<Value> = stmt
            .query_map([id], |r| {
                let at: String = r.get(2)?;
                Ok(json!({"author": r.get::<_, String>(0)?, "body": r.get::<_, String>(1)?, "at_label": short_date(&at), "at": at}))
            })?
            .collect::<Result<_, _>>()?;
        let mut stmt = self
            .conn
            .prepare("SELECT field, old, new, at FROM history WHERE issue_id = ?1 ORDER BY id DESC LIMIT 8")?;
        let history: Vec<Value> = stmt
            .query_map([id], |r| {
                let (field, old, new, at): (String, String, String, String) =
                    (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
                Ok(json!({"field": field, "old": old, "new": new, "at_label": short_date(&at), "at": at,
                          "text": change_text(&field, &old, &new)}))
            })?
            .collect::<Result<_, _>>()?;
        v["comment_list"] = json!(comments);
        v["history"] = json!(history);
        Ok(v)
    }

    /// Counts per status and priority, workload per person, and totals.
    pub fn summary(&self) -> DbResult<Value> {
        let all = self.all()?;
        let active: Vec<&Issue> = all.iter().filter(|i| i.status != "closed").collect();
        let count = |f: &dyn Fn(&Issue) -> bool| all.iter().filter(|i| f(i)).count();
        let statuses: Vec<Value> = OPEN_STATUSES
            .iter()
            .chain(["closed"].iter())
            .map(|s| json!({"status": s, "label": status_style(s).0, "count": count(&|i: &Issue| i.status == *s)}))
            .collect();
        let priorities: Vec<Value> = PRIORITIES
            .iter()
            .map(|p| {
                json!({"priority": p, "label": priority_style(p).0,
                       "count": active.iter().filter(|i| i.priority == *p).count()})
            })
            .collect();
        // `assignee` is the stored value ("" = unassigned), `value` the Select option value.
        let person = |assignee: &str, value: &str, name: &str| {
            let mine: Vec<&&Issue> = active.iter().filter(|i| i.assignee == assignee).collect();
            let urgent = mine.iter().filter(|i| i.priority == "urgent" || i.priority == "high").count();
            // Chart series keys are shown in the legend, so they read as labels.
            json!({"value": value, "name": name, "label": format!("{name} ({} open)", mine.len()),
                   "open": mine.len(), "Urgent or high": urgent, "Normal or low": mine.len() - urgent})
        };
        let people: Vec<Value> = PEOPLE.iter().map(|p| person(p, p, p)).collect();
        let mut workload = people.clone();
        workload.push(person("", "unassigned", "Unassigned"));
        Ok(json!({
            "statuses": statuses,
            "priorities": priorities,
            "people": people,
            "workload": workload,
            "totals": {
                "active": active.len(),
                "new": active.iter().filter(|i| i.status == "new").count(),
                "blocked": active.iter().filter(|i| i.status == "blocked").count(),
                "unassigned": active.iter().filter(|i| i.assignee.is_empty()).count(),
                "urgent": active.iter().filter(|i| i.priority == "urgent").count(),
                "closed": all.len() - active.len(),
            },
        }))
    }

    /// Changes status, assignee and/or priority of an open issue in one transaction; `None`
    /// or an empty string keeps a field, assignee `unassigned` clears it. Each changed field
    /// appends a history row. Closing goes through [`Tracker::close`] only.
    pub fn update_issue(
        &mut self,
        id: &str,
        status: Option<&str>,
        assignee: Option<&str>,
        priority: Option<&str>,
    ) -> DbResult<Value> {
        let keep = |v: Option<&str>| v.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let (status, assignee, priority) = (keep(status), keep(assignee), keep(priority));
        if status.as_deref() == Some("closed") {
            return Err(DbError::new("invalid", "Use close_issue to close an issue."));
        }
        if let Some(s) = &status
            && !OPEN_STATUSES.contains(&s.as_str())
        {
            return Err(DbError::new("invalid", format!("Unknown status {s}.")));
        }
        if let Some(p) = &priority
            && !PRIORITIES.contains(&p.as_str())
        {
            return Err(DbError::new("invalid", format!("Unknown priority {p}.")));
        }
        let assignee = match assignee.as_deref() {
            None => None,
            Some("unassigned") => Some(String::new()),
            Some(a) => match PEOPLE.iter().find(|p| p.eq_ignore_ascii_case(a)) {
                Some(p) => Some(p.to_string()),
                None => return Err(DbError::new("invalid", format!("{a} is not on the team."))),
            },
        };
        let tx = self.conn.transaction()?;
        let before = Self::get(&tx, id)?;
        if before.status == "closed" {
            return Err(DbError::new("conflict", format!("{id} is closed; it cannot be edited.")));
        }
        let mut changes = Vec::new();
        for (field, old, new) in [
            ("status", &before.status, status),
            ("assignee", &before.assignee, assignee),
            ("priority", &before.priority, priority),
        ] {
            if let Some(new) = new
                && &new != old
            {
                tx.execute(&format!("UPDATE issues SET {field} = ?1 WHERE id = ?2"), params![new, id])?;
                record(&tx, id, field, old, &new)?;
                changes.push(change_text(field, old, &new));
            }
        }
        if !changes.is_empty() {
            touch(&tx, id)?;
        }
        let after = Self::get(&tx, id)?;
        tx.commit()?;
        let mut v = after.to_json();
        v["changes"] = json!(changes.len());
        v["change_text"] = json!(if changes.is_empty() { "Nothing changed.".to_string() } else { changes.join("; ") });
        Ok(v)
    }

    /// Adds a comment (1-500 characters after trimming) by [`COMMENT_AUTHOR`].
    pub fn add_comment(&mut self, id: &str, body: &str) -> DbResult<Value> {
        let body = body.trim();
        if body.is_empty() || body.chars().count() > 500 {
            return Err(DbError::new("invalid", "A comment needs 1 to 500 characters."));
        }
        let tx = self.conn.transaction()?;
        Self::get(&tx, id)?;
        tx.execute(
            "INSERT INTO comments (issue_id, author, body) VALUES (?1, ?2, ?3)",
            params![id, COMMENT_AUTHOR, body],
        )?;
        let comment_id = tx.last_insert_rowid();
        touch(&tx, id)?;
        let after = Self::get(&tx, id)?;
        tx.commit()?;
        Ok(json!({"id": id, "title": after.title, "comment_id": comment_id, "comments": after.comments}))
    }

    /// Closes an open issue with a reason (destructive; the tool asks the user first).
    pub fn close(&mut self, id: &str, reason: &str) -> DbResult<Value> {
        if !CLOSE_REASONS.contains(&reason) {
            return Err(DbError::new("invalid", format!("Unknown close reason {reason}.")));
        }
        let tx = self.conn.transaction()?;
        let before = Self::get(&tx, id)?;
        if before.status == "closed" {
            return Err(DbError::new("conflict", format!("{id} is already closed.")));
        }
        tx.execute("UPDATE issues SET status = 'closed', close_reason = ?1 WHERE id = ?2", params![reason, id])?;
        record(&tx, id, "status", &before.status, "closed")?;
        touch(&tx, id)?;
        tx.commit()?;
        Ok(json!({"id": id, "title": before.title, "reason": reason, "reason_label": reason_label(reason),
                  "was": status_style(&before.status).0}))
    }

    /// `status` of one issue (tests and assertions).
    pub fn status(&self, id: &str) -> DbResult<String> {
        Ok(Self::get(&self.conn, id)?.status)
    }

    /// `assignee` of one issue, empty when unassigned (tests and assertions).
    pub fn assignee(&self, id: &str) -> DbResult<String> {
        Ok(Self::get(&self.conn, id)?.assignee)
    }

    /// `priority` of one issue (tests and assertions).
    pub fn priority(&self, id: &str) -> DbResult<String> {
        Ok(Self::get(&self.conn, id)?.priority)
    }

    /// Number of comments on one issue (tests and assertions).
    pub fn comment_count(&self, id: &str) -> DbResult<i64> {
        Ok(Self::get(&self.conn, id)?.comments)
    }

    /// Number of history rows (tests: a failed write must not add one).
    pub fn history_count(&self) -> DbResult<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))?)
    }
}

fn record(tx: &Transaction<'_>, id: &str, field: &str, old: &str, new: &str) -> DbResult<()> {
    tx.execute(
        "INSERT INTO history (issue_id, field, old, new) VALUES (?1, ?2, ?3, ?4)",
        params![id, field, old, new],
    )?;
    Ok(())
}

fn touch(tx: &Transaction<'_>, id: &str) -> DbResult<()> {
    tx.execute("UPDATE issues SET updated = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1", [id])?;
    Ok(())
}

fn rank(list: &[&str], v: &str) -> usize {
    list.iter().position(|x| *x == v).unwrap_or(list.len())
}

fn status_rank(s: &str) -> usize {
    rank(&["new", "blocked", "triaged", "in_progress", "closed"], s)
}

/// `(label, Badge color)` of a status.
pub fn status_style(s: &str) -> (&'static str, &'static str) {
    match s {
        "new" => ("New", "info"),
        "triaged" => ("Triaged", "purple"),
        "in_progress" => ("In progress", "success"),
        "blocked" => ("Blocked", "warning"),
        "closed" => ("Closed", "neutral"),
        _ => ("Unknown", "neutral"),
    }
}

/// `(label, Badge color)` of a priority.
pub fn priority_style(p: &str) -> (&'static str, &'static str) {
    match p {
        "urgent" => ("Urgent", "danger"),
        "high" => ("High", "warning"),
        "normal" => ("Normal", "info"),
        "low" => ("Low", "neutral"),
        _ => ("Unknown", "neutral"),
    }
}

fn reason_label(r: &str) -> &'static str {
    match r {
        "fixed" => "Fixed",
        "duplicate" => "Duplicate",
        "wont_fix" => "Won't fix",
        "cannot_reproduce" => "Cannot reproduce",
        _ => "",
    }
}

fn value_label(field: &str, v: &str) -> String {
    match field {
        "status" => status_style(v).0.to_string(),
        "priority" => priority_style(v).0.to_string(),
        "assignee" if v.is_empty() => "Unassigned".to_string(),
        _ => v.to_string(),
    }
}

fn change_text(field: &str, old: &str, new: &str) -> String {
    let name = match field {
        "status" => "Status",
        "assignee" => "Assignee",
        "priority" => "Priority",
        other => other,
    };
    format!("{name}: {} → {}", value_label(field, old), value_label(field, new))
}

/// `2026-11-03T09:15:00Z` → `Nov 3`.
fn short_date(iso: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = iso.get(5..7).and_then(|m| m.parse::<usize>().ok()).filter(|m| (1..=12).contains(m));
    let day = iso.get(8..10).and_then(|d| d.parse::<u32>().ok());
    match (month, day) {
        (Some(m), Some(d)) => format!("{} {d}", MONTHS[m - 1]),
        _ => iso.to_string(),
    }
}

struct SeedIssue {
    id: String,
    title: &'static str,
    area: &'static str,
    priority: &'static str,
    status: &'static str,
    assignee: &'static str,
    reporter: &'static str,
    created: String,
    close_reason: &'static str,
}

type SeedComment = (String, &'static str, &'static str, String);

/// 30 synthetic issues of a fictional notes app, with a fixed generator for priority, status
/// and assignee, plus a few comment threads (no real product, company or person data).
fn seed() -> (Vec<SeedIssue>, Vec<SeedComment>) {
    const TITLES: &[(&str, &[&str])] = &[
        (
            "Editor",
            &[
                "Undo skips the last pasted block",
                "Checklist items lose indentation on save",
                "Cursor jumps to the top after inserting a table",
                "Code block language picker is cut off",
                "Spell check underlines words inside links",
                "Dark theme: selection color is unreadable",
            ],
        ),
        (
            "Sync",
            &[
                "Notes edited offline come back as duplicates",
                "Sync spinner never stops after a conflict",
                "Large attachments time out on slow networks",
                "Deleted notebooks reappear after a restart",
                "Conflict copy has no hint which device wrote it",
                "Battery drain while the app is idle in the background",
            ],
        ),
        (
            "Accounts",
            &[
                "Password reset link expires too early",
                "Two-factor prompt shows twice on sign-in",
                "Display name with an emoji breaks the avatar",
                "Sign-out does not clear the local cache",
                "Team invite email lands without a subject",
                "Session ends while typing a long note",
            ],
        ),
        (
            "Search",
            &[
                "Search ignores text inside attachments",
                "Typing fast drops the last character of the query",
                "Results do not highlight matches in titles",
                "Tag filter forgets its value after a search",
                "Accented letters do not match plain ones",
                "Empty search shows a blank page instead of recent notes",
            ],
        ),
        (
            "Docs",
            &[
                "Keyboard shortcut list is out of date",
                "Import guide misses the Markdown folder layout",
                "Screenshots in the sharing guide show the old toolbar",
                "Offline mode is not explained anywhere",
                "API reference links to a removed page",
                "Getting started video has no captions",
            ],
        ),
    ];
    const REPORTERS: &[&str] = &["Support", "Avery", "Blake", "Casey", "Devon", "Emery", "Beta tester"];
    let mut state: u64 = 0x7a1a_9e00_5eed_0042;
    let mut next = |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    let mut issues = Vec::new();
    let mut n = 101;
    for (area, titles) in TITLES {
        for title in *titles {
            let priority = ["urgent", "high", "high", "normal", "normal", "normal", "low", "low"][next(8) as usize];
            let status = ["new", "new", "new", "triaged", "triaged", "in_progress", "in_progress", "blocked", "closed"]
                [next(9) as usize];
            let assignee = if status == "new" && next(3) > 0 { "" } else { PEOPLE[next(PEOPLE.len() as u64) as usize] };
            issues.push(SeedIssue {
                id: format!("ISS-{n}"),
                title,
                area,
                priority,
                status,
                assignee,
                reporter: REPORTERS[next(REPORTERS.len() as u64) as usize],
                created: format!("2026-11-{:02}T{:02}:{:02}:00Z", 1 + next(28), 8 + next(10), next(60)),
                close_reason: if status == "closed" { ["fixed", "duplicate"][next(2) as usize] } else { "" },
            });
            n += 1;
        }
    }
    const THREADS: &[&[(&str, &str)]] = &[
        &[
            ("Support", "Three customers reported this today, all on the desktop app."),
            ("Casey", "I can reproduce it: paste two blocks, then press Ctrl+Z once."),
        ],
        &[("Beta tester", "Happens every time I switch notebooks while offline.")],
        &[
            ("Devon", "Blocked on the storage migration; the fix needs the new schema."),
            ("Avery", "Migration is planned for the next sprint."),
        ],
        &[("Emery", "The old page moved to the reference section; we need a redirect.")],
    ];
    let mut comments = Vec::new();
    for (t, thread) in THREADS.iter().enumerate() {
        let issue = &issues[t * 7];
        for (k, (author, body)) in thread.iter().enumerate() {
            let day = issue.created.get(8..10).and_then(|d| d.parse::<u32>().ok()).unwrap_or(1).min(27) + 1;
            comments.push((issue.id.clone(), *author, *body, format!("2026-11-{day:02}T1{k}:30:00Z")));
        }
    }
    (issues, comments)
}
