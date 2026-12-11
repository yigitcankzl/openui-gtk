//! Data functions: GroupBy, Pivot, Top, Between, Bucket, Cumulative, MovingAvg, Change,
//! Histogram, Stats.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use openui_lang::js;
use serde_json::Value as Json;

use super::FunctionEnv;
use super::dates;
use super::decimal::to_fixed;
use super::helpers::*;

fn agg_args(a: &Args) -> Result<(Option<&str>, Agg), String> {
    let field = opt_text(a, "field")?;
    let how = Agg::parse(opt_text(a, "agg")?)?;
    Ok((field, Agg::or_default(how, field)))
}

fn key_value(key: Json, value: f64) -> Json {
    js_object(vec![("key".into(), key), ("value".into(), n(value))])
}

pub(super) fn group_by(_: &FunctionEnv, a: &Args) -> Res {
    let (rows, key) = (list(a, "rows")?, text(a, "key")?);
    let (field, how) = agg_args(a)?;
    Ok(Json::Array(
        groups(&refs(rows), key)
            .into_iter()
            .map(|(k, members)| key_value(k.to_json(), aggregate(&members, field, how)))
            .collect(),
    ))
}

pub(super) fn pivot(_: &FunctionEnv, a: &Args) -> Res {
    let (rows, row_key, col_key) = (list(a, "rows")?, text(a, "rowKey")?, text(a, "colKey")?);
    let (field, how) = agg_args(a)?;
    let all = refs(rows);
    let cols: Vec<String> = groups(&all, col_key).iter().map(|(k, _)| k.label()).collect();
    let mut out = Vec::new();
    for (k, members) in groups(&all, row_key) {
        let mut entries: Vec<(String, Json)> = vec![("key".into(), k.to_json())];
        for col in &cols {
            entries.push((col.clone(), n(0.0)));
        }
        for (c, cell) in groups(&members, col_key) {
            entries.push((c.label(), n(aggregate(&cell, field, how))));
        }
        out.push(js_object(entries));
    }
    Ok(Json::Array(out))
}

pub(super) fn top(_: &FunctionEnv, a: &Args) -> Res {
    let (rows, field, count) = (list(a, "rows")?, text(a, "field")?, num(a, "n")?);
    let sign = if opt_text(a, "direction")? == Some("asc") { 1.0 } else { -1.0 };
    let mut ranked: Vec<(usize, &Json, Option<f64>)> =
        rows.iter().enumerate().map(|(i, r)| (i, r, read(r, field).and_then(|v| to_num(&v)))).collect();
    ranked.sort_by(|x, y| match (x.2, y.2) {
        (None, None) => x.0.cmp(&y.0),
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(p), Some(q)) => {
            let d = (p - q) * sign;
            if d != 0.0 { d.partial_cmp(&0.0).unwrap_or(Ordering::Equal) } else { x.0.cmp(&y.0) }
        }
    });
    let take = count.trunc().max(0.0).min(ranked.len() as f64) as usize;
    Ok(Json::Array(ranked.into_iter().take(take).map(|(_, r, _)| r.clone()).collect()))
}

fn iso_date_like(v: &Json) -> bool {
    let Json::String(t) = v else { return false };
    let b = js::trim(t).as_bytes();
    b.len() >= 10 && b[4] == b'-' && b[7] == b'-' && [0, 1, 2, 3, 5, 6, 8, 9].iter().all(|i| b[*i].is_ascii_digit())
}

/// Orders two field values: numbers by value; a "YYYY-MM-DD" or ISO date against another date
/// or a timestamp by day; anything else as text.
fn compare(env: &FunctionEnv, x: &Json, y: &Json) -> Ordering {
    let (nx, ny) = (to_num(x), to_num(y));
    if let (Some(p), Some(q)) = (nx, ny) {
        return p.partial_cmp(&q).unwrap_or(Ordering::Equal);
    }
    let (dx, dy) = (iso_date_like(x), iso_date_like(y));
    if (dx || dy)
        && (dx || nx.is_some())
        && (dy || ny.is_some())
        && let (Some(p), Some(q)) = (dates::day_of(env, x), dates::day_of(env, y))
    {
        return p.cmp(&q);
    }
    cmp_utf16(&js_string(x), &js_string(y))
}

pub(super) fn between(env: &FunctionEnv, a: &Args) -> Res {
    let (rows, field) = (list(a, "rows")?, text(a, "field")?);
    let (min, max) = (arg(a, "min"), arg(a, "max"));
    Ok(Json::Array(
        rows.iter()
            .filter(|row| {
                let Some(v) = read(row, field).filter(|v| !v.is_null()) else { return false };
                min.is_none_or(|m| compare(env, &v, m) != Ordering::Less)
                    && max.is_none_or(|m| compare(env, &v, m) != Ordering::Greater)
            })
            .cloned()
            .collect(),
    ))
}

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Day,
    Week,
    Month,
}

fn period_start(day: i64, unit: Unit) -> i64 {
    match unit {
        Unit::Day => day,
        Unit::Week => day - ((dates::day_weekday(day) as i64 + 6) % 7),
        Unit::Month => {
            let (y, m, _) = dates::day_ymd(day);
            dates::first_of_month(y, m)
        }
    }
}

fn next_period(start: i64, unit: Unit) -> i64 {
    match unit {
        Unit::Day => start + 1,
        Unit::Week => start + 7,
        Unit::Month => {
            let (y, m, _) = dates::day_ymd(start);
            dates::first_of_month(y, m + 1)
        }
    }
}

pub(super) fn bucket(env: &FunctionEnv, a: &Args) -> Res {
    let (rows, date_field) = (list(a, "rows")?, text(a, "dateField")?);
    let unit = match text(a, "unit")? {
        "day" => Unit::Day,
        "week" => Unit::Week,
        "month" => Unit::Month,
        other => return Err(format!("unknown unit {other}")),
    };
    let (field, mode) = agg_args(a)?;
    let mut by_period: BTreeMap<i64, Vec<&Json>> = BTreeMap::new();
    for row in rows {
        let raw = read(row, date_field);
        let Some(Json::String(_) | Json::Number(_)) = raw.as_deref() else { continue };
        let Some(day) = raw.as_deref().and_then(|v| dates::day_of(env, v)) else { continue };
        by_period.entry(period_start(day, unit)).or_default().push(row);
    }
    let (Some(first), Some(last)) = (by_period.keys().next().copied(), by_period.keys().next_back().copied()) else {
        return Ok(Json::Array(Vec::new()));
    };
    let fill = matches!(mode, Agg::Sum | Agg::Count);
    let label = |start: i64| -> Result<String, String> {
        let text = dates::day_label(start)?;
        Ok(if unit == Unit::Month { text.chars().take(7).collect() } else { text })
    };
    let mut out = Vec::new();
    let mut at = first;
    while at <= last {
        match by_period.get(&at) {
            Some(members) => out.push(key_value(s(label(at)?), aggregate(members, field, mode))),
            None if fill => out.push(key_value(s(label(at)?), 0.0)),
            None => {}
        }
        if out.len() > MAX_ITEMS {
            return Err(format!("more than {MAX_ITEMS} periods"));
        }
        at = next_period(at, unit);
    }
    Ok(Json::Array(out))
}

/// Copy of each row with `field` replaced; field "" maps a list of numbers.
fn map_field(rows: &[Json], field: &str, values: Vec<f64>) -> Json {
    Json::Array(
        rows.iter()
            .zip(values)
            .map(|(row, v)| {
                if field.is_empty() {
                    n(v)
                } else {
                    let mut entries = spread(row);
                    entries.push((field.to_string(), n(v)));
                    js_object(entries)
                }
            })
            .collect(),
    )
}

fn series(rows: &[Json], field: &str) -> Vec<f64> {
    rows.iter().map(|r| read(r, field).and_then(|v| to_num(&v)).unwrap_or(0.0)).collect()
}

pub(super) fn cumulative(_: &FunctionEnv, a: &Args) -> Res {
    let (rows, field) = (list(a, "rows")?, text(a, "field")?);
    let mut total = 0.0;
    let running: Vec<f64> = series(rows, field)
        .into_iter()
        .map(|v| {
            total += v;
            total
        })
        .collect();
    Ok(map_field(rows, field, running))
}

pub(super) fn moving_avg(_: &FunctionEnv, a: &Args) -> Res {
    let (rows, field, window) = (list(a, "rows")?, text(a, "field")?, num(a, "window")?.trunc());
    if window < 1.0 {
        return Err("window must be at least 1".into());
    }
    let values = series(rows, field);
    let w = window.min(values.len().max(1) as f64) as usize;
    let averages = (0..values.len())
        .map(|i| {
            let span = &values[(i + 1).saturating_sub(w)..=i];
            span.iter().fold(0.0, |x, y| x + y) / span.len() as f64
        })
        .collect();
    Ok(map_field(rows, field, averages))
}

pub(super) fn change(_: &FunctionEnv, a: &Args) -> Res {
    let (current, previous) = (num(a, "current")?, num(a, "previous")?);
    // No previous value is normal while data loads, so it is null without an error
    if previous == 0.0 {
        return Ok(Json::Null);
    }
    Ok(n(finite(((current - previous) / previous.abs()) * 100.0)?))
}

fn finite_numbers(a: &Args, key: &str) -> Result<Vec<f64>, String> {
    Ok(list(a, key)?.iter().filter_map(Json::as_f64).filter(|v| v.is_finite()).collect())
}

pub(super) fn histogram(_: &FunctionEnv, a: &Args) -> Res {
    let values = finite_numbers(a, "values")?;
    let bins = num(a, "bins")?.trunc();
    if bins.is_nan() {
        // `NaN < 1 || NaN > 500` is false, then `new Array(NaN)` throws.
        return Err("Invalid array length".into());
    }
    if !(1.0..=500.0).contains(&bins) {
        return Err("bins must be from 1 to 500".into());
    }
    let count = bins as usize;
    let data_min = if values.is_empty() { 0.0 } else { values.iter().copied().fold(f64::INFINITY, f64::min) };
    let data_max = if values.is_empty() { 1.0 } else { values.iter().copied().fold(f64::NEG_INFINITY, f64::max) };
    let lo = opt_num(a, "min")?.unwrap_or(data_min);
    let mut hi = opt_num(a, "max")?.unwrap_or(data_max);
    if hi <= lo {
        hi = lo + 1.0;
    }
    let width = (hi - lo) / bins;
    let decimals = (1.0 - width.log10().floor()).max(0.0);
    if decimals > 100.0 {
        return Err("toFixed() digits argument must be between 0 and 100".into());
    }
    let mut counts = vec![0u32; count];
    for v in values {
        if v < lo || v > hi {
            continue;
        }
        counts[(count - 1).min(((v - lo) / width).floor() as usize)] += 1;
    }
    let mut out = Vec::with_capacity(count);
    for (i, value) in counts.into_iter().enumerate() {
        let start: f64 =
            to_fixed(lo + i as f64 * width, decimals as usize).parse().map_err(|_| "bad bin start".to_string())?;
        out.push(js_object(vec![
            ("key".into(), s(js::number_to_string(start))),
            ("value".into(), n(f64::from(value))),
        ]));
    }
    Ok(Json::Array(out))
}

pub(super) fn stats(_: &FunctionEnv, a: &Args) -> Res {
    let values = finite_numbers(a, "values")?;
    let count = values.len();
    let zero = n(0.0);
    if count == 0 {
        return Ok(js_object(
            ["count", "min", "max", "mean", "median", "stdev"].iter().map(|k| (k.to_string(), zero.clone())).collect(),
        ));
    }
    let mut sorted = values.clone();
    sorted.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
    let mean = values.iter().fold(0.0, |x, y| x + y) / count as f64;
    let mid = count / 2;
    let median = if count % 2 == 1 { sorted[mid] } else { (sorted[mid - 1] + sorted[mid]) / 2.0 };
    let stdev = (values.iter().fold(0.0, |acc, v| acc + (v - mean).powi(2)) / count as f64).sqrt();
    Ok(js_object(vec![
        ("count".into(), n(count as f64)),
        ("min".into(), n(sorted[0])),
        ("max".into(), n(sorted[count - 1])),
        ("mean".into(), n(mean)),
        ("median".into(), n(median)),
        ("stdev".into(), n(stdev)),
    ]))
}
