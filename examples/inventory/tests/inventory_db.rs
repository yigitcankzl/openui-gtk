//! The demo database without GTK: seed, filters, transactions, persistence, reset scope.

use std::path::PathBuf;

use inventory::{Filter, Inventory};

/// A temp database path removed (with its WAL files) on drop.
struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("openui-inventory-{}-{name}.sqlite", std::process::id()));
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

fn all() -> Filter {
    Filter { status: "all".into(), ..Default::default() }
}

#[test]
fn seed_is_deterministic_and_synthetic() {
    let (a, b) = (TempDb::new("seed-a"), TempDb::new("seed-b"));
    let x = Inventory::open(&a.0).unwrap().list_items(&all(), 100).unwrap();
    let y = Inventory::open(&b.0).unwrap().list_items(&all(), 100).unwrap();
    assert_eq!(x, y);
    assert_eq!(x.len(), 36);
    let low = x.iter().filter(|r| r["status"] == "low" || r["status"] == "out").count();
    assert!((4..=20).contains(&low), "a demo needs some low items, got {low}");
    assert!(x.iter().any(|r| r["sku"] == "TOO-105" && r["name"] == "Cordless drill 18 V"));
}

#[test]
fn filters_search_category_status() {
    let t = TempDb::new("filters");
    let inv = Inventory::open(&t.0).unwrap();
    let f = |search: &str, category: &str, status: &str| {
        inv.list_items(
            &Filter { search: search.into(), category: category.into(), status: status.into(), ..Default::default() },
            100,
        )
        .unwrap()
    };
    let bolts = f("bolt", "all", "all");
    assert_eq!(bolts.len(), 1);
    assert_eq!(bolts[0]["sku"], "FAS-101");
    assert!(f("", "Safety", "all").iter().all(|r| r["category"] == "Safety"));
    assert_eq!(f("", "Safety", "all").len(), 6);
    assert!(f("", "all", "low").iter().all(|r| r["status"] == "low" || r["status"] == "out"));
    assert!(f("", "all", "ok").iter().all(|r| r["status"] == "ok"));
    assert_eq!(f("plu-10", "", "").len(), 7, "SKU search is case-insensitive");
}

#[test]
fn restock_before_after_and_movement_in_one_transaction() {
    let t = TempDb::new("restock");
    let mut inv = Inventory::open(&t.0).unwrap();
    let before = inv.on_hand("ELE-103").unwrap();
    let moves = inv.movement_count().unwrap();
    let r = inv.restock("ELE-103", 40, "PO 7781").unwrap();
    assert_eq!(r["before"], before);
    assert_eq!(r["after"], before + 40);
    assert_eq!(inv.on_hand("ELE-103").unwrap(), before + 40);
    assert_eq!(inv.movement_count().unwrap(), moves + 1);
    let m = inv.movements(1).unwrap();
    assert_eq!(
        (m[0]["sku"].as_str(), m[0]["delta"].as_i64(), m[0]["note"].as_str()),
        (Some("ELE-103"), Some(40), Some("PO 7781"))
    );

    // Invalid writes change nothing.
    for (sku, qty) in [("ELE-103", 0), ("ELE-103", 501), ("NOPE-1", 5)] {
        assert!(inv.restock(sku, qty, "").is_err());
    }
    assert_eq!(inv.on_hand("ELE-103").unwrap(), before + 40);
    assert_eq!(inv.movement_count().unwrap(), moves + 1);
    assert_eq!(inv.update_item("ELE-103", Some(5000), None).unwrap_err().code, "invalid");
    assert_eq!(inv.update_item("NOPE-1", Some(5), None).unwrap_err().code, "not-found");
}

#[test]
fn discontinue_writes_off_and_blocks_restock() {
    let t = TempDb::new("discontinue");
    let mut inv = Inventory::open(&t.0).unwrap();
    let stock = inv.on_hand("SAF-102").unwrap();
    let r = inv.discontinue("SAF-102").unwrap();
    assert_eq!(r["written_off"], stock);
    assert_eq!(inv.on_hand("SAF-102").unwrap(), 0);
    assert_eq!(inv.restock("SAF-102", 5, "").unwrap_err().code, "conflict");
    assert!(inv.list_items(&all(), 100).unwrap().iter().all(|r| r["sku"] != "SAF-102"));
    assert_eq!(inv.discontinue("SAF-102").unwrap_err().code, "conflict");
}

#[test]
fn changes_persist_across_restart_and_reset_touches_only_the_demo_file() {
    let t = TempDb::new("persist");
    let other = TempDb::new("persist-other");
    std::fs::write(&other.0, b"not the demo database").unwrap();
    let before;
    {
        let mut inv = Inventory::open(&t.0).unwrap();
        before = inv.on_hand("PLU-104").unwrap();
        inv.restock("PLU-104", 12, "").unwrap();
        inv.update_item("PLU-104", Some(77), Some("B9-01")).unwrap();
    }
    {
        let mut inv = Inventory::open(&t.0).unwrap();
        assert_eq!(inv.on_hand("PLU-104").unwrap(), before + 12, "restart keeps the restock");
        let item = inv.item("PLU-104").unwrap();
        assert_eq!((item["reorder_level"].as_i64(), item["location"].as_str()), (Some(77), Some("B9-01")));
        inv.reset().unwrap();
        assert_eq!(inv.on_hand("PLU-104").unwrap(), before, "reset restores the seed");
        assert!(inv.movements(10).unwrap().is_empty());
    }
    assert_eq!(std::fs::read(&other.0).unwrap(), b"not the demo database");
    let inv = Inventory::open(&t.0).unwrap();
    assert_eq!(inv.on_hand("PLU-104").unwrap(), before, "reset persisted");
}

#[test]
fn summary_totals_match_items() {
    let t = TempDb::new("summary");
    let inv = Inventory::open(&t.0).unwrap();
    let s = inv.summary().unwrap();
    let units: i64 = inv.list_items(&all(), 100).unwrap().iter().map(|r| r["on_hand"].as_i64().unwrap()).sum();
    assert_eq!(s["totals"]["units"], units);
    assert_eq!(s["categories"].as_array().unwrap().len(), 5);
    assert_eq!(s["categories"][0]["category"], "Fasteners");
    // Hero labels: grouped units, compact dollars, out-of-stock count, the largest category.
    let grouped = |n: i64| {
        let d = n.to_string();
        d.chars().enumerate().fold(String::new(), |mut o, (i, c)| {
            if i > 0 && (d.len() - i).is_multiple_of(3) {
                o.push(',');
            }
            o.push(c);
            o
        })
    };
    assert_eq!(s["totals"]["units_label"], grouped(units));
    let cents = s["totals"]["value_label"].as_str().unwrap().replace(['$', ',', '.'], "").parse::<i64>().unwrap();
    assert_eq!(s["totals"]["value_short"], inventory::db::money_short(cents as f64 / 100.0));
    assert_eq!(inventory::db::money_short(135_997.36), "$136K");
    assert_eq!(inventory::db::money_short(2_840_000.0), "$2.8M");
    let out = inv.list_items(&all(), 100).unwrap().iter().filter(|r| r["on_hand"] == 0).count();
    assert_eq!(s["totals"]["out"], out as i64);
    let top = s["categories"].as_array().unwrap().iter().max_by_key(|c| c["units"].as_i64().unwrap()).unwrap();
    assert_eq!(s["totals"]["top_category"], top["category"]);
}
