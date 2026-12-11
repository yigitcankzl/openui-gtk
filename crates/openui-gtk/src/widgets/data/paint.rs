//! Colors for Cairo drawings and number formatting shared by the data widgets.
//!
//! Colors follow the widget's CSS `color` (the theme's ink), so drawings switch with the GTK
//! theme and the view's light/dark classes without being recreated. Model-written colors are
//! a token (`ink`, `muted`, `chart1`...) or a CSS color parsed by GDK; anything that could load
//! a resource (`url(`, `var(`...) is rejected, as upstream `shared/props.ts` does.

use gtk::gdk::RGBA;
use gtk::prelude::*;

/// The six chart colors (upstream `tokens.chart1`..`chart6`, same in light and dark).
pub const CHART: [(f32, f32, f32); 6] = [
    (0x02 as f32 / 255.0, 0x85 as f32 / 255.0, 0xff as f32 / 255.0),
    (0x00 as f32 / 255.0, 0xa6 as f32 / 255.0, 0x7d as f32 / 255.0),
    (0x8b as f32 / 255.0, 0x5c as f32 / 255.0, 0xf6 as f32 / 255.0),
    (0xf4 as f32 / 255.0, 0xa3 as f32 / 255.0, 0x40 as f32 / 255.0),
    (0xe4 as f32 / 255.0, 0x6d as f32 / 255.0, 0x91 as f32 / 255.0),
    (0x4b as f32 / 255.0, 0x9c as f32 / 255.0, 0xa6 as f32 / 255.0),
];

/// The colors a drawing needs, read from a widget when it draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// Text color of the theme.
    pub ink: RGBA,
    /// Whether the theme is dark (light ink).
    pub dark: bool,
}

impl Palette {
    /// The palette of `widget` (its CSS color decides light or dark).
    pub fn of(widget: &impl IsA<gtk::Widget>) -> Self {
        Self::from_ink(widget.as_ref().color())
    }

    pub fn from_ink(ink: RGBA) -> Self {
        let lum = 0.2126 * ink.red() + 0.7152 * ink.green() + 0.0722 * ink.blue();
        Self { ink, dark: lum > 0.5 }
    }

    pub fn light() -> Self {
        Self::from_ink(RGBA::new(0.012, 0.012, 0.012, 1.0))
    }

    #[cfg(test)]
    pub fn dark() -> Self {
        Self::from_ink(RGBA::new(0.95, 0.95, 0.95, 1.0))
    }

    /// The ink at a given alpha.
    pub fn ink_alpha(&self, a: f32) -> RGBA {
        RGBA::new(self.ink.red(), self.ink.green(), self.ink.blue(), self.ink.alpha() * a)
    }

    pub fn muted(&self) -> RGBA {
        self.ink_alpha(0.62)
    }

    pub fn faint(&self) -> RGBA {
        self.ink_alpha(0.45)
    }

    /// Hairlines (grid, borders).
    pub fn border(&self) -> RGBA {
        self.ink_alpha(0.1)
    }

    /// The page background the drawing sits on (for separators and tooltips).
    pub fn canvas(&self) -> RGBA {
        if self.dark { hex(0x24, 0x24, 0x24) } else { hex(0xfd, 0xfd, 0xfd) }
    }

    /// The n-th chart color (repeats after six).
    pub fn chart(&self, i: usize) -> RGBA {
        let (r, g, b) = CHART[i % CHART.len()];
        RGBA::new(r, g, b, 1.0)
    }

    /// A color token, or `None` when `name` is not one.
    pub fn token(&self, name: &str) -> Option<RGBA> {
        let d = self.dark;
        Some(match name {
            "ink" | "info" => self.ink,
            "muted" => self.muted(),
            "faint" => self.faint(),
            "canvas" => self.canvas(),
            "surface" => self.ink_alpha(0.04),
            "surface-strong" => self.ink_alpha(0.08),
            "border" => self.ink_alpha(0.08),
            "success" => {
                if d {
                    hex(0x73, 0xcf, 0x8c)
                } else {
                    hex(0x16, 0x65, 0x34)
                }
            }
            "warning" => {
                if d {
                    hex(0xee, 0xb1, 0x54)
                } else {
                    hex(0x85, 0x4d, 0x0f)
                }
            }
            "danger" => {
                if d {
                    hex(0xf9, 0x77, 0x70)
                } else {
                    hex(0xb9, 0x1c, 0x1c)
                }
            }
            "purple" => {
                if d {
                    hex(0xc2, 0x94, 0xfb)
                } else {
                    hex(0x6b, 0x21, 0xa8)
                }
            }
            "pink" => {
                if d {
                    hex(0xfa, 0x89, 0xa7)
                } else {
                    hex(0x9d, 0x17, 0x4d)
                }
            }
            _ => {
                let n = name.strip_prefix("chart")?.parse::<usize>().ok()?;
                if !(1..=6).contains(&n) {
                    return None;
                }
                self.chart(n - 1)
            }
        })
    }

    /// A model-written color: a token, `currentColor`, `none`/`transparent` (alpha 0) or a CSS
    /// color. `None` for anything unsafe or unparsable (the caller uses its default).
    pub fn color(&self, value: &str) -> Option<RGBA> {
        let v = value.trim();
        if v.is_empty() || v.len() > 64 || !is_safe_css(v) {
            return None;
        }
        if let Some(t) = self.token(v) {
            return Some(t);
        }
        if v.eq_ignore_ascii_case("currentcolor") {
            return Some(self.ink);
        }
        if v.eq_ignore_ascii_case("none") {
            return Some(RGBA::new(0.0, 0.0, 0.0, 0.0));
        }
        RGBA::parse(v).ok()
    }
}

fn hex(r: u8, g: u8, b: u8) -> RGBA {
    RGBA::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
}

/// Rejects values that could load a resource or escape a declaration (upstream `UNSAFE_CSS`).
pub fn is_safe_css(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let funcs = ["url", "image", "image-set", "cross-fade", "element", "expression", "paint", "var", "attr", "env"];
    for f in funcs {
        let mut rest = lower.as_str();
        while let Some(i) = rest.find(f) {
            let after = rest[i + f.len()..].trim_start();
            if after.starts_with('(') {
                return false;
            }
            rest = &rest[i + f.len()..];
        }
    }
    !lower.contains("@import") && !lower.chars().any(|c| matches!(c, '\\' | ';' | '{' | '}' | '<' | '>'))
}

/// Sets a Cairo source color, multiplying its alpha by `alpha`.
pub fn set_source(cr: &gtk::cairo::Context, c: &RGBA, alpha: f64) {
    cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, c.alpha() as f64 * alpha);
}

/// A rounded rectangle path (radius clamped to half the shorter side).
pub fn rounded_rect(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let pi = std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -pi / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, pi / 2.0);
    cr.arc(x + r, y + h - r, r, pi / 2.0, pi);
    cr.arc(x + r, y + r, r, pi, 1.5 * pi);
    cr.close_path();
}

/// en-US grouping with at most `max_frac` fraction digits, like
/// `n.toLocaleString("en-US", { maximumFractionDigits })` (1234.5 → "1,234.5").
pub fn format_grouped(n: f64, max_frac: usize) -> String {
    if !n.is_finite() {
        return if n.is_nan() {
            "NaN".into()
        } else if n > 0.0 {
            "∞".into()
        } else {
            "-∞".into()
        };
    }
    let s = format!("{:.*}", max_frac, n.abs());
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), f.trim_end_matches('0').to_string()),
        None => (s, String::new()),
    };
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let negative = n < 0.0 && (grouped != "0" || !frac.is_empty());
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&grouped);
    if !frac.is_empty() {
        out.push('.');
        out.push_str(&frac);
    }
    out
}

/// Compact en-US notation like `Intl.NumberFormat("en-US", {notation: "compact"})`:
/// 1234 → "1.2K", 15300 → "15K", 2500000 → "2.5M", 0.125 → "0.13".
pub fn format_compact(n: f64) -> String {
    if !n.is_finite() {
        return format_grouped(n, 0);
    }
    let a = n.abs();
    let units = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")];
    for (i, (scale, suffix)) in units.iter().enumerate() {
        if a >= *scale {
            let v = a / scale;
            let mut r = if v < 10.0 { (v * 10.0).round() / 10.0 } else { v.round() };
            let mut suffix = *suffix;
            // 999.6K rounds to 1000K: step up a unit, as Intl does.
            if r >= 1000.0 && i > 0 {
                r = 1.0;
                suffix = units[i - 1].1;
            }
            let sign = if n < 0.0 { "-" } else { "" };
            return format!("{sign}{}{suffix}", trim_number(r, 1));
        }
    }
    // Below 1000: two significant digits for small values, whole numbers from 100.
    let digits = if a >= 100.0 || a == 0.0 { 0 } else { (1 - a.log10().floor() as i32).max(0) as usize };
    let r = round_to(n, digits);
    trim_number(r, digits)
}

fn round_to(n: f64, digits: usize) -> f64 {
    let p = 10f64.powi(digits as i32);
    (n * p).round() / p
}

fn trim_number(n: f64, digits: usize) -> String {
    let s = format!("{:.*}", digits, n);
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouped_numbers_match_en_us() {
        assert_eq!(format_grouped(1234.5, 2), "1,234.5");
        assert_eq!(format_grouped(1234567.891, 2), "1,234,567.89");
        assert_eq!(format_grouped(-0.004, 2), "0");
        assert_eq!(format_grouped(-12.5, 2), "-12.5");
        assert_eq!(format_grouped(999.999, 2), "1,000");
        assert_eq!(format_grouped(0.0, 2), "0");
    }

    #[test]
    fn compact_numbers_match_intl() {
        assert_eq!(format_compact(999.0), "999");
        assert_eq!(format_compact(1000.0), "1K");
        assert_eq!(format_compact(1234.0), "1.2K");
        assert_eq!(format_compact(15300.0), "15K");
        assert_eq!(format_compact(153_000.0), "153K");
        assert_eq!(format_compact(999_960.0), "1M");
        assert_eq!(format_compact(2_500_000.0), "2.5M");
        assert_eq!(format_compact(-4_200.0), "-4.2K");
        assert_eq!(format_compact(0.125), "0.13");
        assert_eq!(format_compact(12.34), "12");
        assert_eq!(format_compact(1.234), "1.2");
        assert_eq!(format_compact(0.0), "0");
        assert_eq!(format_compact(3.2e9), "3.2B");
    }

    #[test]
    fn colors_resolve_tokens_and_css_and_reject_unsafe() {
        let p = Palette::light();
        assert_eq!(p.color("chart1"), Some(p.chart(0)));
        assert_eq!(p.color("ink"), Some(p.ink));
        assert!(p.color("#ff0000").is_some());
        assert!(p.color("rgb(10, 20, 30)").is_some());
        assert!(p.color("rebeccapurple").is_some());
        assert_eq!(p.color("none").map(|c| c.alpha()), Some(0.0));
        assert_eq!(p.color("url(http://x/a.svg)"), None);
        assert_eq!(p.color("var(--x)"), None);
        assert_eq!(p.color("red; background: blue"), None);
        assert_eq!(p.color("not-a-color"), None);
        assert!(Palette::dark().dark && !Palette::light().dark);
        assert_ne!(Palette::dark().token("success"), Palette::light().token("success"));
    }
}
