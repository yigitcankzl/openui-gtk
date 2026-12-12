//! The demo warehouse database: a SQLite file with synthetic, seeded data.
//!
//! Schema: `items` (one row per SKU; `on_hand >= 0` is a CHECK constraint) and `movements`
//! (an append-only log of stock changes). Every write runs in one transaction that updates the
//! item and appends its movement, so a failure leaves both untouched.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

/// Categories in seed order (also the `Select` options of the authored programs).
pub const CATEGORIES: &[&str] = &["Fasteners", "Electrical", "Plumbing", "Safety", "Tools"];

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS items (
    sku TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    category TEXT NOT NULL,
    location TEXT NOT NULL,
    on_hand INTEGER NOT NULL CHECK (on_hand >= 0),
    reorder_level INTEGER NOT NULL CHECK (reorder_level >= 0),
    unit_cost REAL NOT NULL,
    supplier TEXT NOT NULL,
    discontinued INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS movements (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    sku TEXT NOT NULL REFERENCES items(sku),
    delta INTEGER NOT NULL,
    reason TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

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

/// Filters of `list_items`.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Matches name or SKU, case-insensitive.
    pub search: String,
    /// A category, or empty / `all`.
    pub category: String,
    /// `all`, `low` (at or below the reorder level), `out` (zero) or `ok`.
    pub status: String,
    pub include_discontinued: bool,
}

/// The open demo database.
pub struct Inventory {
    conn: Connection,
    path: PathBuf,
}

impl std::fmt::Debug for Inventory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inventory").field("path", &self.path).finish()
    }
}

/// `$XDG_DATA_HOME/openui-gtk/inventory-demo.sqlite` (or `~/.local/share/...`).
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("openui-gtk").join("inventory-demo.sqlite")
}

impl Inventory {
    /// Opens (creating and seeding when new) the demo database at `path`.
    pub fn open(path: &Path) -> DbResult<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| DbError::new("storage", e.to_string()))?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        conn.execute_batch(SCHEMA)?;
        let mut inv = Inventory { conn, path: path.to_path_buf() };
        let seeded: Option<String> =
            inv.conn.query_row("SELECT value FROM meta WHERE key = 'seeded'", [], |r| r.get(0)).optional()?;
        if seeded.is_none() {
            inv.reset()?;
        }
        Ok(inv)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Drops every row and writes the seed data again (only this demo file is touched).
    pub fn reset(&mut self) -> DbResult<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM movements", [])?;
        tx.execute("DELETE FROM items", [])?;
        tx.execute("DELETE FROM sqlite_sequence WHERE name = 'movements'", []).ok();
        for item in seed_items() {
            tx.execute(
                "INSERT INTO items (sku, name, category, location, on_hand, reorder_level, unit_cost, supplier)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    item.sku,
                    item.name,
                    item.category,
                    item.location,
                    item.on_hand,
                    item.reorder,
                    item.cost,
                    item.supplier
                ],
            )?;
            tx.execute(
                "INSERT INTO movements (sku, delta, reason, at) VALUES (?1, ?2, 'seed', '2026-12-01T08:00:00Z')",
                params![item.sku, item.on_hand],
            )?;
        }
        tx.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('seeded', 'v1')", [])?;
        tx.commit()?;
        Ok(())
    }

    /// Items matching `filter`, lowest stock ratio first.
    pub fn list_items(&self, filter: &Filter, limit: usize) -> DbResult<Vec<Value>> {
        let mut stmt = self.conn.prepare(
            "SELECT sku, name, category, location, on_hand, reorder_level, unit_cost, supplier, discontinued
             FROM items ORDER BY (CAST(on_hand AS REAL) / MAX(reorder_level, 1)), name",
        )?;
        let search = filter.search.trim().to_lowercase();
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, f64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)? != 0,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (sku, name, category, location, on_hand, reorder, cost, supplier, discontinued) = row?;
            if discontinued && !filter.include_discontinued {
                continue;
            }
            if !search.is_empty() && !name.to_lowercase().contains(&search) && !sku.to_lowercase().contains(&search) {
                continue;
            }
            let cat = filter.category.trim();
            if !cat.is_empty() && !cat.eq_ignore_ascii_case("all") && !cat.eq_ignore_ascii_case(&category) {
                continue;
            }
            let status = status_of(on_hand, reorder, discontinued);
            let keep = match filter.status.as_str() {
                "low" => status == "low" || status == "out",
                "out" => status == "out",
                "ok" => status == "ok",
                _ => true,
            };
            if !keep {
                continue;
            }
            out.push(item_json(&sku, &name, &category, &location, on_hand, reorder, cost, &supplier, status));
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    /// One item by SKU.
    pub fn item(&self, sku: &str) -> DbResult<Value> {
        let row = self
            .conn
            .query_row(
                "SELECT sku, name, category, location, on_hand, reorder_level, unit_cost, supplier, discontinued
                 FROM items WHERE sku = ?1",
                [sku],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, f64>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, i64>(8)? != 0,
                    ))
                },
            )
            .optional()?;
        let Some((sku, name, category, location, on_hand, reorder, cost, supplier, discontinued)) = row else {
            return Err(DbError::new("not-found", format!("No item with SKU {sku}.")));
        };
        let status = status_of(on_hand, reorder, discontinued);
        Ok(item_json(&sku, &name, &category, &location, on_hand, reorder, cost, &supplier, status))
    }

    /// Units, items and low-stock counts per category (active items only).
    pub fn summary(&self) -> DbResult<Value> {
        let mut stmt = self.conn.prepare(
            "SELECT category, SUM(on_hand), COUNT(*), SUM(CASE WHEN on_hand <= reorder_level THEN 1 ELSE 0 END),
                    SUM(on_hand * unit_cost)
             FROM items WHERE discontinued = 0 GROUP BY category",
        )?;
        let mut rows: Vec<(String, i64, i64, i64, f64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
            .collect::<Result<_, _>>()?;
        rows.sort_by_key(|r| CATEGORIES.iter().position(|c| *c == r.0).unwrap_or(usize::MAX));
        let (mut units, mut items, mut low, mut value) = (0, 0, 0, 0.0);
        let categories: Vec<Value> = rows
            .iter()
            .map(|(c, u, n, l, v)| {
                units += u;
                items += n;
                low += l;
                value += v;
                json!({"category": c, "units": u, "items": n, "low": l, "value": (v * 100.0).round() / 100.0,
                       "value_label": money(*v)})
            })
            .collect();
        let out: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM items WHERE discontinued = 0 AND on_hand = 0", [], |r| r.get(0))?;
        let top = rows.iter().max_by_key(|r| r.1).map(|r| (r.0.clone(), r.1)).unwrap_or_default();
        Ok(json!({
            "categories": categories,
            "totals": {"units": units, "items": items, "low": low, "value_label": money(value),
                       // Hero labels: grouped units and compact dollars ("2,797", "$139K").
                       "units_label": grouped(units), "value_short": money_short(value),
                       "out": out, "top_category": top.0, "top_units": top.1},
        }))
    }

    /// Adds `quantity` units in one transaction (item update + movement row).
    pub fn restock(&mut self, sku: &str, quantity: i64, note: &str) -> DbResult<Value> {
        if !(1..=500).contains(&quantity) {
            return Err(DbError::new("invalid", "Quantity must be between 1 and 500."));
        }
        let tx = self.conn.transaction()?;
        let row: Option<(i64, String, bool)> = tx
            .query_row("SELECT on_hand, name, discontinued FROM items WHERE sku = ?1", [sku], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0))
            })
            .optional()?;
        let Some((before, name, discontinued)) = row else {
            return Err(DbError::new("not-found", format!("No item with SKU {sku}.")));
        };
        if discontinued {
            return Err(DbError::new("conflict", format!("{name} is discontinued; it cannot be restocked.")));
        }
        let after = before + quantity;
        tx.execute("UPDATE items SET on_hand = ?1 WHERE sku = ?2", params![after, sku])?;
        tx.execute(
            "INSERT INTO movements (sku, delta, reason, note) VALUES (?1, ?2, 'restock', ?3)",
            params![sku, quantity, note.chars().take(200).collect::<String>()],
        )?;
        let movement = tx.last_insert_rowid();
        tx.commit()?;
        Ok(json!({"sku": sku, "name": name, "before": before, "after": after, "movement": movement}))
    }

    /// Changes the reorder level and/or location of an item.
    pub fn update_item(&mut self, sku: &str, reorder_level: Option<i64>, location: Option<&str>) -> DbResult<Value> {
        if reorder_level.is_some_and(|r| !(0..=1000).contains(&r)) {
            return Err(DbError::new("invalid", "Reorder level must be between 0 and 1000."));
        }
        if location.is_some_and(|l| l.trim().is_empty() || l.len() > 12) {
            return Err(DbError::new("invalid", "Location must be 1 to 12 characters."));
        }
        let tx = self.conn.transaction()?;
        let n = tx.execute(
            "UPDATE items SET reorder_level = COALESCE(?1, reorder_level), location = COALESCE(?2, location) WHERE sku = ?3",
            params![reorder_level, location.map(str::trim), sku],
        )?;
        if n == 0 {
            return Err(DbError::new("not-found", format!("No item with SKU {sku}.")));
        }
        tx.execute(
            "INSERT INTO movements (sku, delta, reason, note) VALUES (?1, 0, 'update', ?2)",
            params![sku, format!("reorder_level={reorder_level:?} location={location:?}")],
        )?;
        tx.commit()?;
        self.item(sku)
    }

    /// Marks an item discontinued and writes off its stock (destructive; the tool asks first).
    pub fn discontinue(&mut self, sku: &str) -> DbResult<Value> {
        let tx = self.conn.transaction()?;
        let row: Option<(i64, String, bool)> = tx
            .query_row("SELECT on_hand, name, discontinued FROM items WHERE sku = ?1", [sku], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0))
            })
            .optional()?;
        let Some((on_hand, name, discontinued)) = row else {
            return Err(DbError::new("not-found", format!("No item with SKU {sku}.")));
        };
        if discontinued {
            return Err(DbError::new("conflict", format!("{name} is already discontinued.")));
        }
        tx.execute("UPDATE items SET discontinued = 1, on_hand = 0 WHERE sku = ?1", [sku])?;
        tx.execute(
            "INSERT INTO movements (sku, delta, reason) VALUES (?1, ?2, 'discontinue')",
            params![sku, -on_hand],
        )?;
        tx.commit()?;
        Ok(json!({"sku": sku, "name": name, "written_off": on_hand}))
    }

    /// The newest movements (not the seed rows).
    pub fn movements(&self, limit: usize) -> DbResult<Vec<Value>> {
        let mut stmt = self.conn.prepare(
            "SELECT m.id, m.sku, i.name, m.delta, m.reason, m.note, m.at FROM movements m JOIN items i ON i.sku = m.sku
             WHERE m.reason != 'seed' ORDER BY m.id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "sku": r.get::<_, String>(1)?, "name": r.get::<_, String>(2)?,
                "delta": r.get::<_, i64>(3)?, "reason": r.get::<_, String>(4)?, "note": r.get::<_, String>(5)?,
                "at": r.get::<_, String>(6)?,
            }))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// `on_hand` of one SKU (tests and assertions).
    pub fn on_hand(&self, sku: &str) -> DbResult<i64> {
        self.conn
            .query_row("SELECT on_hand FROM items WHERE sku = ?1", [sku], |r| r.get(0))
            .optional()?
            .ok_or_else(|| DbError::new("not-found", sku.to_string()))
    }

    /// Number of movement rows (tests: a failed write must not add one).
    pub fn movement_count(&self) -> DbResult<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM movements", [], |r| r.get(0))?)
    }
}

fn status_of(on_hand: i64, reorder: i64, discontinued: bool) -> &'static str {
    if discontinued {
        "discontinued"
    } else if on_hand == 0 {
        "out"
    } else if on_hand <= reorder {
        "low"
    } else {
        "ok"
    }
}

fn money(v: f64) -> String {
    let cents = (v * 100.0).round() as i64;
    format!("${}.{:02}", grouped(cents / 100), cents % 100)
}

/// Compact dollars for a hero number, short enough for a narrow KPI card: `$2.8M`,
/// `$139K`, `$9.5K`, `$950`.
pub fn money_short(v: f64) -> String {
    if v.abs() >= 1e6 {
        format!("${:.1}M", v / 1e6)
    } else if v.abs() >= 1e4 {
        format!("${:.0}K", v / 1e3)
    } else if v.abs() >= 1e3 {
        format!("${:.1}K", v / 1e3)
    } else {
        format!("${v:.0}")
    }
}

/// en-US grouping of a whole number (`2797` → `2,797`).
fn grouped(n: i64) -> String {
    let whole = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

#[allow(clippy::too_many_arguments)]
fn item_json(
    sku: &str,
    name: &str,
    category: &str,
    location: &str,
    on_hand: i64,
    reorder: i64,
    cost: f64,
    supplier: &str,
    status: &str,
) -> Value {
    let (label, tone) = match status {
        "out" => ("Out of stock", "danger"),
        "low" => ("Low", "warning"),
        "discontinued" => ("Discontinued", "neutral"),
        _ => ("In stock", "success"),
    };
    json!({
        "sku": sku, "name": name, "category": category, "location": location,
        "on_hand": on_hand, "reorder_level": reorder, "unit_cost": cost, "supplier": supplier,
        "status": status, "status_label": label, "status_tone": tone,
        "stock_label": format!("{on_hand} / {reorder}"),
        "value_label": money(on_hand as f64 * cost),
    })
}

struct SeedItem {
    sku: String,
    name: String,
    category: &'static str,
    location: String,
    on_hand: i64,
    reorder: i64,
    cost: f64,
    supplier: &'static str,
}

/// 36 synthetic items from a fixed generator (no real company or person data).
fn seed_items() -> Vec<SeedItem> {
    const NAMES: &[(&str, &[&str])] = &[
        (
            "Fasteners",
            &[
                "Hex bolt M8x40",
                "Hex nut M8",
                "Wood screw 4x50",
                "Wall anchor 8 mm",
                "Washer M10",
                "Rivet 4.8 mm",
                "Threaded rod M10",
                "Cable tie 300 mm",
            ],
        ),
        (
            "Electrical",
            &[
                "Copper wire 2.5 mm²",
                "Wago connector 3-way",
                "LED panel 60x60",
                "Junction box IP65",
                "Circuit breaker 16 A",
                "Extension cord 10 m",
                "Wall socket white",
            ],
        ),
        (
            "Plumbing",
            &[
                "PVC pipe 32 mm",
                "Ball valve 1/2\"",
                "Elbow joint 90°",
                "PTFE tape",
                "Flexible hose 50 cm",
                "Siphon trap 40 mm",
                "Pipe clamp 22 mm",
            ],
        ),
        (
            "Safety",
            &[
                "Safety gloves L",
                "Hard hat yellow",
                "Ear plugs (pair)",
                "Safety glasses clear",
                "Hi-vis vest XL",
                "First aid kit",
            ],
        ),
        (
            "Tools",
            &[
                "Utility knife",
                "Tape measure 5 m",
                "Spirit level 60 cm",
                "Screwdriver set",
                "Cordless drill 18 V",
                "Hacksaw frame",
                "Claw hammer",
                "Sanding pads P120",
            ],
        ),
    ];
    const SUPPLIERS: &[&str] = &["Northwind Supply", "Acme Parts", "Harbor Wholesale", "Blue Ridge Tools"];
    let mut state: u64 = 0x5eed_1234_abcd_0001;
    let mut next = |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    let mut out = Vec::new();
    for (ci, (cat, names)) in NAMES.iter().enumerate() {
        for (i, name) in names.iter().enumerate() {
            let reorder = 10 + next(8) as i64 * 5;
            // Roughly a quarter low, a few out of stock.
            let on_hand = match next(8) {
                0 => 0,
                1 | 2 => reorder - 1 - next(reorder as u64 - 1) as i64,
                _ => reorder + 5 + next(180) as i64,
            };
            out.push(SeedItem {
                sku: format!("{}-{:03}", cat[..3].to_uppercase(), 101 + i),
                name: name.to_string(),
                category: cat,
                location: format!("{}{}-{:02}", ["A", "B"][(ci + i) % 2], 1 + ci, 1 + next(24)),
                on_hand,
                reorder,
                cost: (50 + next(9_950)) as f64 / 100.0,
                supplier: SUPPLIERS[next(SUPPLIERS.len() as u64) as usize],
            });
        }
    }
    out
}
