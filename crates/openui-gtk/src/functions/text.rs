//! Text functions: Format, Join, Plural, Pad, Upper, Lower, Trim, Capitalize, Split, Replace,
//! Duration, Default.

use std::sync::OnceLock;

use openui_lang::js;
use regex::Regex;
use serde_json::Value as Json;

use super::FunctionEnv;
use super::currency_prefixes::PREFIXES;
use super::decimal::Dec;
use super::helpers::*;

/// How `Intl.NumberFormat("en-US", ...)` lays a number out.
enum Style {
    Plain,
    /// With the currency prefix ("$", "CA$", "CHF\u{a0}").
    Currency(String),
    /// Compact notation (1.2K), with an optional currency prefix.
    Compact(Option<String>),
}

fn currency_code(code: Option<&str>) -> String {
    let upper = code.unwrap_or("USD").to_uppercase();
    if upper.len() == 3 && upper.bytes().all(|b| b.is_ascii_uppercase()) { upper } else { "USD".into() }
}

/// The en-US prefix of a currency: its symbol, or its code with a no-break space.
fn currency_prefix(code: &str) -> String {
    match PREFIXES.binary_search_by(|(c, _)| (*c).cmp(code)) {
        Ok(i) => PREFIXES[i].1.to_string(),
        Err(_) => format!("{code}\u{a0}"),
    }
}

/// `value.toLocaleString("en-US", {...})` with explicit minimum and maximum fraction digits.
fn intl(value: f64, style: &Style, min_frac: usize, max_frac: usize) -> String {
    let sign = if value.is_sign_negative() { "-" } else { "" };
    // Only @Plural formats a non-finite number (@Format rejects it): ICU writes "∞" and "NaN".
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return format!("{sign}∞");
    }
    let mut dec = Dec::shortest(value.abs());
    let (prefix, body) = match style {
        Style::Plain => ("", plain(&mut dec, min_frac, max_frac, true)),
        Style::Currency(p) => (p.as_str(), plain(&mut dec, min_frac, max_frac, true)),
        Style::Compact(p) => (p.as_deref().unwrap_or(""), compact(dec, min_frac, max_frac)),
    };
    format!("{sign}{prefix}{body}")
}

fn plain(dec: &mut Dec, min_frac: usize, max_frac: usize, group: bool) -> String {
    dec.round_to(max_frac as i32);
    dec.to_text(min_frac, group)
}

/// Compact notation: the magnitude is chosen after rounding, so 999.95 is "1K".
fn compact(dec: Dec, min_frac: usize, max_frac: usize) -> String {
    const SUFFIX: [&str; 5] = ["", "K", "M", "B", "T"];
    let mut k = dec.exponent10().map_or(0, |e| (e.max(0) / 3).min(4)) as usize;
    loop {
        let mut scaled = dec.clone();
        scaled.shift(-3 * k as i32);
        scaled.round_to(max_frac as i32);
        if scaled.int_len() >= 4 && k < 4 {
            k += 1;
            continue;
        }
        // Compact notation groups only from five integer digits ("min2").
        let group = scaled.int_len() >= 5;
        return format!("{}{}", scaled.to_text(min_frac, group), SUFFIX[k]);
    }
}

pub(super) fn format(_: &FunctionEnv, a: &Args) -> Res {
    let value = num(a, "value")?;
    let kind = opt_text(a, "kind")?.unwrap_or("number");
    if !value.is_finite() {
        return Err("value is not a finite number".into());
    }
    let decimals = opt_num(a, "decimals")?;
    if decimals.is_some_and(f64::is_nan) {
        // Intl rejects a NaN digit option; currency checks the minimum first.
        return Err(format!(
            "{}FractionDigits value is out of range.",
            if kind == "currency" { "minimum" } else { "maximum" }
        ));
    }
    let decimals = decimals.map(|d| d.trunc().clamp(0.0, 10.0) as usize);
    let currency = opt_text(a, "currency")?;
    // decimals caps the digits; only currency pads to it, so 600 never reads "600.0".
    let digits = |fallback_max: usize, fallback_min: usize| match decimals {
        None => (fallback_min, fallback_max),
        Some(d) => (if fallback_min != 0 { d } else { 0 }, d),
    };
    Ok(s(match kind {
        "currency" => {
            let (lo, hi) = digits(2, 2);
            intl(value, &Style::Currency(currency_prefix(&currency_code(currency))), lo, hi)
        }
        "percent" => {
            let (lo, hi) = digits(1, 0);
            format!("{}%", intl(value, &Style::Plain, lo, hi))
        }
        "compact" => {
            let (lo, hi) = digits(1, 0);
            let prefix = currency.filter(|c| !c.is_empty()).map(|c| currency_prefix(&currency_code(Some(c))));
            intl(value, &Style::Compact(prefix), lo, hi)
        }
        _ => {
            let (lo, hi) = digits(2, 0);
            intl(value, &Style::Plain, lo, hi)
        }
    }))
}

pub(super) fn join(_: &FunctionEnv, a: &Args) -> Res {
    let l = list(a, "list")?;
    let sep = opt_text(a, "sep")?.unwrap_or(", ");
    let field = opt_text(a, "field")?.unwrap_or("");
    let parts: Vec<String> = l
        .iter()
        .filter_map(|item| read(item, field))
        .filter(|v| !v.is_null())
        .map(|v| match &*v {
            Json::Array(_) | Json::Object(_) => json_stringify(&v),
            other => js_string(other),
        })
        .collect();
    Ok(s(parts.join(sep)))
}

pub(super) fn plural(_: &FunctionEnv, a: &Args) -> Res {
    let (count, word) = (num(a, "n")?, text(a, "word")?);
    let many = opt_text(a, "plural")?.map_or_else(|| format!("{word}s"), str::to_string);
    let shown = intl(count, &Style::Plain, 0, 2);
    Ok(s(format!("{shown} {}", if count.abs() == 1.0 { word } else { &many })))
}

pub(super) fn pad(_: &FunctionEnv, a: &Args) -> Res {
    let value = js_string(arg(a, "value").ok_or("argument value is missing")?);
    let length = num(a, "length")?.trunc();
    // Math.min(NaN, 1000) is NaN, and padStart(NaN) pads nothing.
    let length = if length.is_nan() { 0.0 } else { length.min(1000.0) };
    let fill = opt_text(a, "char")?.filter(|c| !c.is_empty()).unwrap_or("0");
    let units: Vec<u16> = value.encode_utf16().collect();
    if length <= units.len() as f64 {
        return Ok(s(value));
    }
    let missing = length as usize - units.len();
    let fill: Vec<u16> = fill.encode_utf16().collect();
    let mut out: Vec<u16> = fill.iter().cycle().take(missing).copied().collect();
    out.extend(units);
    Ok(s(from_utf16(&out)))
}

pub(super) fn upper(_: &FunctionEnv, a: &Args) -> Res {
    Ok(s(text(a, "text")?.to_uppercase()))
}

pub(super) fn lower(_: &FunctionEnv, a: &Args) -> Res {
    Ok(s(text(a, "text")?.to_lowercase()))
}

pub(super) fn trim(_: &FunctionEnv, a: &Args) -> Res {
    Ok(s(js::trim(text(a, "text")?)))
}

pub(super) fn capitalize(_: &FunctionEnv, a: &Args) -> Res {
    // JS \s, then the separators of the TypeScript source: - ( / "
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            "(^|[\\t-\\r \\u{a0}\\u{1680}\\u{2000}-\\u{200a}\\u{2028}\\u{2029}\\u{202f}\\u{205f}\\u{3000}\\u{feff}\\-(/\"])(\\p{L})",
        )
        .expect("static pattern")
    });
    let t = text(a, "text")?;
    Ok(s(re.replace_all(t, |c: &regex::Captures| format!("{}{}", &c[1], c[2].to_uppercase())).into_owned()))
}

pub(super) fn split(_: &FunctionEnv, a: &Args) -> Res {
    let t = text(a, "text")?;
    let sep = opt_text(a, "sep")?.unwrap_or(",");
    let pieces: Vec<String> =
        if sep.is_empty() { t.chars().map(String::from).collect() } else { t.split(sep).map(str::to_string).collect() };
    let parts: Vec<Json> = pieces.iter().map(|p| js::trim(p)).filter(|p| !p.is_empty()).map(s).collect();
    if parts.len() > MAX_ITEMS {
        return Err(too_many());
    }
    Ok(Json::Array(parts))
}

pub(super) fn replace(_: &FunctionEnv, a: &Args) -> Res {
    let (t, find, with) = (text(a, "text")?, text(a, "find")?, text(a, "replacement")?);
    Ok(s(if find.is_empty() { t.to_string() } else { t.replace(find, with) }))
}

pub(super) fn duration(_: &FunctionEnv, a: &Args) -> Res {
    let seconds = num(a, "seconds")?;
    let style = opt_text(a, "style")?.unwrap_or("short");
    if !seconds.is_finite() {
        return Err("seconds is not a finite number".into());
    }
    let sign = if seconds < 0.0 { "-" } else { "" };
    let total = js::round(seconds.abs()) as u64;
    let (h, m, sec) = (total / 3600, (total % 3600) / 60, total % 60);
    Ok(s(if style == "clock" {
        if h > 0 { format!("{sign}{h}:{m:02}:{sec:02}") } else { format!("{sign}{m}:{sec:02}") }
    } else if h > 0 {
        format!("{sign}{h}h{}", if m > 0 { format!(" {m}m") } else { String::new() })
    } else if m > 0 {
        format!("{sign}{m}m{}", if sec > 0 { format!(" {sec:02}s") } else { String::new() })
    } else {
        format!("{sign}{sec}s")
    }))
}

pub(super) fn default(_: &FunctionEnv, a: &Args) -> Res {
    let fallback = a.get("fallback").cloned().unwrap_or(Json::Null);
    Ok(match arg(a, "value") {
        None => fallback,
        Some(Json::String(t)) if t.is_empty() => fallback,
        Some(v) if super::number_of(v).is_some_and(f64::is_nan) => fallback,
        Some(v) => v.clone(),
    })
}
