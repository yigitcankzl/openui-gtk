//! The upstream reference's environment on the Rust side: America/New_York, a fixed clock and a
//! fixed random source, and the Intelligent UI functions running under it. Shared by the
//! `differential` and `differential_prefixes` tests.

use std::sync::Arc;

use openui_gtk::functions::{self, FunctionEnv};
use openui_lang::runtime::Functions;
use serde_json::Value as J;

const DAY_MS: i64 = 86_400_000;

/// Days since the epoch of a civil date.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// America/New_York (the reference's `TZ`), US rules from 2007, standard time before, local mean
/// time before 1883. Same as `crates/openui-gtk/tests/functions_golden.rs`.
fn new_york_offset(ms: i64) -> i64 {
    if ms < -2_717_650_800_000 {
        return -17_762;
    }
    let year = {
        let z = ms.div_euclid(DAY_MS) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        yoe + era * 400 + i64::from(mp >= 10)
    };
    if year < 2007 {
        return -5 * 3600;
    }
    let nth_sunday = |month: i64, n: i64| -> i64 {
        let first = days(year, month, 1);
        let wd = (first + 4).rem_euclid(7);
        first + (7 - wd) % 7 + (n - 1) * 7
    };
    let start = nth_sunday(3, 2) * DAY_MS + 7 * 3_600_000;
    let end = nth_sunday(11, 1) * DAY_MS + 6 * 3_600_000;
    if (start..end).contains(&ms) { -4 * 3600 } else { -5 * 3600 }
}

/// The Intelligent UI functions with the reference's fixed clock, zone and random source.
pub fn intelligent_ui_functions(clock_ms: i64, random: f64) -> Functions {
    let env =
        FunctionEnv::system().with_fixed_clock(clock_ms).with_utc_offset(new_york_offset).with_random(move || random);
    Arc::new(move |name: &str, args: &openui_lang::Map| {
        let json: serde_json::Map<String, J> =
            args.iter().map(|(k, v)| (k.clone(), functions::value_to_json(v))).collect();
        match functions::call_value(&env, name, &json) {
            Some(r) => r,
            None => Err(format!("no implementation of @{name}")),
        }
    })
}
