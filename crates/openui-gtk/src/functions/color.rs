//! MixColor.

use openui_lang::js;

use super::FunctionEnv;
use super::helpers::*;

/// The red, green and blue channels of "#abc", "abc", "#aabbcc" or "aabbcc".
fn channels(color: &str) -> Result<[f64; 3], String> {
    let t = js::trim(color);
    let hex = t.strip_prefix('#').unwrap_or(t);
    if !(hex.len() == 3 || hex.len() == 6) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("not a hex color: {color}"));
    }
    let full: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_string() };
    let at = |i: usize| f64::from(u8::from_str_radix(&full[i..i + 2], 16).unwrap_or(0));
    Ok([at(0), at(2), at(4)])
}

pub(super) fn mix_color(_: &FunctionEnv, a: &Args) -> Res {
    let (from, to, t) = (text(a, "from")?, text(a, "to")?, num(a, "t")?);
    let (x, y) = (channels(from)?, channels(to)?);
    let k = t.clamp(0.0, 1.0);
    if k.is_nan() {
        // Math.round(NaN).toString(16) is "NaN" for every channel.
        return Ok(s("#NaNNaNNaN"));
    }
    let hex: String = (0..3).map(|i| format!("{:02x}", js::round(x[i] + (y[i] - x[i]) * k) as u8)).collect();
    Ok(s(format!("#{hex}")))
}
