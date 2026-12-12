//! The demo store: one SQLite file with two synthetic, seeded datasets.
//!
//! - **Sales** of a fictional home-office retailer: 10 products in 5 categories, sold in 4
//!   regions, as weekly rows (`weekly_sales`: units, orders, revenue in cents) for the 104
//!   full weeks from Monday 2024-12-09 to Sunday 2026-12-06. A fixed generator adds growth,
//!   seasonality (a Q4 peak) and noise, so every reset gives the same numbers.
//! - **Ops** of a fictional web shop's backend: 8 services with a status, 30-day uptime and
//!   p95 latency, 24 hourly p95 points per service, and alerts. The seed's clock is fixed at
//!   [`OPS_NOW`]. Acknowledging an alert ([`Store::acknowledge_alert`]) is the only write:
//!   one transaction that changes the alert and appends an `alert_events` row.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

/// Product categories in seed order.
pub const CATEGORIES: &[&str] = &["Furniture", "Lighting", "Electronics", "Audio", "Accessories"];
/// Sales regions in seed order.
pub const REGIONS: &[&str] = &["North America", "Europe", "Asia Pacific", "Latin America"];
/// Range values of the sales tools and their length in weeks.
pub const RANGES: &[(&str, i64, &str)] =
    &[("3m", 13, "Last 13 weeks"), ("6m", 26, "Last 26 weeks"), ("12m", 52, "Last 52 weeks")];
/// Weeks of sales data in the seed.
pub const WEEKS: i64 = 104;
/// The first seeded week (a Monday).
pub const FIRST_WEEK: (i64, u32, u32) = (2024, 12, 9);
/// The ops dataset's clock: alert ages are measured from here.
pub const OPS_NOW: &str = "2026-12-11T14:00:00Z";
/// Who acknowledges alerts through the tools.
pub const ACK_ACTOR: &str = "You (demo)";
/// Alert severities, most urgent first.
pub const SEVERITIES: &[&str] = &["critical", "warning", "info"];

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS products (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    category TEXT NOT NULL,
    price_cents INTEGER NOT NULL CHECK (price_cents > 0)
);
CREATE TABLE IF NOT EXISTS weekly_sales (
    week TEXT NOT NULL,
    product_id TEXT NOT NULL REFERENCES products(id),
    region TEXT NOT NULL,
    units INTEGER NOT NULL CHECK (units >= 0),
    orders INTEGER NOT NULL CHECK (orders >= 0),
    revenue_cents INTEGER NOT NULL CHECK (revenue_cents >= 0),
    PRIMARY KEY (week, product_id, region)
);
CREATE TABLE IF NOT EXISTS services (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    tier TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('operational', 'degraded', 'outage')),
    uptime REAL NOT NULL,
    p95_ms INTEGER NOT NULL,
    rps INTEGER NOT NULL,
    position INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS latency (
    service_id TEXT NOT NULL REFERENCES services(id),
    hour INTEGER NOT NULL CHECK (hour BETWEEN 0 AND 23),
    p95_ms INTEGER NOT NULL,
    PRIMARY KEY (service_id, hour)
);
CREATE TABLE IF NOT EXISTS alerts (
    id TEXT PRIMARY KEY,
    service_id TEXT NOT NULL REFERENCES services(id),
    severity TEXT NOT NULL CHECK (severity IN ('critical', 'warning', 'info')),
    title TEXT NOT NULL,
    opened_at TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'acknowledged', 'resolved')),
    ack_by TEXT NOT NULL DEFAULT '',
    ack_at TEXT NOT NULL DEFAULT '',
    ack_note TEXT NOT NULL DEFAULT '',
    CHECK ((status = 'open') = (ack_by = ''))
);
CREATE TABLE IF NOT EXISTS alert_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    alert_id TEXT NOT NULL REFERENCES alerts(id),
    action TEXT NOT NULL,
    actor TEXT NOT NULL,
    note TEXT NOT NULL,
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

/// The open demo store.
pub struct Store {
    conn: Connection,
    path: PathBuf,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("path", &self.path).finish()
    }
}

/// `$XDG_DATA_HOME/openui-gtk/sales-demo.sqlite` (or `~/.local/share/...`).
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("openui-gtk").join("sales-demo.sqlite")
}

// ------------------------------------------------------------------ dates and formatting

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day count since 1970-01-01.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The ISO date (`2026-11-30`) of seeded week `i` (0-based).
pub fn week_iso(i: i64) -> String {
    let (y, m, d) = civil_from_days(days_from_civil(FIRST_WEEK.0, FIRST_WEEK.1, FIRST_WEEK.2) + 7 * i);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `2026-11-30` → `Nov 30`.
fn short_date(iso: &str) -> String {
    let month = iso.get(5..7).and_then(|m| m.parse::<usize>().ok()).filter(|m| (1..=12).contains(m));
    let day = iso.get(8..10).and_then(|d| d.parse::<u32>().ok());
    match (month, day) {
        (Some(m), Some(d)) => format!("{} {d}", MONTHS[m - 1]),
        _ => iso.to_string(),
    }
}

/// Minutes since 1970 of `YYYY-MM-DDTHH:MM:SSZ`.
fn minutes_of(iso: &str) -> Option<i64> {
    let n = |a: usize, b: usize| iso.get(a..b).and_then(|s| s.parse::<i64>().ok());
    let days = days_from_civil(n(0, 4)?, n(5, 7)? as u32, n(8, 10)? as u32);
    Some(days * 1440 + n(11, 13)? * 60 + n(14, 16)?)
}

/// `OPS_NOW` minus `minutes`, as ISO.
fn ops_time(minutes_before: i64) -> String {
    let t = minutes_of(OPS_NOW).unwrap_or(0) - minutes_before;
    let (y, m, d) = civil_from_days(t.div_euclid(1440));
    let rest = t.rem_euclid(1440);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:00Z", rest / 60, rest % 60)
}

/// `12 min ago`, `3 h ago`, `2 d ago` relative to [`OPS_NOW`].
fn age_label(iso: &str) -> String {
    let Some(t) = minutes_of(iso) else { return iso.to_string() };
    let age = (minutes_of(OPS_NOW).unwrap_or(t) - t).max(0);
    if age < 60 {
        format!("{age} min ago")
    } else if age < 1440 {
        format!("{} h ago", age / 60)
    } else {
        format!("{} d ago", age / 1440)
    }
}

/// en-US grouping of a whole number (`1234567` → `1,234,567`).
pub fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// Whole dollars of cents, rounded.
pub fn whole(cents: i64) -> i64 {
    (cents as f64 / 100.0).round() as i64
}

/// Whole dollars of cents, grouped: `$139,029`.
pub fn dollars(cents: i64) -> String {
    format!("${}", grouped(whole(cents)))
}

/// Compact dollars for hero numbers: `$2.8M`, `$14.5M`, `$412K`, `$950`.
pub fn dollars_short(cents: i64) -> String {
    let d = cents as f64 / 100.0;
    if d.abs() >= 1e6 {
        format!("${:.1}M", d / 1e6)
    } else if d.abs() >= 1e4 {
        format!("${:.0}K", d / 1e3)
    } else if d.abs() >= 1e3 {
        format!("${:.1}K", d / 1e3)
    } else {
        format!("${d:.0}")
    }
}

/// `(label, tone, icon)` of a change from `before` to `after`: `+12.4%`, success, trending-up.
pub fn delta(before: f64, after: f64) -> (String, &'static str, &'static str) {
    if before <= 0.0 {
        return ("new".into(), "info", "sparkles");
    }
    let pct = (after - before) / before * 100.0;
    let label = format!("{}{:.1}%", if pct >= 0.0 { "+" } else { "−" }, pct.abs());
    if pct >= 0.05 {
        (label, "success", "trending-up")
    } else if pct <= -0.05 {
        (label, "danger", "trending-down")
    } else {
        ("0.0%".into(), "neutral", "minus")
    }
}

/// The weeks of a range value (`3m`, `6m`, `12m`; anything else is 12m) and its label.
pub fn range_weeks(range: &str) -> (i64, &'static str) {
    RANGES.iter().find(|r| r.0 == range.trim()).map_or((52, RANGES[2].2), |r| (r.1, r.2))
}

/// A tiny deterministic generator (64-bit LCG, upper bits).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

// ------------------------------------------------------------------ the store

/// Sums of one slice of weekly sales.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Totals {
    pub units: i64,
    pub orders: i64,
    pub revenue_cents: i64,
}

impl Store {
    /// Opens (creating and seeding when new) the demo store at `path`.
    pub fn open(path: &Path) -> DbResult<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| DbError::new("storage", e.to_string()))?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        conn.execute_batch(SCHEMA)?;
        let mut s = Store { conn, path: path.to_path_buf() };
        let seeded: Option<String> =
            s.conn.query_row("SELECT value FROM meta WHERE key = 'seeded'", [], |r| r.get(0)).optional()?;
        if seeded.is_none() {
            s.reset()?;
        }
        Ok(s)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Drops every row and writes both seed datasets again (only this demo file is touched).
    pub fn reset(&mut self) -> DbResult<()> {
        let tx = self.conn.transaction()?;
        for table in ["alert_events", "alerts", "latency", "services", "weekly_sales", "products"] {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        tx.execute("DELETE FROM sqlite_sequence WHERE name = 'alert_events'", []).ok();
        seed_sales(&tx)?;
        seed_ops(&tx)?;
        tx.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('seeded', 'v1')", [])?;
        tx.commit()?;
        Ok(())
    }

    /// Totals of weeks `from..to` (0-based, `to` excluded), optionally for one region.
    pub fn totals(&self, from: i64, to: i64, region: &str) -> DbResult<Totals> {
        let (a, b) = (week_iso(from.max(0)), week_iso(to.max(0)));
        let all = region.is_empty() || region == "all";
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(units), 0), COALESCE(SUM(orders), 0), COALESCE(SUM(revenue_cents), 0)
             FROM weekly_sales WHERE week >= ?1 AND week < ?2 AND (?3 OR region = ?4)",
            params![a, b, all, region],
            |r| Ok(Totals { units: r.get(0)?, orders: r.get(1)?, revenue_cents: r.get(2)? }),
        )?)
    }

    /// Hero KPIs for the last `range` (vs the same weeks a year earlier) and the weekly
    /// revenue trend with last year's line.
    pub fn sales_overview(&self, range: &str) -> DbResult<Value> {
        let (weeks, label) = range_weeks(range);
        let (from, to) = (WEEKS - weeks, WEEKS);
        let now = self.totals(from, to, "")?;
        let then = self.totals(from - 52, to - 52, "")?;
        let aov = |t: &Totals| if t.orders > 0 { t.revenue_cents as f64 / t.orders as f64 } else { 0.0 };
        let kpi = |key: &str, label: &str, icon: &str, value: String, d: (String, &str, &str)| {
            json!({"key": key, "label": label, "icon": icon, "value": value,
                   "delta_label": d.0, "delta_tone": d.1, "delta_icon": d.2})
        };
        let kpis = vec![
            kpi(
                "revenue",
                "Revenue",
                "dollar-sign",
                dollars_short(now.revenue_cents),
                delta(then.revenue_cents as f64, now.revenue_cents as f64),
            ),
            kpi("orders", "Orders", "shopping-cart", grouped(now.orders), delta(then.orders as f64, now.orders as f64)),
            kpi("aov", "Average order", "receipt", format!("${:.2}", aov(&now) / 100.0), delta(aov(&then), aov(&now))),
            kpi("units", "Units sold", "package", grouped(now.units), delta(then.units as f64, now.units as f64)),
        ];
        let mut stmt = self.conn.prepare(
            "SELECT week, SUM(revenue_cents) FROM weekly_sales WHERE week >= ?1 AND week < ?2 GROUP BY week ORDER BY week",
        )?;
        let mut series = |a: i64, b: i64| -> DbResult<Vec<(String, i64)>> {
            Ok(stmt
                .query_map(params![week_iso(a), week_iso(b)], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?)
        };
        let this_year = series(from, to)?;
        let last_year = series(from - 52, to - 52)?;
        let trend: Vec<Value> = this_year
            .iter()
            .zip(&last_year)
            .map(|((week, cents), (_, before))| {
                json!({"week": short_date(week), "This year": whole(*cents), "Last year": whole(*before)})
            })
            .collect();
        let first = this_year.first().map(|w| format!("{}, {}", short_date(&w.0), &w.0[..4])).unwrap_or_default();
        let growth = delta(then.revenue_cents as f64, now.revenue_cents as f64);
        let last_day = civil_from_days(days_from_civil(FIRST_WEEK.0, FIRST_WEEK.1, FIRST_WEEK.2) + 7 * WEEKS - 1);
        Ok(json!({
            "range": range_weeks(range).1, "range_label": label,
            "period_label": format!("{first} – {} {}, {}", MONTHS[last_day.1 as usize - 1], last_day.2, last_day.0),
            "compare_label": "vs same weeks last year",
            "kpis": kpis,
            "trend": trend,
            "totals": {"revenue_label": dollars(now.revenue_cents), "revenue_short": dollars_short(now.revenue_cents),
                       "orders": now.orders, "units": now.units,
                       "growth_label": growth.0, "growth_tone": growth.1, "growth_icon": growth.2},
        }))
    }

    /// The best-selling products of the last `range` by revenue, with their change vs a year
    /// earlier and their share of all revenue.
    pub fn top_products(&self, range: &str, limit: usize) -> DbResult<Vec<Value>> {
        let (weeks, _) = range_weeks(range);
        let (from, to) = (WEEKS - weeks, WEEKS);
        let total = self.totals(from, to, "")?.revenue_cents.max(1);
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.name, p.category,
                    SUM(CASE WHEN s.week >= ?1 THEN s.units ELSE 0 END),
                    SUM(CASE WHEN s.week >= ?1 THEN s.revenue_cents ELSE 0 END),
                    SUM(CASE WHEN s.week < ?3 THEN s.revenue_cents ELSE 0 END)
             FROM products p JOIN weekly_sales s ON s.product_id = p.id
             WHERE (s.week >= ?1 AND s.week < ?2) OR (s.week >= ?4 AND s.week < ?3)
             GROUP BY p.id ORDER BY 5 DESC, p.id LIMIT ?5",
        )?;
        let rows = stmt.query_map(
            params![week_iso(from), week_iso(to), week_iso(to - 52), week_iso(from - 52), limit as i64],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        )?;
        let mut out = Vec::new();
        for (rank, row) in rows.enumerate() {
            let (id, name, category, units, cents, before) = row?;
            let (d, tone, icon) = delta(before as f64, cents as f64);
            out.push(json!({
                "rank": rank + 1, "id": id, "name": name, "category": category,
                "units": units, "units_label": grouped(units),
                "revenue": whole(cents), "revenue_label": dollars(cents),
                "share_label": format!("{:.1}%", cents as f64 / total as f64 * 100.0),
                "delta_label": d, "delta_tone": tone, "delta_icon": icon,
            }));
        }
        Ok(out)
    }

    /// Revenue per region for the last `range` (whole dollars, a chart-ready `Revenue` key).
    pub fn revenue_by_region(&self, range: &str) -> DbResult<Value> {
        let (weeks, label) = range_weeks(range);
        let (from, to) = (WEEKS - weeks, WEEKS);
        let mut rows = Vec::new();
        let mut best = ("", 0i64);
        for region in REGIONS {
            let now = self.totals(from, to, region)?;
            let then = self.totals(from - 52, to - 52, region)?;
            let (d, tone, _) = delta(then.revenue_cents as f64, now.revenue_cents as f64);
            if now.revenue_cents > best.1 {
                best = (region, now.revenue_cents);
            }
            rows.push(json!({"region": region, "Revenue": whole(now.revenue_cents),
                             "revenue_label": dollars(now.revenue_cents), "delta_label": d, "delta_tone": tone}));
        }
        let total = self.totals(from, to, "")?;
        Ok(json!({"rows": rows, "range_label": label, "total_label": dollars(total.revenue_cents),
                  "leader": best.0, "leader_share_label":
                    format!("{:.0}%", best.1 as f64 / total.revenue_cents.max(1) as f64 * 100.0)}))
    }

    // -------------------------------------------------------------- ops

    /// Services with their status, plus totals for the board's header and KPI row.
    pub fn ops_overview(&self) -> DbResult<Value> {
        let mut stmt =
            self.conn.prepare("SELECT id, name, tier, status, uptime, p95_ms, rps FROM services ORDER BY position")?;
        let services: Vec<(String, String, String, String, f64, i64, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
            .collect::<Result<_, _>>()?;
        let open_by_service = |id: &str| -> DbResult<i64> {
            Ok(self.conn.query_row(
                "SELECT COUNT(*) FROM alerts WHERE service_id = ?1 AND status = 'open'",
                [id],
                |r| r.get(0),
            )?)
        };
        let mut rows = Vec::new();
        for (id, name, tier, status, uptime, p95, rps) in &services {
            let (label, tone, icon) = service_style(status);
            let open = open_by_service(id)?;
            rows.push(json!({
                "id": id, "name": name, "tier": tier, "status": status, "status_label": label,
                "status_tone": tone, "status_icon": icon,
                "uptime_label": format!("{uptime:.2}%"),
                "p95_label": if *p95 > 0 { format!("{p95} ms") } else { "No traffic".to_string() },
                "rps_label": if *rps >= 1000 { format!("{:.1}K req/s", *rps as f64 / 1000.0) } else { format!("{rps} req/s") },
                "open_alerts": open,
                "alerts_label": match open { 0 => "No open alerts".to_string(), 1 => "1 open alert".into(), n => format!("{n} open alerts") },
            }));
        }
        let count = |s: &str| services.iter().filter(|x| x.3 == s).count();
        let q = |sql: &str| -> DbResult<i64> { Ok(self.conn.query_row(sql, [], |r| r.get(0))?) };
        let open = q("SELECT COUNT(*) FROM alerts WHERE status = 'open'")?;
        let critical = q("SELECT COUNT(*) FROM alerts WHERE status = 'open' AND severity = 'critical'")?;
        let acked = q("SELECT COUNT(*) FROM alerts WHERE status = 'acknowledged'")?;
        let uptime = services.iter().map(|s| s.4).sum::<f64>() / services.len().max(1) as f64;
        let worst = services.iter().map(|s| s.5).max().unwrap_or(0);
        let healthy = count("operational");
        let (headline, tone) = if count("outage") > 0 {
            ("Partial outage", "danger")
        } else if count("degraded") > 0 {
            ("Degraded performance", "warning")
        } else {
            ("All systems operational", "success")
        };
        Ok(json!({
            "services": rows,
            "totals": {
                "services": services.len(), "operational": healthy, "degraded": count("degraded"),
                "outage": count("outage"),
                "healthy_label": format!("{healthy} of {}", services.len()),
                "open_alerts": open, "critical_open": critical, "acknowledged": acked,
                "uptime_label": format!("{uptime:.2}%"), "worst_p95_label": format!("{worst} ms"),
                "headline": headline, "headline_tone": tone,
            },
            "as_of_label": format!("As of {} UTC", &OPS_NOW[11..16]),
        }))
    }

    /// Hourly p95 latency of the last 24 hours for the given services (by name; empty =
    /// the three customer-facing ones), one chart row per hour keyed by service name.
    pub fn service_latency(&self, names: &[String]) -> DbResult<Value> {
        let names: Vec<String> = if names.is_empty() {
            ["API gateway", "Checkout", "Search"].iter().map(|s| s.to_string()).collect()
        } else {
            names.iter().take(6).cloned().collect()
        };
        let mut rows: Vec<serde_json::Map<String, Value>> = (0..24)
            .map(|h| {
                let mut m = serde_json::Map::new();
                let hour = (minutes_of(OPS_NOW).unwrap_or(0) / 60 - 23 + h).rem_euclid(24);
                m.insert("hour".into(), json!(format!("{hour:02}:00")));
                m
            })
            .collect();
        let mut stmt = self.conn.prepare(
            "SELECT l.hour, l.p95_ms FROM latency l JOIN services s ON s.id = l.service_id WHERE s.name = ?1 ORDER BY l.hour",
        )?;
        let mut found = Vec::new();
        for name in &names {
            let points: Vec<(i64, i64)> =
                stmt.query_map([name], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            if points.is_empty() {
                return Err(DbError::new("not-found", format!("No service named {name}.")));
            }
            for (h, ms) in points {
                rows[h as usize].insert(name.clone(), json!(ms));
            }
            found.push(name.clone());
        }
        Ok(json!({"rows": rows, "series": found, "slo_ms": 300, "slo_label": "SLO: p95 under 300 ms"}))
    }

    /// Alerts: `open`, `active` (open or acknowledged, the default) or `all`; most severe
    /// and newest first.
    pub fn list_alerts(&self, status: &str) -> DbResult<Vec<Value>> {
        let filter = match status.trim() {
            "open" => "a.status = 'open'",
            "all" => "1",
            "" | "active" => "a.status != 'resolved'",
            other => return Err(DbError::new("invalid", format!("Unknown alert status {other}."))),
        };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT a.id, a.severity, s.name, a.title, a.opened_at, a.status, a.ack_by, a.ack_at
             FROM alerts a JOIN services s ON s.id = a.service_id WHERE {filter}
             ORDER BY CASE a.severity WHEN 'critical' THEN 0 WHEN 'warning' THEN 1 ELSE 2 END, a.opened_at DESC"
        ))?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, severity, service, title, opened, status, ack_by) = row?;
            out.push(alert_json(&id, &severity, &service, &title, &opened, &status, &ack_by));
        }
        Ok(out)
    }

    /// Acknowledges an open alert: one transaction that sets its status, who and when, and
    /// appends an `alert_events` row. An alert that is not open is a `conflict`.
    pub fn acknowledge_alert(&mut self, id: &str, note: &str) -> DbResult<Value> {
        if note.chars().count() > 200 {
            return Err(DbError::new("invalid", "The note is longer than 200 characters."));
        }
        let tx = self.conn.transaction()?;
        let row: Option<(String, String, String, String, String)> = tx
            .query_row(
                "SELECT a.status, a.severity, s.name, a.title, a.opened_at FROM alerts a
                 JOIN services s ON s.id = a.service_id WHERE a.id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((status, severity, service, title, opened)) = row else {
            return Err(DbError::new("not-found", format!("No alert {id}.")));
        };
        if status != "open" {
            return Err(DbError::new("conflict", format!("{id} is already {status}.")));
        }
        tx.execute(
            "UPDATE alerts SET status = 'acknowledged', ack_by = ?2, ack_note = ?3,
                    ack_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
            params![id, ACK_ACTOR, note],
        )?;
        tx.execute(
            "INSERT INTO alert_events (alert_id, action, actor, note) VALUES (?1, 'acknowledged', ?2, ?3)",
            params![id, ACK_ACTOR, note],
        )?;
        tx.commit()?;
        let mut v = alert_json(id, &severity, &service, &title, &opened, "acknowledged", ACK_ACTOR);
        v["was"] = json!(status);
        v["message"] = json!(format!("{id} acknowledged: {title}"));
        Ok(v)
    }

    /// The status of alert `id` (tests).
    pub fn alert_status(&self, id: &str) -> DbResult<String> {
        Ok(self.conn.query_row("SELECT status FROM alerts WHERE id = ?1", [id], |r| r.get(0))?)
    }

    /// Rows in the append-only alert event log (tests).
    pub fn alert_event_count(&self) -> DbResult<i64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM alert_events", [], |r| r.get(0))?)
    }

    /// Adds `units` sold of `product` in `region` to the newest week (tests and demos that
    /// want to see the dashboard move); revenue at the product's price.
    pub fn record_sale(&mut self, product: &str, region: &str, units: i64) -> DbResult<()> {
        let price: i64 = self
            .conn
            .query_row("SELECT price_cents FROM products WHERE id = ?1", [product], |r| r.get(0))
            .optional()?
            .ok_or_else(|| DbError::new("not-found", format!("No product {product}.")))?;
        let changed = self.conn.execute(
            "UPDATE weekly_sales SET units = units + ?4, orders = orders + 1, revenue_cents = revenue_cents + ?5
             WHERE week = ?1 AND product_id = ?2 AND region = ?3",
            params![week_iso(WEEKS - 1), product, region, units, units * price],
        )?;
        if changed == 0 {
            return Err(DbError::new("not-found", format!("No sales row for {product} in {region}.")));
        }
        Ok(())
    }
}

fn service_style(status: &str) -> (&'static str, &'static str, &'static str) {
    match status {
        "operational" => ("Operational", "success", "circle-check"),
        "degraded" => ("Degraded", "warning", "triangle-alert"),
        _ => ("Outage", "danger", "circle-x"),
    }
}

fn severity_style(s: &str) -> (&'static str, &'static str, &'static str) {
    match s {
        "critical" => ("Critical", "danger", "siren"),
        "warning" => ("Warning", "warning", "triangle-alert"),
        _ => ("Info", "info", "info"),
    }
}

fn alert_json(id: &str, severity: &str, service: &str, title: &str, opened: &str, status: &str, ack_by: &str) -> Value {
    let (sev_label, sev_tone, sev_icon) = severity_style(severity);
    let (status_label, status_tone) = match status {
        "open" => ("Open", "danger"),
        "acknowledged" => ("Acknowledged", "neutral"),
        _ => ("Resolved", "success"),
    };
    json!({
        "id": id, "severity": severity, "severity_label": sev_label, "severity_tone": sev_tone,
        "severity_icon": sev_icon, "service": service, "title": title,
        "opened_at": opened, "opened_label": age_label(opened),
        "status": status, "status_label": status_label, "status_tone": status_tone,
        "open": status == "open", "acked": status == "acknowledged",
        "ack_label": if ack_by.is_empty() { String::new() } else { format!("Acknowledged by {ack_by}") },
    })
}

// ------------------------------------------------------------------ seed

/// `(id, name, category, price in cents, weekly base units, yearly growth)`.
const PRODUCTS: &[(&str, &str, &str, i64, f64, f64)] = &[
    ("DSK-01", "Aero Standing Desk", "Furniture", 64_900, 9.0, 0.34),
    ("CHR-02", "Contour Task Chair", "Furniture", 42_900, 11.0, 0.12),
    ("LMP-03", "Lumen Desk Lamp", "Lighting", 8_900, 26.0, 0.08),
    ("LGT-04", "Halo Light Bar", "Lighting", 5_900, 18.0, 0.41),
    ("HUB-05", "Dock Pro Hub", "Electronics", 18_900, 15.0, 0.22),
    ("KBD-06", "Quiet Keyboard", "Electronics", 12_900, 22.0, 0.05),
    ("HPH-07", "Focus Headphones", "Audio", 24_900, 12.0, 0.27),
    ("SPK-08", "Studio Speaker Pair", "Audio", 16_900, 7.0, -0.06),
    ("ARM-09", "Monitor Arm Duo", "Accessories", 13_900, 14.0, 0.16),
    ("MAT-10", "Felt Desk Mat XL", "Accessories", 3_900, 31.0, -0.02),
];

/// Region `(name, demand weight, average units per order)`.
const REGION_MIX: &[(&str, f64, f64)] =
    &[("North America", 1.0, 1.35), ("Europe", 0.78, 1.25), ("Asia Pacific", 0.52, 1.3), ("Latin America", 0.24, 1.2)];

fn seed_sales(tx: &rusqlite::Transaction<'_>) -> DbResult<()> {
    for (id, name, category, price, ..) in PRODUCTS {
        tx.execute(
            "INSERT INTO products (id, name, category, price_cents) VALUES (?1, ?2, ?3, ?4)",
            params![id, name, category, price],
        )?;
    }
    let mut rng = Rng(0x5a1e_5eed);
    let mut insert = tx.prepare(
        "INSERT INTO weekly_sales (week, product_id, region, units, orders, revenue_cents) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for w in 0..WEEKS {
        let iso = week_iso(w);
        let (_, month, day) = civil_from_days(days_from_civil(FIRST_WEEK.0, FIRST_WEEK.1, FIRST_WEEK.2) + 7 * w);
        // Seasonality: a summer dip, a back-to-school bump, and the November-December peak.
        let season = match month {
            1 | 2 => 0.86,
            3..=5 => 0.95,
            6 | 7 => 0.88,
            8 | 9 => 1.08,
            10 => 1.0,
            11 if day >= 20 => 1.62,
            11 => 1.18,
            _ => 1.34,
        };
        for (id, _, _, price, base, growth) in PRODUCTS {
            let trend = (1.0 + growth).powf(w as f64 / 52.0);
            for (region, weight, per_order) in REGION_MIX {
                let noise = 0.82 + 0.36 * rng.next();
                let units = (base * weight * season * trend * noise * 3.1).round().max(0.0) as i64;
                let orders = ((units as f64 / per_order) * (0.94 + 0.12 * rng.next())).round().max(0.0) as i64;
                // Promotions in the peak weeks discount some units.
                let discount = if season > 1.5 { 0.12 } else { 0.0 };
                let revenue = (units as f64 * *price as f64 * (1.0 - discount)).round() as i64;
                insert.execute(params![iso, id, region, units, orders.min(units), revenue])?;
            }
        }
    }
    Ok(())
}

/// `(id, name, tier, status, 30-day uptime, p95 now, requests/s, base p95, incident shape)`.
/// The shape bends the last hours of the latency series: 0 flat, 1 a rising spike, 2 a
/// recovered bump.
#[allow(clippy::type_complexity)] // ponytail: seed table, read once by reset()
const SERVICES: &[(&str, &str, &str, &str, f64, i64, i64, f64, u8)] = &[
    ("api", "API gateway", "Edge", "operational", 99.98, 182, 4_820, 168.0, 2),
    ("auth", "Auth", "Core", "operational", 99.99, 96, 1_940, 88.0, 0),
    ("checkout", "Checkout", "Core", "degraded", 99.71, 412, 380, 210.0, 1),
    ("payments", "Payments", "Core", "operational", 99.95, 264, 350, 240.0, 0),
    ("search", "Search", "Edge", "operational", 99.93, 121, 2_210, 104.0, 2),
    ("catalog", "Catalog", "Core", "operational", 99.97, 74, 3_100, 70.0, 0),
    ("notify", "Notifications", "Async", "outage", 98.42, 0, 0, 140.0, 0),
    ("db", "Orders database", "Data", "operational", 99.99, 38, 6_400, 34.0, 0),
];

/// `(id, service, severity, title, minutes before OPS_NOW, status)`.
const ALERTS: &[(&str, &str, &str, &str, i64, &str)] = &[
    ("ALR-2141", "notify", "critical", "Email provider rejects every send", 9, "open"),
    ("ALR-2140", "checkout", "critical", "Checkout p95 over 400 ms for 15 min", 14, "open"),
    ("ALR-2138", "checkout", "warning", "Payment retries up 3× vs last hour", 26, "open"),
    ("ALR-2136", "api", "warning", "5xx rate 0.8% on /v2/cart", 41, "open"),
    ("ALR-2133", "search", "info", "Index rebuild finished 12 minutes late", 95, "open"),
    ("ALR-2129", "payments", "warning", "Webhook queue depth over 2,000", 170, "acknowledged"),
    ("ALR-2121", "db", "info", "Replica lag peaked at 2.1 s during backup", 410, "resolved"),
];

fn seed_ops(tx: &rusqlite::Transaction<'_>) -> DbResult<()> {
    let mut rng = Rng(0x0b5_c0de);
    for (pos, (id, name, tier, status, uptime, p95, rps, base, shape)) in SERVICES.iter().enumerate() {
        tx.execute(
            "INSERT INTO services (id, name, tier, status, uptime, p95_ms, rps, position) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, name, tier, status, uptime, p95, rps, pos as i64],
        )?;
        for h in 0..24i64 {
            // A daily curve (busier in the afternoon UTC) plus noise, then the incident shape.
            let daily = 1.0 + 0.16 * ((h as f64 - 6.0) / 24.0 * std::f64::consts::TAU).sin();
            let mut ms = base * daily * (0.93 + 0.14 * rng.next());
            match shape {
                1 if h >= 20 => ms *= 1.0 + 0.32 * (h - 19) as f64,
                2 if (14..=16).contains(&h) => ms *= 1.55,
                _ => {}
            }
            if h == 23 && *p95 > 0 {
                ms = *p95 as f64;
            }
            tx.execute(
                "INSERT INTO latency (service_id, hour, p95_ms) VALUES (?1, ?2, ?3)",
                params![id, h, ms.round() as i64],
            )?;
        }
    }
    for (id, service, severity, title, minutes, status) in ALERTS {
        let ack_by = if *status == "open" { "" } else { "Rowan (on call)" };
        tx.execute(
            "INSERT INTO alerts (id, service_id, severity, title, opened_at, status, ack_by, ack_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                service,
                severity,
                title,
                ops_time(*minutes),
                status,
                ack_by,
                if ack_by.is_empty() { String::new() } else { ops_time(minutes - 5) }
            ],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_round_trips_and_weeks_are_mondays() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        for z in [-1000, 0, 19_000, 20_798, 20_800] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        assert_eq!(week_iso(0), "2024-12-09");
        assert_eq!(week_iso(WEEKS - 1), "2026-11-30");
        // 1970-01-01 was a Thursday, so Mondays are 4 days later modulo 7.
        assert_eq!((days_from_civil(2024, 12, 9) - 4).rem_euclid(7), 0);
        assert_eq!(ops_time(14), "2026-12-11T13:46:00Z");
        assert_eq!(age_label(&ops_time(14)), "14 min ago");
        assert_eq!(age_label(&ops_time(170)), "2 h ago");
    }

    #[test]
    fn labels() {
        assert_eq!(grouped(2797), "2,797");
        assert_eq!(grouped(-1_234_567), "-1,234,567");
        assert_eq!(dollars(13_902_899), "$139,029");
        assert_eq!(dollars_short(284_123_456), "$2.8M");
        assert_eq!(dollars_short(1_448_000_000), "$14.5M");
        assert_eq!(dollars_short(41_234_567), "$412K");
        assert_eq!(delta(100.0, 112.4), ("+12.4%".into(), "success", "trending-up"));
        assert_eq!(delta(100.0, 90.0), ("−10.0%".into(), "danger", "trending-down"));
        assert_eq!(delta(0.0, 5.0).1, "info");
        assert_eq!(range_weeks("3m").0, 13);
        assert_eq!(range_weeks("nonsense").0, 52);
    }
}
