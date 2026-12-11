//! Number functions: Pow, Sqrt, Random, Clamp, Percent, Lerp, Allocate, Payment, Convert.

use openui_lang::js;
use serde_json::Value as Json;

use super::FunctionEnv;
use super::helpers::*;

pub(super) fn pow(_: &FunctionEnv, a: &Args) -> Res {
    Ok(n(finite(js_pow(num(a, "base")?, num(a, "exponent")?))?))
}

/// `Math.pow`: like `powf`, except that a base of +-1 with an infinite exponent is NaN.
fn js_pow(base: f64, exponent: f64) -> f64 {
    if exponent.is_infinite() && base.abs() == 1.0 { f64::NAN } else { base.powf(exponent) }
}

pub(super) fn sqrt(_: &FunctionEnv, a: &Args) -> Res {
    let x = num(a, "number")?;
    // A negative number is an expected input, not an error, so it returns null without throwing.
    if x < 0.0 { Ok(Json::Null) } else { Ok(n(finite(x.sqrt())?)) }
}

pub(super) fn random(env: &FunctionEnv, a: &Args) -> Res {
    let (min, max) = (num(a, "min")?, num(a, "max")?);
    let integer = arg(a, "integer").and_then(Json::as_bool).unwrap_or(false);
    if !min.is_finite() || !max.is_finite() {
        return Err("min and max must be numbers".into());
    }
    let (lo, hi) = (min.min(max), min.max(max));
    if !integer {
        return Ok(n(lo + env.random() * (hi - lo)));
    }
    let (from, to) = (lo.ceil(), hi.floor());
    if from > to {
        return Err("no whole number between min and max".into());
    }
    Ok(n(from + (env.random() * (to - from + 1.0)).floor()))
}

pub(super) fn clamp(_: &FunctionEnv, a: &Args) -> Res {
    let (x, min, max) = (num(a, "number")?, num(a, "min")?, num(a, "max")?);
    // Math.min / Math.max: NaN wins.
    Ok(n(finite(js::min(js::max(x, js::min(min, max)), js::max(min, max)))?))
}

pub(super) fn percent(_: &FunctionEnv, a: &Args) -> Res {
    let (part, total) = (num(a, "part")?, num(a, "total")?);
    Ok(n(if total == 0.0 { 0.0 } else { finite(part / total * 100.0)? }))
}

pub(super) fn lerp(_: &FunctionEnv, a: &Args) -> Res {
    let (x, y, t) = (num(a, "a")?, num(a, "b")?, num(a, "t")?);
    Ok(n(finite(x + (y - x) * t)?))
}

pub(super) fn allocate(_: &FunctionEnv, a: &Args) -> Res {
    let total = num(a, "total")?;
    let weights: Vec<f64> = list(a, "weights")?
        .iter()
        .map(|w| super::number_of(w).ok_or("weights must be numbers"))
        .collect::<Result<_, _>>()?;
    let decimals = opt_num(a, "decimals")?;
    let sum = weights.iter().fold(0.0, |x, y| x + y);
    if weights.is_empty() || weights.iter().any(|w| !w.is_finite() || *w < 0.0) {
        return Err("weights must be zero or more".into());
    }
    // All-zero weights (a day with nothing to split across) give all zeros
    if sum == 0.0 {
        return Ok(Json::Array(weights.iter().map(|_| n(0.0)).collect()));
    }
    // Whole units (cents for 2 decimals); the leftover units go to the largest remainders
    let places = decimals.filter(|d| d.is_finite()).unwrap_or(2.0);
    let scale = 10f64.powi(js::round(places).clamp(0.0, 6.0) as i32);
    let units = js::round(total.abs() * scale);
    let exact: Vec<f64> = weights.iter().map(|w| (units * w) / sum).collect();
    let mut parts: Vec<f64> = exact.iter().map(|x| x.floor()).collect();
    let mut left = units - parts.iter().fold(0.0, |x, y| x + y);
    let mut order: Vec<(usize, f64)> = exact.iter().enumerate().map(|(i, x)| (i, x - x.floor())).collect();
    order.sort_by(|p, q| q.1.partial_cmp(&p.1).unwrap_or(std::cmp::Ordering::Equal).then(p.0.cmp(&q.0)));
    for (i, _) in order {
        if left <= 0.0 {
            break;
        }
        parts[i] += 1.0;
        left -= 1.0;
    }
    Ok(Json::Array(parts.iter().map(|p| n((if total < 0.0 { -p } else { *p }) / scale)).collect()))
}

pub(super) fn payment(_: &FunctionEnv, a: &Args) -> Res {
    let (principal, rate, periods) = (num(a, "principal")?, num(a, "rate")?, num(a, "periods")?);
    if periods.is_nan() || periods <= 0.0 {
        return Err("periods must be positive".into());
    }
    let r = rate / 100.0;
    Ok(n(finite(if r == 0.0 { principal / periods } else { (principal * r) / (1.0 - js_pow(1.0 + r, -periods)) })?))
}

/// Units per kind, as the factor to the kind's base unit (m, kg, l, m/s, m2).
fn unit(name: &str) -> Option<(&'static str, f64)> {
    Some(match name {
        "mm" => ("length", 0.001),
        "cm" => ("length", 0.01),
        "m" => ("length", 1.0),
        "km" => ("length", 1000.0),
        "in" => ("length", 0.0254),
        "ft" => ("length", 0.3048),
        "yd" => ("length", 0.9144),
        "mi" => ("length", 1609.344),
        "mg" => ("mass", 1e-6),
        "g" => ("mass", 0.001),
        "kg" => ("mass", 1.0),
        "oz" => ("mass", 0.028349523125),
        "lb" => ("mass", 0.45359237),
        "st" => ("mass", 6.35029318),
        "ml" => ("volume", 0.001),
        "l" => ("volume", 1.0),
        "tsp" => ("volume", 0.00492892159375),
        "tbsp" => ("volume", 0.0147867647812),
        "floz" => ("volume", 0.0295735295625),
        "cup" => ("volume", 0.2365882365),
        "pt" => ("volume", 0.473176473),
        "qt" => ("volume", 0.946352946),
        "gal" => ("volume", 3.785411784),
        "m/s" => ("speed", 1.0),
        "km/h" => ("speed", 1.0 / 3.6),
        "mph" => ("speed", 0.44704),
        "kn" => ("speed", 0.514444),
        "m2" => ("area", 1.0),
        "km2" => ("area", 1e6),
        "ft2" => ("area", 0.09290304),
        "ha" => ("area", 10000.0),
        "acre" => ("area", 4046.8564224),
        _ => return None,
    })
}

fn to_celsius(v: f64, u: &str) -> f64 {
    match u {
        "f" => ((v - 32.0) * 5.0) / 9.0,
        "k" => v - 273.15,
        _ => v,
    }
}

fn from_celsius(v: f64, u: &str) -> f64 {
    match u {
        "f" => (v * 9.0) / 5.0 + 32.0,
        "k" => v + 273.15,
        _ => v,
    }
}

pub(super) fn convert(_: &FunctionEnv, a: &Args) -> Res {
    let (value, from, to) = (num(a, "value")?, text(a, "from")?, text(a, "to")?);
    let (x, y) = (js::trim(from).to_lowercase(), js::trim(to).to_lowercase());
    // The reference looks units up in a plain object, so `Object.prototype` names resolve (to a
    // function with no kind): two of them even pass the kind check and end in NaN.
    const PROTO: [&str; 12] = [
        "constructor",
        "tostring",
        "valueof",
        "hasownproperty",
        "isprototypeof",
        "propertyisenumerable",
        "tolocalestring",
        "__proto__",
        "__definegetter__",
        "__definesetter__",
        "__lookupgetter__",
        "__lookupsetter__",
    ];
    if PROTO.contains(&x.as_str()) && PROTO.contains(&y.as_str()) {
        return Err("result is not a finite number".into());
    }
    let temp = |u: &str| matches!(u, "c" | "f" | "k");
    if temp(&x) && temp(&y) {
        return Ok(n(finite(from_celsius(to_celsius(value, &x), &y))?));
    }
    match (unit(&x), unit(&y)) {
        (Some((ka, fa)), Some((kb, fb))) if ka == kb => Ok(n(finite((value * fa) / fb)?)),
        _ => Err(format!("cannot convert {from} to {to}")),
    }
}
