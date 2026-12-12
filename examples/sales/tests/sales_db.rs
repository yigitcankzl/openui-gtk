//! The demo store without GTK: deterministic seed, KPI arithmetic against raw sums, ranges,
//! top products, regions, ops overview, latency, alert filters, the acknowledge transaction,
//! persistence and reset.

use std::path::PathBuf;

use sales::{Store, call_tool};
use serde_json::{Value, json};

/// A temp database path removed (with its WAL files) on drop.
struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("openui-sales-{}-{name}.sqlite", std::process::id()));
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

#[test]
fn seed_is_deterministic_and_kpis_match_raw_sums() {
    let (a, b) = (TempDb::new("seed-a"), TempDb::new("seed-b"));
    let (sa, sb) = (Store::open(&a.0).unwrap(), Store::open(&b.0).unwrap());
    let (oa, ob) = (sa.sales_overview("12m").unwrap(), sb.sales_overview("12m").unwrap());
    assert_eq!(oa, ob, "two fresh stores seed the same numbers");
    if std::env::var_os("SALES_PRINT").is_some() {
        println!("{}", serde_json::to_string_pretty(&oa).unwrap());
        println!("{}", serde_json::to_string_pretty(&sa.top_products("12m", 5).unwrap()).unwrap());
        println!("{}", serde_json::to_string_pretty(&sa.revenue_by_region("12m").unwrap()).unwrap());
        println!("{}", serde_json::to_string_pretty(&sa.ops_overview().unwrap()).unwrap());
        println!("{}", serde_json::to_string_pretty(&sa.list_alerts("active").unwrap()).unwrap());
    }
    // The last 52 weeks against raw sums.
    let now = sa.totals(52, 104, "").unwrap();
    let then = sa.totals(0, 52, "").unwrap();
    assert!(now.revenue_cents > then.revenue_cents, "the business grows year over year");
    assert_eq!(oa["kpis"][1]["value"], json!(sales::db::grouped(now.orders)));
    assert_eq!(oa["kpis"][3]["value"], json!(sales::db::grouped(now.units)));
    assert_eq!(oa["kpis"][0]["value"], json!(sales::db::dollars_short(now.revenue_cents)));
    let growth = (now.revenue_cents - then.revenue_cents) as f64 / then.revenue_cents as f64 * 100.0;
    assert_eq!(oa["kpis"][0]["delta_label"], json!(format!("+{growth:.1}%")));
    assert_eq!(oa["kpis"][0]["delta_tone"], json!("success"));
    // The weekly trend: 52 points, in whole dollars, summing to the KPI.
    let trend = oa["trend"].as_array().unwrap();
    assert_eq!(trend.len(), 52);
    let sum: i64 = trend.iter().map(|r| r["This year"].as_i64().unwrap()).sum();
    assert!((sum - now.revenue_cents / 100).abs() <= 52, "{sum} vs {}", now.revenue_cents / 100);
    assert_eq!(oa["period_label"], json!("Dec 8, 2025 – Dec 6, 2026"));
    assert_eq!(trend[51]["week"], json!("Nov 30"));
    // Shorter ranges.
    assert_eq!(sa.sales_overview("3m").unwrap()["trend"].as_array().unwrap().len(), 13);
    assert_eq!(sa.sales_overview("6m").unwrap()["range_label"], json!("Last 26 weeks"));
}

#[test]
fn products_and_regions_add_up() {
    let t = TempDb::new("products");
    let s = Store::open(&t.0).unwrap();
    let rows = s.top_products("12m", 10).unwrap();
    assert_eq!(rows.len(), 10);
    let revenue: Vec<i64> = rows.iter().map(|r| r["revenue"].as_i64().unwrap()).collect();
    assert!(revenue.windows(2).all(|w| w[0] >= w[1]), "sorted by revenue: {revenue:?}");
    assert_eq!(rows[0]["rank"], json!(1));
    let total = s.totals(52, 104, "").unwrap().revenue_cents / 100;
    assert!((revenue.iter().sum::<i64>() - total).abs() <= 10);
    let regions = s.revenue_by_region("12m").unwrap();
    let r: Vec<&Value> = regions["rows"].as_array().unwrap().iter().collect();
    assert_eq!(r.len(), 4);
    assert!((r.iter().map(|x| x["Revenue"].as_i64().unwrap()).sum::<i64>() - total).abs() <= 4);
    assert_eq!(regions["leader"], json!("North America"));
    assert_eq!(s.top_products("3m", 3).unwrap().len(), 3);
}

#[test]
fn ops_overview_latency_and_alert_filters() {
    let t = TempDb::new("ops");
    let s = Store::open(&t.0).unwrap();
    let o = s.ops_overview().unwrap();
    assert_eq!(o["services"].as_array().unwrap().len(), 8);
    assert_eq!(o["totals"]["healthy_label"], json!("6 of 8"));
    assert_eq!(o["totals"]["open_alerts"], json!(5));
    assert_eq!(o["totals"]["critical_open"], json!(2));
    assert_eq!(o["totals"]["headline"], json!("Partial outage"));
    let lat = s.service_latency(&[]).unwrap();
    let rows = lat["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 24);
    assert_eq!(rows[23]["hour"], json!("14:00"));
    assert_eq!(rows[23]["Checkout"], json!(412), "the newest point is the service's current p95");
    assert_eq!(lat["series"], json!(["API gateway", "Checkout", "Search"]));
    assert_eq!(s.service_latency(&["Nope".into()]).unwrap_err().code, "not-found");
    assert_eq!(s.list_alerts("open").unwrap().len(), 5);
    assert_eq!(s.list_alerts("active").unwrap().len(), 6);
    assert_eq!(s.list_alerts("all").unwrap().len(), 7);
    assert_eq!(s.list_alerts("bogus").unwrap_err().code, "invalid");
    let first = &s.list_alerts("active").unwrap()[0];
    assert_eq!(first["severity"], json!("critical"));
    assert_eq!(first["opened_label"], json!("9 min ago"));
}

#[test]
fn acknowledge_writes_one_transaction_persists_and_resets() {
    let t = TempDb::new("ack");
    let mut s = Store::open(&t.0).unwrap();
    assert_eq!(s.alert_status("ALR-2140").unwrap(), "open");
    let events = s.alert_event_count().unwrap();
    let v = call_tool(&mut s, "acknowledge_alert", &json!({"id": "ALR-2140", "note": "on it"})).unwrap();
    assert_eq!(v["status"], json!("acknowledged"));
    assert_eq!(v["was"], json!("open"));
    assert_eq!(v["ack_label"], json!("Acknowledged by You (demo)"));
    assert_eq!(s.alert_status("ALR-2140").unwrap(), "acknowledged");
    assert_eq!(s.alert_event_count().unwrap(), events + 1);
    // A second acknowledge is a conflict and writes nothing.
    let e = s.acknowledge_alert("ALR-2140", "").unwrap_err();
    assert_eq!(e.code, "conflict");
    assert_eq!(s.alert_event_count().unwrap(), events + 1);
    assert_eq!(s.acknowledge_alert("ALR-0000", "").unwrap_err().code, "not-found");
    assert_eq!(s.acknowledge_alert("ALR-2141", &"x".repeat(201)).unwrap_err().code, "invalid");
    assert_eq!(s.ops_overview().unwrap()["totals"]["open_alerts"], json!(4));
    drop(s);
    // Reopened: the write persisted.
    let mut s = Store::open(&t.0).unwrap();
    assert_eq!(s.alert_status("ALR-2140").unwrap(), "acknowledged");
    s.reset().unwrap();
    assert_eq!(s.alert_status("ALR-2140").unwrap(), "open");
    assert_eq!(s.alert_event_count().unwrap(), 0);
}

#[test]
fn recorded_sales_move_the_newest_week() {
    let t = TempDb::new("sale");
    let mut s = Store::open(&t.0).unwrap();
    let before = s.totals(103, 104, "Europe").unwrap();
    s.record_sale("DSK-01", "Europe", 3).unwrap();
    let after = s.totals(103, 104, "Europe").unwrap();
    assert_eq!(after.units, before.units + 3);
    assert_eq!(after.revenue_cents, before.revenue_cents + 3 * 64_900);
    assert_eq!(s.record_sale("NOPE", "Europe", 1).unwrap_err().code, "not-found");
}

#[test]
fn unknown_tools_and_descriptors() {
    let t = TempDb::new("tools");
    let mut s = Store::open(&t.0).unwrap();
    assert_eq!(call_tool(&mut s, "drop_tables", &json!({})).unwrap_err().code, "not-found");
    let names = sales::tool_names();
    assert_eq!(
        names,
        [
            "sales_overview",
            "top_products",
            "revenue_by_region",
            "ops_overview",
            "service_latency",
            "list_alerts",
            "acknowledge_alert"
        ]
    );
    for d in sales::tool_descriptors() {
        let read_only = d["annotations"]["readOnlyHint"] == json!(true);
        assert_eq!(read_only, d["name"] != "acknowledge_alert", "{}", d["name"]);
        assert!(d["inputSchema"].is_object());
    }
}
