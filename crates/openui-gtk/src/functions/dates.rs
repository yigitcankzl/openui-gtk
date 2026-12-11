//! Date functions: Now, Today, FormatDate, AddDays, AddMonths, DaysBetween, MonthsBetween,
//! StartOf. A date is "YYYY-MM-DD" (a calendar day, no time zone), an ISO date-time or a
//! timestamp (both read in the viewer's time zone), as in the TypeScript source.

use openui_lang::js;
use serde_json::Value as Json;

use super::FunctionEnv;
use super::helpers::*;

const DAY: i64 = 86_400_000;
/// ECMAScript's time value range, in milliseconds.
const MAX_TIME: i128 = 8_640_000_000_000_000;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

const INVALID_TIME: &str = "Invalid time value";

// ---- calendar arithmetic ------------------------------------------------------------------

/// Days since 1970-01-01 of a proleptic Gregorian date (month 1..=12).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// (year, month 1..=12, day) of a day number.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `MakeTime`/`MakeDay` for a date and time (month 0-based, any overflow carries); `None` when
/// outside the time value range.
fn make_ms(y: i64, month0: i64, d: i64, h: i64, mi: i64, sec: i64, ms: i64) -> Option<i64> {
    let y = y.checked_add(month0.div_euclid(12))?;
    let m = month0.rem_euclid(12);
    let days = days_from_civil(y, m + 1, 1).checked_add(d - 1)?;
    let total = i128::from(days) * i128::from(DAY)
        + i128::from(h) * 3_600_000
        + i128::from(mi) * 60_000
        + i128::from(sec) * 1000
        + i128::from(ms);
    (total.abs() <= MAX_TIME).then_some(total as i64)
}

/// `Date.UTC(y, month0, d)`: the years 0 to 99 mean 1900 to 1999.
fn date_utc(y: i64, month0: i64, d: i64) -> Option<i64> {
    make_ms(if (0..=99).contains(&y) { 1900 + y } else { y }, month0, d, 0, 0, 0, 0)
}

fn weekday(day: i64) -> usize {
    (day + 4).rem_euclid(7) as usize
}

/// `new Date(day * DAY).toISOString().slice(0, 10)`.
fn iso_day(day: f64) -> Result<String, String> {
    let ms = day * DAY as f64;
    if !ms.is_finite() || ms.abs() > MAX_TIME as f64 {
        return Err(INVALID_TIME.into());
    }
    Ok(iso_date_part(ms as i64))
}

fn iso_date_part(ms: i64) -> String {
    let (y, m, d) = civil_from_days(ms.div_euclid(DAY));
    let year = if (0..=9999).contains(&y) {
        format!("{y:04}")
    } else {
        format!("{}{:06}", if y < 0 { '-' } else { '+' }, y.abs())
    };
    format!("{year}-{m:02}-{d:02}").chars().take(10).collect()
}

/// `new Date(ms).toISOString()`.
fn iso_instant(ms: i64) -> String {
    let (y, m, d) = civil_from_days(ms.div_euclid(DAY));
    let rest = ms.rem_euclid(DAY);
    let year = if (0..=9999).contains(&y) {
        format!("{y:04}")
    } else {
        format!("{}{:06}", if y < 0 { '-' } else { '+' }, y.abs())
    };
    format!(
        "{year}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        (rest / 60_000) % 60,
        (rest / 1000) % 60,
        rest % 1000
    )
}

// ---- parsing ------------------------------------------------------------------------------

/// A date as a calendar day (days since 1970-01-01) plus, for a timestamp, the instant.
pub(super) struct Parsed {
    /// `None` is JS `NaN`: a timestamp at the very edge of the range whose local calendar day
    /// falls outside it. Using the day then fails with "Invalid time value".
    day: Option<i64>,
    instant: Option<i64>,
}

impl Parsed {
    fn day(&self) -> Result<i64, String> {
        self.day.ok_or_else(|| INVALID_TIME.to_string())
    }
}

fn ascii_num(s: &str) -> Option<i64> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten()
}

/// Local calendar fields of an instant, in the viewer's zone.
fn local_ms(env: &FunctionEnv, ms: i64) -> i64 {
    ms + env.utc_offset_secs(ms) * 1000
}

/// A local wall-clock time (as if UTC) to the instant it names in the viewer's zone: an
/// ambiguous time is the earlier instant, a skipped one is read with the offset before the gap.
fn local_to_instant(env: &FunctionEnv, wall: i64) -> i64 {
    let before = env.utc_offset_secs(wall - DAY) * 1000;
    let after = env.utc_offset_secs(wall + DAY) * 1000;
    let valid = |off: i64| env.utc_offset_secs(wall - off) * 1000 == off;
    let mut candidates: Vec<i64> = Vec::new();
    for off in [before, after] {
        if valid(off) && !candidates.contains(&(wall - off)) {
            candidates.push(wall - off);
        }
    }
    candidates.into_iter().min().unwrap_or(wall - before)
}

/// What `new Date(text)` reads as ISO 8601 (date, date-time, optional zone, extended years),
/// plus the space-separated and unpadded forms V8 also takes.
fn parse_js_date(env: &FunctionEnv, text: &str) -> Option<i64> {
    parse_iso(env, text).or_else(|| parse_legacy(env, text))
}

fn parse_iso(env: &FunctionEnv, text: &str) -> Option<i64> {
    let b = text.as_bytes();
    // year
    let mut i;
    let year = if matches!(b.first(), Some(b'+' | b'-')) {
        let neg = b[0] == b'-';
        let digits = text.get(1..7)?;
        let y = ascii_num(digits)?;
        if neg && y == 0 {
            return None;
        }
        i = 7;
        if neg { -y } else { y }
    } else {
        i = 4;
        ascii_num(text.get(0..4)?)?
    };
    let (mut month, mut day, mut lenient) = (1, 1, false);
    let mut has_day = false;
    let mut has_month = false;
    let part = |from: usize| -> Option<(i64, usize)> {
        let rest = &text[from..];
        let len = rest.bytes().take_while(u8::is_ascii_digit).count().min(2);
        (len > 0).then(|| rest[..len].parse().ok().map(|v| (v, from + len))).flatten()
    };
    if b.get(i) == Some(&b'-') {
        let (m, next) = part(i + 1)?;
        lenient |= next - (i + 1) != 2;
        month = m;
        has_month = true;
        i = next;
        if b.get(i) == Some(&b'-') {
            let (d, next) = part(i + 1)?;
            lenient |= next - (i + 1) != 2;
            day = d;
            has_day = true;
            i = next;
        }
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if i == b.len() {
        // A date alone is UTC; unpadded forms ("2026-1-9") are local time.
        let ms = make_ms(year, month - 1, day, 0, 0, 0, 0)?;
        return Some(if lenient { local_to_instant(env, ms) } else { ms });
    }
    if !(has_month && has_day) || !matches!(b[i], b'T' | b't' | b' ') {
        return None;
    }
    // time: HH:mm[:ss[.fff]]
    let t = &text[i + 1..];
    let tb = t.as_bytes();
    if tb.len() < 5 || tb[2] != b':' {
        return None;
    }
    let (hour, minute) = (ascii_num(&t[0..2])?, ascii_num(&t[3..5])?);
    let mut j = 5;
    let (mut sec, mut milli) = (0, 0);
    if tb.get(j) == Some(&b':') {
        sec = ascii_num(t.get(j + 1..j + 3)?)?;
        j += 3;
        if tb.get(j) == Some(&b'.') {
            let frac: String = t[j + 1..].chars().take_while(char::is_ascii_digit).collect();
            if frac.is_empty() {
                return None;
            }
            milli = ascii_num(&format!("{:0<3}", &frac[..frac.len().min(3)]))?;
            j += 1 + frac.len();
        }
    }
    if hour > 24 || minute > 59 || sec > 59 || (hour == 24 && (minute > 0 || sec > 0 || milli > 0)) {
        return None;
    }
    let wall = make_ms(year, month - 1, day, hour, minute, sec, milli)?;
    let zone = &t[j..];
    let ms = match zone {
        "" => local_to_instant(env, wall),
        "Z" | "z" => wall,
        z if z.len() == 6 || z.len() == 5 => {
            let sign = match z.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let (hh, mm) = if z.len() == 6 {
                if z.as_bytes()[3] != b':' {
                    return None;
                }
                (ascii_num(&z[1..3])?, ascii_num(&z[4..6])?)
            } else {
                (ascii_num(&z[1..3])?, ascii_num(&z[3..5])?)
            };
            if hh > 23 || mm > 59 {
                return None;
            }
            wall - sign * (hh * 60 + mm) * 60_000
        }
        _ => return None,
    };
    (i128::from(ms).abs() <= MAX_TIME).then_some(ms)
}

/// A subset of V8's legacy date parser: month names ("Oct 9, 2026", "9 October 2026",
/// "Fri, Oct 9, 2026 9:30 PM"), "M/D/YYYY" and "YYYY/M/D", with an optional time (24-hour or with
/// AM/PM) and an optional GMT/UTC/Z zone; local time otherwise. Anything else is not supported.
fn parse_legacy(env: &FunctionEnv, text: &str) -> Option<i64> {
    let (mut year, mut month, mut day): (Option<i64>, Option<i64>, Option<i64>) = (None, None, None);
    let mut time: Option<(i64, i64, i64, i64)> = None;
    let mut meridiem: Option<bool> = None; // true = PM
    let mut utc = false;
    let mut numbers: Vec<i64> = Vec::new();
    for raw in text.split(|c: char| c.is_whitespace() || c == ',') {
        let tok = raw.trim_matches(|c| c == '.');
        if tok.is_empty() {
            continue;
        }
        let lower = tok.to_ascii_lowercase();
        if tok.contains('/') {
            let parts: Vec<&str> = tok.split('/').collect();
            let nums: Option<Vec<i64>> = parts.iter().map(|p| ascii_num(p)).collect();
            match (nums?.as_slice(), parts.first().map(|p| p.len())) {
                ([a, b, c], Some(4)) => (year, month, day) = (Some(*a), Some(*b), Some(*c)),
                ([a, b, c], _) => (month, day, year) = (Some(*a), Some(*b), Some(*c)),
                _ => return None,
            }
        } else if tok.contains(':') {
            let (clock, frac) = tok.split_once('.').unwrap_or((tok, ""));
            let parts: Vec<&str> = clock.split(':').collect();
            if parts.len() < 2 || parts.len() > 3 {
                return None;
            }
            let h = ascii_num(parts[0])?;
            let m = ascii_num(parts[1])?;
            let sec = parts.get(2).map_or(Some(0), |p| ascii_num(p))?;
            let milli = if frac.is_empty() { 0 } else { ascii_num(&format!("{:0<3}", &frac[..frac.len().min(3)]))? };
            time = Some((h, m, sec, milli));
        } else if lower == "am" || lower == "pm" {
            meridiem = Some(lower == "pm");
        } else if matches!(lower.as_str(), "gmt" | "utc" | "ut" | "z") {
            utc = true;
        } else if let Some(n) = ascii_num(tok) {
            numbers.push(n);
        } else if tok.len() >= 3 && tok.bytes().all(|b| b.is_ascii_alphabetic()) {
            if let Some(i) = MONTHS.iter().position(|m| m.to_ascii_lowercase().starts_with(&lower)) {
                month = Some(i as i64 + 1);
            } else if !WEEKDAYS.iter().any(|w| w.to_ascii_lowercase().starts_with(&lower)) {
                return None;
            }
        } else {
            return None;
        }
    }
    // Loose numbers: with a month name, the first is the day and a later one the year.
    for num in numbers {
        match (day, year) {
            (None, _) if num <= 31 && year.is_none() || (day.is_none() && num <= 31 && month.is_some()) => {
                day = Some(num)
            }
            (_, None) => year = Some(num),
            _ => return None,
        }
    }
    let (mut y, mo, d) = (year?, month?, day?);
    if (0..50).contains(&y) {
        y += 2000;
    } else if (50..100).contains(&y) {
        y += 1900;
    }
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let (mut h, mi, sec, milli) = time.unwrap_or((0, 0, 0, 0));
    if let Some(pm) = meridiem {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if pm { 12 } else { 0 };
    }
    if h > 24 || mi > 59 || sec > 59 {
        return None;
    }
    let wall = make_ms(y, mo - 1, d, h, mi, sec, milli)?;
    let ms = if utc { wall } else { local_to_instant(env, wall) };
    (i128::from(ms).abs() <= MAX_TIME).then_some(ms)
}

pub(super) fn parse_date(env: &FunctionEnv, value: &Json) -> Result<Parsed, String> {
    let invalid = |v: &Json| format!("invalid date \"{}\"", js_string(v));
    if let Json::String(text) = value {
        let t = js::trim(text);
        let tb = t.as_bytes();
        if tb.len() == 10
            && tb[4] == b'-'
            && tb[7] == b'-'
            && [0, 1, 2, 3, 5, 6, 8, 9].iter().all(|i| tb[*i].is_ascii_digit())
        {
            let (y, mo, d) = (ascii_num(&t[0..4]), ascii_num(&t[5..7]), ascii_num(&t[8..10]));
            let (y, mo, d) =
                (y.ok_or_else(|| invalid(value))?, mo.ok_or_else(|| invalid(value))?, d.ok_or_else(|| invalid(value))?);
            let utc = date_utc(y, mo - 1, d).ok_or_else(|| invalid(value))?;
            let (_, m2, d2) = civil_from_days(utc.div_euclid(DAY));
            if m2 != mo || d2 != d {
                return Err(invalid(value));
            }
            return Ok(Parsed { day: Some(utc / DAY), instant: None });
        }
    }
    let time_value = |x: f64| (x.is_finite() && x.abs() <= MAX_TIME as f64).then(|| x.trunc() as i64);
    let ms = match value {
        Json::String(text) => parse_js_date(env, text),
        Json::Number(x) => time_value(x.as_f64().unwrap_or(f64::NAN)),
        // `new Date(true)` is `new Date(1)`; other values go through `String(value)`
        Json::Bool(b) => Some(i64::from(*b)),
        other => parse_js_date(env, &js_string(other)),
    }
    .ok_or_else(|| invalid(value))?;
    let local = local_ms(env, ms);
    let (y, m, d) = civil_from_days(local.div_euclid(DAY));
    Ok(Parsed { day: date_utc(y, m - 1, d).map(|ms| ms / DAY), instant: Some(ms) })
}

fn date_arg<'a>(a: &'a Args, key: &str) -> Result<&'a Json, String> {
    arg(a, key).ok_or_else(|| format!("argument {key} is not a date"))
}

fn ymd(day: i64) -> (i64, i64, i64) {
    let (y, m, d) = civil_from_days(day);
    (y, m - 1, d)
}

// ---- functions ----------------------------------------------------------------------------

pub(super) fn now(env: &FunctionEnv, _: &Args) -> Res {
    let ms = env.now_ms();
    if i128::from(ms).abs() > MAX_TIME {
        return Err(INVALID_TIME.into());
    }
    Ok(s(iso_instant(ms)))
}

pub(super) fn today(env: &FunctionEnv, _: &Args) -> Res {
    let parsed = parse_date(env, &n(env.now_ms() as f64))?;
    Ok(s(iso_day(parsed.day()? as f64)?))
}

/// The 12-hour clock text of an hour and minute: "9:30 PM".
fn clock(h: i64, m: i64) -> String {
    format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}

pub(super) fn format_date(env: &FunctionEnv, a: &Args) -> Res {
    let value = date_arg(a, "date")?;
    let style = opt_text(a, "style")?.unwrap_or("date");
    let parsed = parse_date(env, value)?;
    if style == "iso" {
        return Ok(s(iso_day(parsed.day()? as f64)?));
    }
    // A calendar date formats in UTC so its day never shifts with the viewer's zone
    let at = match parsed.instant {
        Some(ms) => local_ms(env, ms),
        None => parsed.day()? * DAY,
    };
    let (y, m, d) = civil_from_days(at.div_euclid(DAY));
    let rest = at.rem_euclid(DAY);
    let (h, mi) = (rest / 3_600_000, (rest / 60_000) % 60);
    let month = MONTHS[(m - 1) as usize];
    let short = &month[..3];
    let wd = WEEKDAYS[weekday(at.div_euclid(DAY))];
    let year = era_year(y);
    Ok(s(match style {
        "date" => format!("{short} {d}, {year}"),
        "short" => format!("{short} {d}"),
        "long" => format!("{wd}, {month} {d}, {year}"),
        "weekday" => wd[..3].to_string(),
        "month" => format!("{short} {year}"),
        "time" => clock(h, mi),
        "datetime" => format!("{short} {d}, {}", clock(h, mi)),
        other => return Err(format!("unknown style {other}")),
    }))
}

/// The year as ICU writes it in these patterns: before 1 CE it counts down from 1 (1 BC), with
/// no era shown.
fn era_year(y: i64) -> String {
    if y >= 1 { y.to_string() } else { (1 - y).to_string() }
}

pub(super) fn add_days(env: &FunctionEnv, a: &Args) -> Res {
    let (value, days) = (date_arg(a, "date")?, num(a, "days")?);
    let day = parse_date(env, value)?.day()? as f64;
    Ok(s(iso_day(day + days.trunc())?))
}

pub(super) fn add_months(env: &FunctionEnv, a: &Args) -> Res {
    let (value, months) = (date_arg(a, "date")?, num(a, "months")?.trunc());
    let (y, m, d) = ymd(parse_date(env, value)?.day()?);
    if months.abs() > 1e12 {
        return Err(INVALID_TIME.into());
    }
    let target = m + months as i64;
    let last = {
        let first_of_next = date_utc(y, target + 1, 0).ok_or(INVALID_TIME)?;
        civil_from_days(first_of_next.div_euclid(DAY)).2
    };
    let ms = date_utc(y, target, d.min(last)).ok_or(INVALID_TIME)?;
    Ok(s(iso_day((ms / DAY) as f64)?))
}

pub(super) fn days_between(env: &FunctionEnv, a: &Args) -> Res {
    let (from, to) = (date_arg(a, "from")?, date_arg(a, "to")?);
    Ok(n((parse_date(env, to)?.day()? - parse_date(env, from)?.day()?) as f64))
}

pub(super) fn months_between(env: &FunctionEnv, a: &Args) -> Res {
    let (from, to) = (date_arg(a, "from")?, date_arg(a, "to")?);
    let (y1, m1, d1) = ymd(parse_date(env, from)?.day()?);
    let (y2, m2, d2) = ymd(parse_date(env, to)?.day()?);
    let mut months = (y2 - y1) * 12 + (m2 - m1);
    if months > 0 && d2 < d1 {
        months -= 1;
    }
    if months < 0 && d2 > d1 {
        months += 1;
    }
    Ok(n(months as f64))
}

pub(super) fn start_of(env: &FunctionEnv, a: &Args) -> Res {
    let (value, unit) = (date_arg(a, "date")?, text(a, "unit")?);
    let day = parse_date(env, value)?.day()?;
    let (y, m, _) = ymd(day);
    let start = match unit {
        "week" => day - ((weekday(day) as i64 + 6) % 7),
        "month" => date_utc(y, m, 1).ok_or(INVALID_TIME)? / DAY,
        "year" => date_utc(y, 0, 1).ok_or(INVALID_TIME)? / DAY,
        other => return Err(format!("unknown unit {other}")),
    };
    Ok(s(iso_day(start as f64)?))
}

// ---- used by the data functions -------------------------------------------------------------

/// The calendar day of a date value, or `None` when it is not a date (`parseDate` that throws).
pub(super) fn day_of(env: &FunctionEnv, value: &Json) -> Option<i64> {
    parse_date(env, value).ok().and_then(|p| p.day)
}

pub(super) fn day_weekday(day: i64) -> usize {
    weekday(day)
}

pub(super) fn day_label(day: i64) -> Result<String, String> {
    iso_day(day as f64)
}

pub(super) fn day_ymd(day: i64) -> (i64, i64, i64) {
    ymd(day)
}

pub(super) fn first_of_month(y: i64, m0: i64) -> i64 {
    date_utc(y, m0, 1).map_or(0, |ms| ms / DAY)
}
