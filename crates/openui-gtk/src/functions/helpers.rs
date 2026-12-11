//! Shared helpers: JS-flavoured reading, equality, number conversion and aggregation
//! (the TypeScript `helpers.ts` of the Intelligent UI library).

use std::borrow::Cow;
use std::collections::HashMap;

use openui_lang::js;
use serde_json::{Map, Value as Json};

pub(crate) type Args = Map<String, Json>;
pub(crate) type Res = Result<Json, String>;

pub(crate) const MAX_ITEMS: usize = 10_000;

// ---- argument access ----------------------------------------------------------------------

/// A present, non-null argument (the runtime drops a null optional argument).
pub(crate) fn arg<'a>(a: &'a Args, key: &str) -> Option<&'a Json> {
    a.get(key).filter(|v| !v.is_null())
}

fn bad(key: &str, want: &str) -> String {
    format!("argument {key} is not {want}")
}

pub(crate) fn list<'a>(a: &'a Args, key: &str) -> Result<&'a Vec<Json>, String> {
    arg(a, key).and_then(Json::as_array).ok_or_else(|| bad(key, "a list"))
}

pub(crate) fn num(a: &Args, key: &str) -> Result<f64, String> {
    arg(a, key).and_then(super::number_of).ok_or_else(|| bad(key, "a number"))
}

pub(crate) fn opt_num(a: &Args, key: &str) -> Result<Option<f64>, String> {
    match arg(a, key) {
        None => Ok(None),
        Some(v) => super::number_of(v).map(Some).ok_or_else(|| bad(key, "a number")),
    }
}

pub(crate) fn text<'a>(a: &'a Args, key: &str) -> Result<&'a str, String> {
    arg(a, key).and_then(as_text).ok_or_else(|| bad(key, "text"))
}

/// A JSON string that is text (not a non-finite number, see [`super::non_finite`]).
pub(crate) fn as_text(v: &Json) -> Option<&str> {
    v.as_str().filter(|_| !super::is_non_finite(v))
}

pub(crate) fn opt_text<'a>(a: &'a Args, key: &str) -> Result<Option<&'a str>, String> {
    match arg(a, key) {
        None => Ok(None),
        Some(v) => as_text(v).map(Some).ok_or_else(|| bad(key, "text")),
    }
}

// ---- output -------------------------------------------------------------------------------

pub(crate) fn n(x: f64) -> Json {
    serde_json::Number::from_f64(x).map_or_else(|| super::non_finite(x), Json::Number)
}

pub(crate) fn s(x: impl Into<String>) -> Json {
    Json::String(x.into())
}

pub(crate) fn too_many() -> String {
    format!("more than {MAX_ITEMS} items")
}

/// The TypeScript `finite()`: a finite number or an error.
pub(crate) fn finite(x: f64) -> Result<f64, String> {
    if x.is_finite() { Ok(x) } else { Err("result is not a finite number".into()) }
}

/// An object as JS orders its properties: integer-like keys first (ascending), then the others
/// in insertion order. A repeated key keeps its first position and takes the last value.
pub(crate) fn js_object(entries: Vec<(String, Json)>) -> Json {
    let mut map = Map::new();
    for (k, v) in entries {
        map.insert(k, v);
    }
    Json::Object(js_order(map))
}

fn array_index(key: &str) -> Option<u32> {
    let i: u32 = key.parse().ok()?;
    (i != u32::MAX && i.to_string() == key).then_some(i)
}

pub(crate) fn js_order(map: Map<String, Json>) -> Map<String, Json> {
    if map.keys().all(|k| array_index(k).is_none()) {
        return map;
    }
    let mut indexed: Vec<(u32, String, Json)> = Vec::new();
    let mut rest: Vec<(String, Json)> = Vec::new();
    for (k, v) in map {
        match array_index(&k) {
            Some(i) => indexed.push((i, k, v)),
            None => rest.push((k, v)),
        }
    }
    indexed.sort_by_key(|(i, _, _)| *i);
    indexed.into_iter().map(|(_, k, v)| (k, v)).chain(rest).collect()
}

/// `{...value}`: the own enumerable properties a spread copies.
pub(crate) fn spread(value: &Json) -> Vec<(String, Json)> {
    match value {
        Json::Object(m) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Json::Array(a) => a.iter().enumerate().map(|(i, v)| (i.to_string(), v.clone())).collect(),
        Json::String(t) => t.chars().enumerate().map(|(i, c)| (i.to_string(), Json::String(c.to_string()))).collect(),
        _ => Vec::new(),
    }
}

// ---- reading and comparing ----------------------------------------------------------------

/// Reads `field` from a row, with dot paths; "" is the item itself. `None` is JS `undefined`.
pub(crate) fn read<'a>(item: &'a Json, field: &str) -> Option<Cow<'a, Json>> {
    if field.is_empty() {
        return Some(Cow::Borrowed(item));
    }
    let mut cur: Cow<'a, Json> = Cow::Borrowed(item);
    for key in field.split('.') {
        cur = match cur {
            Cow::Borrowed(Json::Object(m)) => Cow::Borrowed(m.get(key)?),
            Cow::Borrowed(Json::Array(a)) => {
                if key == "length" {
                    Cow::Owned(n(a.len() as f64))
                } else {
                    let i: usize = key.parse().ok().filter(|i: &usize| i.to_string() == key)?;
                    Cow::Borrowed(a.get(i)?)
                }
            }
            _ => return None,
        };
    }
    Some(cur)
}

/// Equality by value: lists and objects compare item by item, and a number matches its string
/// form (ids from inputs are often strings).
pub(crate) fn same(a: &Json, b: &Json) -> bool {
    if super::is_non_finite(a) || super::is_non_finite(b) {
        let text = |v: &Json| as_text(v).map(str::to_string);
        return match (super::number_of(a), super::number_of(b)) {
            (Some(x), Some(y)) => x == y,
            (Some(x), None) => text(b).is_some_and(|t| js::number_to_string(x) == t),
            (None, Some(y)) => text(a).is_some_and(|t| js::number_to_string(y) == t),
            (None, None) => false,
        };
    }
    match (a, b) {
        (Json::Null, Json::Null) => true,
        (Json::Bool(x), Json::Bool(y)) => x == y,
        (Json::Number(x), Json::Number(y)) => x.as_f64() == y.as_f64(),
        (Json::String(x), Json::String(y)) => x == y,
        (Json::Number(x), Json::String(y)) | (Json::String(y), Json::Number(x)) => {
            js::number_to_string(x.as_f64().unwrap_or(f64::NAN)) == *y
        }
        (Json::Array(x), Json::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => false,
    }
}

/// `String(value)`.
pub(crate) fn js_string(v: &Json) -> String {
    if let Some(x) = super::number_of(v).filter(|_| super::is_non_finite(v)) {
        return js::number_to_string(x);
    }
    match v {
        Json::Null => "null".into(),
        Json::Bool(b) => b.to_string(),
        Json::Number(x) => js::number_to_string(x.as_f64().unwrap_or(f64::NAN)),
        Json::String(t) => t.clone(),
        Json::Array(items) => {
            items.iter().map(|i| if i.is_null() { String::new() } else { js_string(i) }).collect::<Vec<_>>().join(",")
        }
        Json::Object(_) => "[object Object]".into(),
    }
}

/// `JSON.stringify(value)`.
pub(crate) fn json_stringify(v: &Json) -> String {
    if super::is_non_finite(v) {
        return "null".into();
    }
    match v {
        Json::Null => "null".into(),
        Json::Bool(b) => b.to_string(),
        Json::Number(x) => js::number_to_string(x.as_f64().unwrap_or(f64::NAN)),
        Json::String(t) => serde_json::to_string(t).unwrap_or_default(),
        Json::Array(items) => format!("[{}]", items.iter().map(json_stringify).collect::<Vec<_>>().join(",")),
        Json::Object(m) => {
            let ordered = js_order(m.clone());
            let body: Vec<String> = ordered
                .iter()
                .map(|(k, v)| format!("{}:{}", serde_json::to_string(k).unwrap_or_default(), json_stringify(v)))
                .collect();
            format!("{{{}}}", body.join(","))
        }
    }
}

/// A finite number from a number or a numeric string, else `None`.
pub(crate) fn to_num(v: &Json) -> Option<f64> {
    match v {
        Json::Number(x) => x.as_f64().filter(|f| f.is_finite()),
        _ if super::is_non_finite(v) => None,
        Json::String(t) if !js::trim(t).is_empty() => Some(js::string_to_number(t)).filter(|f| f.is_finite()),
        _ => None,
    }
}

/// `a < b` ordering of two strings by UTF-16 code units, as JS compares them.
pub(crate) fn cmp_utf16(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// A UTF-16 slice as text (a lone surrogate reads as U+FFFD).
pub(crate) fn from_utf16(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

// ---- aggregation --------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Agg {
    Sum,
    Avg,
    Count,
    Min,
    Max,
}

impl Agg {
    pub(crate) fn parse(name: Option<&str>) -> Result<Option<Agg>, String> {
        Ok(match name {
            None => None,
            Some("sum") => Some(Agg::Sum),
            Some("avg") => Some(Agg::Avg),
            Some("count") => Some(Agg::Count),
            Some("min") => Some(Agg::Min),
            Some("max") => Some(Agg::Max),
            Some(other) => return Err(format!("unknown aggregation {other}")),
        })
    }

    /// `how ?? (field ? "sum" : "count")`.
    pub(crate) fn or_default(how: Option<Agg>, field: Option<&str>) -> Agg {
        how.unwrap_or(if field.is_some_and(|f| !f.is_empty()) { Agg::Sum } else { Agg::Count })
    }
}

/// Aggregates the numbers read from rows; count counts rows.
pub(crate) fn aggregate(rows: &[&Json], field: Option<&str>, how: Agg) -> f64 {
    if how == Agg::Count {
        return rows.len() as f64;
    }
    let field = field.unwrap_or("");
    let values: Vec<f64> = rows.iter().filter_map(|r| read(r, field).and_then(|v| to_num(&v))).collect();
    if values.is_empty() {
        return 0.0;
    }
    match how {
        Agg::Sum => values.iter().fold(0.0, |a, b| a + b),
        Agg::Avg => values.iter().fold(0.0, |a, b| a + b) / values.len() as f64,
        Agg::Min => values.iter().copied().fold(f64::INFINITY, f64::min),
        Agg::Max => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        Agg::Count => unreachable!(),
    }
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub(crate) enum GroupKey {
    Num(u64),
    Str(String),
}

impl GroupKey {
    pub(crate) fn to_json(&self) -> Json {
        match self {
            GroupKey::Num(bits) => n(f64::from_bits(*bits)),
            GroupKey::Str(t) => s(t.clone()),
        }
    }

    /// `String(key)`.
    pub(crate) fn label(&self) -> String {
        match self {
            GroupKey::Num(bits) => js::number_to_string(f64::from_bits(*bits)),
            GroupKey::Str(t) => t.clone(),
        }
    }
}

/// Groups items by a key in first-seen order.
pub(crate) fn groups<'a>(rows: &[&'a Json], key: &str) -> Vec<(GroupKey, Vec<&'a Json>)> {
    let mut index: HashMap<GroupKey, usize> = HashMap::new();
    let mut out: Vec<(GroupKey, Vec<&'a Json>)> = Vec::new();
    for row in rows {
        let k = match read(row, key).as_deref() {
            Some(Json::Number(x)) => GroupKey::Num((x.as_f64().unwrap_or(0.0) + 0.0).to_bits()),
            Some(v) if super::is_non_finite(v) => GroupKey::Num(super::number_of(v).unwrap_or(f64::NAN).to_bits()),
            None | Some(Json::Null) => GroupKey::Str("Unknown".into()),
            Some(Json::String(t)) if t.is_empty() => GroupKey::Str("Unknown".into()),
            Some(other) => GroupKey::Str(js_string(other)),
        };
        match index.get(&k) {
            Some(i) => out[*i].1.push(row),
            None => {
                index.insert(k.clone(), out.len());
                out.push((k, vec![row]));
            }
        }
    }
    out
}

pub(crate) fn refs(rows: &[Json]) -> Vec<&Json> {
    rows.iter().collect()
}
