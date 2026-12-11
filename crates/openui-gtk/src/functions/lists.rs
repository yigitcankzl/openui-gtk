//! List functions: Append, Prepend, Concat, Remove, RemoveAt, Update, Toggle, Includes, Find,
//! IndexOf, Take, Slice, Unique, Reverse, Range, Pick, Shuffle, Flatten, Chunk.

use std::collections::HashSet;

use serde_json::Value as Json;

use super::FunctionEnv;
use super::decimal::round_significant;
use super::helpers::*;

/// `index(i, length)`: a negative index counts from the end.
fn from_end(i: f64, len: usize) -> f64 {
    if i < 0.0 { len as f64 + i } else { i }
}

pub(super) fn append(_: &FunctionEnv, a: &Args) -> Res {
    let l = list(a, "list")?;
    if l.len() + 1 > MAX_ITEMS {
        return Err(too_many());
    }
    let mut out = l.clone();
    out.push(a.get("item").cloned().unwrap_or(Json::Null));
    Ok(Json::Array(out))
}

pub(super) fn prepend(_: &FunctionEnv, a: &Args) -> Res {
    let l = list(a, "list")?;
    if l.len() + 1 > MAX_ITEMS {
        return Err(too_many());
    }
    let mut out = vec![a.get("item").cloned().unwrap_or(Json::Null)];
    out.extend(l.iter().cloned());
    Ok(Json::Array(out))
}

pub(super) fn concat(_: &FunctionEnv, a: &Args) -> Res {
    let (l, more) = (list(a, "list")?, list(a, "more")?);
    if l.len() + more.len() > MAX_ITEMS {
        return Err(too_many());
    }
    Ok(Json::Array(l.iter().chain(more).cloned().collect()))
}

pub(super) fn remove(_: &FunctionEnv, a: &Args) -> Res {
    let (l, field, value) = (list(a, "list")?, text(a, "field")?, arg(a, "value").unwrap_or(&Json::Null));
    Ok(Json::Array(l.iter().filter(|item| !read(item, field).is_some_and(|v| same(&v, value))).cloned().collect()))
}

pub(super) fn remove_at(_: &FunctionEnv, a: &Args) -> Res {
    let (l, at) = (list(a, "list")?, num(a, "index")?);
    let i = from_end(at.trunc(), l.len());
    Ok(Json::Array(l.iter().enumerate().filter(|(j, _)| *j as f64 != i).map(|(_, v)| v.clone()).collect()))
}

pub(super) fn update(_: &FunctionEnv, a: &Args) -> Res {
    let (l, field, value) = (list(a, "list")?, text(a, "field")?, arg(a, "value").unwrap_or(&Json::Null));
    let (set_field, set_value) = (text(a, "setField")?, arg(a, "setValue").unwrap_or(&Json::Null));
    Ok(Json::Array(
        l.iter()
            .map(|item| match item {
                Json::Object(_) if read(item, field).is_some_and(|v| same(&v, value)) => {
                    let mut entries = spread(item);
                    entries.push((set_field.to_string(), set_value.clone()));
                    js_object(entries)
                }
                other => other.clone(),
            })
            .collect(),
    ))
}

pub(super) fn toggle(_: &FunctionEnv, a: &Args) -> Res {
    let (l, item) = (list(a, "list")?, arg(a, "item").unwrap_or(&Json::Null));
    if l.iter().any(|x| same(x, item)) {
        Ok(Json::Array(l.iter().filter(|x| !same(x, item)).cloned().collect()))
    } else {
        let mut out = l.clone();
        out.push(item.clone());
        Ok(Json::Array(out))
    }
}

pub(super) fn includes(_: &FunctionEnv, a: &Args) -> Res {
    let item = arg(a, "item");
    Ok(Json::Bool(match arg(a, "list") {
        Some(Json::String(t)) => item.is_some_and(|i| t.contains(&js_string(i))),
        Some(Json::Array(l)) => l.iter().any(|x| item.is_some_and(|i| same(x, i))),
        _ => return Err("list.some is not a function".into()),
    }))
}

pub(super) fn find(_: &FunctionEnv, a: &Args) -> Res {
    let (l, field, value) = (list(a, "list")?, text(a, "field")?, arg(a, "value").unwrap_or(&Json::Null));
    Ok(l.iter().find(|item| read(item, field).is_some_and(|v| same(&v, value))).cloned().unwrap_or(Json::Null))
}

pub(super) fn index_of(_: &FunctionEnv, a: &Args) -> Res {
    let (l, item) = (list(a, "list")?, arg(a, "item").unwrap_or(&Json::Null));
    Ok(n(l.iter().position(|x| same(x, item)).map_or(-1.0, |i| i as f64)))
}

/// `Array#slice` bounds: relative indexes clamped to `0..=len`.
fn bounds(len: usize, start: f64, end: Option<f64>) -> (usize, usize) {
    let clamp = |rel: f64| -> usize {
        let rel = if rel.is_nan() { 0.0 } else { rel };
        let at = if rel < 0.0 { (len as f64 + rel).max(0.0) } else { rel.min(len as f64) };
        at as usize
    };
    (clamp(start), end.map_or(len, clamp))
}

pub(super) fn take(_: &FunctionEnv, a: &Args) -> Res {
    let (l, k) = (list(a, "list")?, num(a, "n")?.trunc());
    let (from, to) = if k >= 0.0 { bounds(l.len(), 0.0, Some(k)) } else { bounds(l.len(), k, None) };
    Ok(Json::Array(if from < to { l[from..to].to_vec() } else { Vec::new() }))
}

pub(super) fn slice(_: &FunctionEnv, a: &Args) -> Res {
    let start = num(a, "start")?.trunc();
    let end = opt_num(a, "end")?.map(f64::trunc);
    match arg(a, "list") {
        Some(Json::String(t)) => {
            let units: Vec<u16> = t.encode_utf16().collect();
            let (from, to) = bounds(units.len(), start, end);
            Ok(s(if from < to { from_utf16(&units[from..to]) } else { String::new() }))
        }
        Some(Json::Array(l)) => {
            let (from, to) = bounds(l.len(), start, end);
            Ok(Json::Array(if from < to { l[from..to].to_vec() } else { Vec::new() }))
        }
        _ => Err("list.slice is not a function".into()),
    }
}

pub(super) fn unique(_: &FunctionEnv, a: &Args) -> Res {
    let l = list(a, "list")?;
    let mut primitives: HashSet<String> = HashSet::new();
    let mut objects: Vec<&Json> = Vec::new();
    let mut out = Vec::new();
    for item in l {
        if matches!(item, Json::Array(_) | Json::Object(_)) {
            if objects.iter().any(|kept| same(kept, item)) {
                continue;
            }
            objects.push(item);
        } else if !primitives.insert(js_string(item)) {
            continue;
        }
        out.push(item.clone());
    }
    Ok(Json::Array(out))
}

pub(super) fn reverse(_: &FunctionEnv, a: &Args) -> Res {
    Ok(Json::Array(list(a, "list")?.iter().rev().cloned().collect()))
}

pub(super) fn range(_: &FunctionEnv, a: &Args) -> Res {
    let (start, end) = (num(a, "start")?, num(a, "end")?);
    let step = opt_num(a, "step")?.unwrap_or(1.0);
    if step == 0.0 || !step.is_finite() {
        return Err("step must be a non-zero number".into());
    }
    let count = ((end - start) / step).ceil().max(0.0);
    if count.is_nan() || count > MAX_ITEMS as f64 {
        return Err(too_many());
    }
    let whole = start.fract() == 0.0 && step.fract() == 0.0;
    // Rounding keeps fractional steps clean: 0.1 * 3 is 0.30000000000000004
    Ok(Json::Array(
        (0..count as usize)
            .map(|i| {
                let v = start + i as f64 * step;
                n(if whole { v } else { round_significant(v, 12) })
            })
            .collect(),
    ))
}

pub(super) fn pick(env: &FunctionEnv, a: &Args) -> Res {
    let l = list(a, "list")?;
    Ok(if l.is_empty() { Json::Null } else { l[(env.random() * l.len() as f64).floor() as usize].clone() })
}

pub(super) fn shuffle(env: &FunctionEnv, a: &Args) -> Res {
    let mut out = list(a, "list")?.clone();
    for i in (1..out.len()).rev() {
        let j = (env.random() * (i + 1) as f64).floor() as usize;
        out.swap(i, j);
    }
    Ok(Json::Array(out))
}

pub(super) fn flatten(_: &FunctionEnv, a: &Args) -> Res {
    let mut out = Vec::new();
    for item in list(a, "list")? {
        match item {
            Json::Array(inner) => out.extend(inner.iter().cloned()),
            other => out.push(other.clone()),
        }
    }
    if out.len() > MAX_ITEMS {
        return Err(too_many());
    }
    Ok(Json::Array(out))
}

pub(super) fn chunk(_: &FunctionEnv, a: &Args) -> Res {
    let (l, size) = (list(a, "list")?, num(a, "size")?.trunc());
    if size < 1.0 {
        return Err("size must be 1 or more".into());
    }
    if size.is_nan() {
        // `i += NaN` ends the loop after one `slice(0, NaN)`, which is empty.
        return Ok(Json::Array(if l.is_empty() { Vec::new() } else { vec![Json::Array(Vec::new())] }));
    }
    let size = if size > l.len().max(1) as f64 { l.len().max(1) } else { size as usize };
    Ok(Json::Array(l.chunks(size).map(|c| Json::Array(c.to_vec())).collect()))
}
