//! Pure SVG geometry (no GTK): view boxes, point lists, transforms and path data, validated
//! the way upstream `lib/Svg/helpers.ts`, `Path.tsx`, `G.tsx` and `components/Svg` do, and
//! normalized to absolute move/line/cubic/close segments that Cairo draws directly.
//!
//! Only geometry crosses this boundary: nothing here can reference a file, URL, font or
//! script, so external references, `<script>`, `foreignObject` and DTDs cannot occur.

/// Longest `d`/`points` string accepted (upstream `ok()`: `length < 20000`).
pub const MAX_DATA_LEN: usize = 20_000;
/// Most segments one path may produce (arcs expand to up to four cubics each).
pub const MAX_SEGMENTS: usize = 20_000;

/// A 2D affine transform `[a b c d e f]` (SVG `matrix()` order).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine(pub [f64; 6]);

impl Default for Affine {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine {
    pub const IDENTITY: Affine = Affine([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn translate(x: f64, y: f64) -> Self {
        Affine([1.0, 0.0, 0.0, 1.0, x, y])
    }

    pub fn scale(x: f64, y: f64) -> Self {
        Affine([x, 0.0, 0.0, y, 0.0, 0.0])
    }

    pub fn rotate_deg(deg: f64) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        Affine([c, s, -s, c, 0.0, 0.0])
    }

    /// `self` then `other` applied to a point: `other(self(p))` is `self.then(other)`.
    /// SVG `transform="A B"` maps a point with `A(B(p))`, i.e. `B.then(A)`.
    pub fn then(&self, o: &Affine) -> Affine {
        let [a, b, c, d, e, f] = self.0;
        let [oa, ob, oc, od, oe, of] = o.0;
        Affine([
            oa * a + oc * b,
            ob * a + od * b,
            oa * c + oc * d,
            ob * c + od * d,
            oa * e + oc * f + oe,
            ob * e + od * f + of,
        ])
    }

    #[cfg(test)]
    pub fn apply(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
}

/// `minX minY width height`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl ViewBox {
    pub const DEFAULT: ViewBox = ViewBox { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };

    /// Parses four numbers separated by spaces or commas; anything else (or a non-positive
    /// size) gives the default `0 0 100 100`, like upstream.
    pub fn parse(s: &str) -> ViewBox {
        if s.len() >= MAX_DATA_LEN {
            return Self::DEFAULT;
        }
        let nums: Vec<f64> = s
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .map(|t| t.parse::<f64>())
            .collect::<Result<_, _>>()
            .unwrap_or_default();
        match nums.as_slice() {
            [x, y, w, h] if nums.iter().all(|n| n.is_finite()) && *w > 0.0 && *h > 0.0 => {
                ViewBox { x: *x, y: *y, w: *w, h: *h }
            }
            _ => Self::DEFAULT,
        }
    }

    /// The transform that fits this box into `width`×`height` px, centered
    /// (`preserveAspectRatio="xMidYMid meet"`).
    pub fn fit(&self, width: f64, height: f64) -> Affine {
        let s = (width / self.w).min(height / self.h);
        let tx = (width - self.w * s) / 2.0 - self.x * s;
        let ty = (height - self.h * s) / 2.0 - self.y * s;
        Affine([s, 0.0, 0.0, s, tx, ty])
    }
}

/// A finite number or `None` (upstream `n()`).
pub fn finite(v: Option<f64>) -> Option<f64> {
    v.filter(|n| n.is_finite())
}

/// Opacity clamped to 0..1 (upstream `opacity()`).
pub fn opacity(v: Option<f64>) -> f64 {
    finite(v).map_or(1.0, |o| o.clamp(0.0, 1.0))
}

/// `points="0,0 10,5 20,0"`. Only digits, whitespace, `,`, `.`, `e`, `E`, `+`, `-` are allowed
/// (upstream `POINTS`); otherwise `None`. An odd trailing coordinate is ignored (SVG rules).
pub fn parse_points(s: &str) -> Option<Vec<(f64, f64)>> {
    if s.len() >= MAX_DATA_LEN || !s.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || ",.eE+-".contains(c)) {
        return None;
    }
    let mut lx = Lexer::new(s);
    let mut nums = Vec::new();
    while lx.skip_sep() {
        match lx.number() {
            Some(n) => nums.push(n),
            None => break,
        }
    }
    Some(nums.as_chunks::<2>().0.iter().map(|p| (p[0], p[1])).collect())
}

/// An SVG transform list (`translate`, `rotate`, `scale`, `skewX`, `skewY`, `matrix`). A list
/// with an unknown function, a wrong argument count or a non-number is dropped entirely
/// (`None`), like upstream `G.tsx`, so a value built from state that is not set yet never
/// draws half-transformed.
pub fn parse_transform(s: &str) -> Option<Affine> {
    if s.len() > 500 {
        return None;
    }
    let mut out = Affine::IDENTITY;
    let mut rest = s.trim();
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let name = rest[..open].trim();
        let close = rest[open..].find(')')? + open;
        let args_text = &rest[open + 1..close];
        if args_text.contains('(') || !name.chars().all(|c| c.is_ascii_alphabetic()) || name.is_empty() {
            return None;
        }
        let args: Vec<f64> = args_text
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .map(|t| t.parse::<f64>().ok().filter(|n| n.is_finite()))
            .collect::<Option<_>>()?;
        let m = match (name, args.as_slice()) {
            ("translate", [x]) => Affine::translate(*x, 0.0),
            ("translate", [x, y]) => Affine::translate(*x, *y),
            ("scale", [s]) => Affine::scale(*s, *s),
            ("scale", [x, y]) => Affine::scale(*x, *y),
            ("rotate", [a]) => Affine::rotate_deg(*a),
            ("rotate", [a, cx, cy]) => {
                Affine::translate(-cx, -cy).then(&Affine::rotate_deg(*a)).then(&Affine::translate(*cx, *cy))
            }
            ("skewX", [a]) => Affine([1.0, 0.0, a.to_radians().tan(), 1.0, 0.0, 0.0]),
            ("skewY", [a]) => Affine([1.0, a.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            ("matrix", [a, b, c, d, e, f]) => Affine([*a, *b, *c, *d, *e, *f]),
            _ => return None,
        };
        // "A B": B applies first.
        out = m.then(&out);
        rest = rest[close + 1..].trim_start_matches(|c: char| c.is_whitespace() || c == ',');
    }
    Some(out)
}

/// A normalized path segment in absolute coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(f64, f64),
    Line(f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

/// Why a path draws nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathError {
    /// Longer than [`MAX_DATA_LEN`].
    TooLong,
    /// A character that is not path data (upstream `PATH` regex).
    InvalidCharacter(char),
    /// The last command is cut off (e.g. mid-stream `A 18 18 0 0 1 24`).
    Incomplete,
    /// More than [`MAX_SEGMENTS`] segments.
    TooManySegments,
}

/// Parses SVG path data. Invalid characters, a cut-off last command or an over-budget path
/// draw nothing (`Err`), like upstream `Path.tsx`. An error in the middle (a command letter
/// with the wrong arguments) keeps the segments before it, as browsers render up to the error.
pub fn parse_path(d: &str) -> Result<Vec<Seg>, PathError> {
    if d.len() >= MAX_DATA_LEN {
        return Err(PathError::TooLong);
    }
    if let Some(c) =
        d.chars().find(|c| !(c.is_ascii_digit() || c.is_whitespace() || "MmLlHhVvCcSsQqTtAaZz,.eE+-".contains(*c)))
    {
        return Err(PathError::InvalidCharacter(c));
    }
    if !last_command_complete(d) {
        return Err(PathError::Incomplete);
    }
    let mut out = Vec::new();
    let mut lx = Lexer::new(d);
    let (mut cx, mut cy) = (0.0, 0.0); // current point
    let (mut sx, mut sy) = (0.0, 0.0); // subpath start
    let mut last_ctrl: Option<(char, f64, f64)> = None; // for S/T reflection
    let mut cmd: Option<char> = None;
    loop {
        if !lx.skip_sep() {
            break;
        }
        let c = match lx.peek() {
            Some(ch) if ch.is_ascii_alphabetic() && ch != 'e' && ch != 'E' => {
                lx.bump();
                ch
            }
            Some(_) => match cmd {
                // Implicit repetition; after M it is L (after m, l).
                Some('M') => 'L',
                Some('m') => 'l',
                Some('Z' | 'z') | None => break,
                Some(c) => c,
            },
            None => break,
        };
        if out.is_empty() && !matches!(c, 'M' | 'm') {
            break; // a path must start with a move
        }
        let rel = c.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        let upper = c.to_ascii_uppercase();
        let ok = match upper {
            'Z' => {
                out.push(Seg::Close);
                cx = sx;
                cy = sy;
                last_ctrl = None;
                true
            }
            'M' => match lx.nums::<2>() {
                Some([x, y]) => {
                    cx = ox + x;
                    cy = oy + y;
                    sx = cx;
                    sy = cy;
                    out.push(Seg::Move(cx, cy));
                    last_ctrl = None;
                    true
                }
                None => false,
            },
            'L' => match lx.nums::<2>() {
                Some([x, y]) => {
                    cx = ox + x;
                    cy = oy + y;
                    out.push(Seg::Line(cx, cy));
                    last_ctrl = None;
                    true
                }
                None => false,
            },
            'H' => match lx.nums::<1>() {
                Some([x]) => {
                    cx = if rel { cx + x } else { x };
                    out.push(Seg::Line(cx, cy));
                    last_ctrl = None;
                    true
                }
                None => false,
            },
            'V' => match lx.nums::<1>() {
                Some([y]) => {
                    cy = if rel { cy + y } else { y };
                    out.push(Seg::Line(cx, cy));
                    last_ctrl = None;
                    true
                }
                None => false,
            },
            'C' => match lx.nums::<6>() {
                Some([x1, y1, x2, y2, x, y]) => {
                    let (x1, y1, x2, y2) = (ox + x1, oy + y1, ox + x2, oy + y2);
                    cx = ox + x;
                    cy = oy + y;
                    out.push(Seg::Cubic(x1, y1, x2, y2, cx, cy));
                    last_ctrl = Some(('C', x2, y2));
                    true
                }
                None => false,
            },
            'S' => match lx.nums::<4>() {
                Some([x2, y2, x, y]) => {
                    let (x1, y1) = match last_ctrl {
                        Some(('C', px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                        _ => (cx, cy),
                    };
                    let (x2, y2) = (ox + x2, oy + y2);
                    cx = ox + x;
                    cy = oy + y;
                    out.push(Seg::Cubic(x1, y1, x2, y2, cx, cy));
                    last_ctrl = Some(('C', x2, y2));
                    true
                }
                None => false,
            },
            'Q' => match lx.nums::<4>() {
                Some([qx, qy, x, y]) => {
                    let (qx, qy) = (ox + qx, oy + qy);
                    let (ex, ey) = (ox + x, oy + y);
                    out.push(quad(cx, cy, qx, qy, ex, ey));
                    cx = ex;
                    cy = ey;
                    last_ctrl = Some(('Q', qx, qy));
                    true
                }
                None => false,
            },
            'T' => match lx.nums::<2>() {
                Some([x, y]) => {
                    let (qx, qy) = match last_ctrl {
                        Some(('Q', px, py)) => (2.0 * cx - px, 2.0 * cy - py),
                        _ => (cx, cy),
                    };
                    let (ex, ey) = (ox + x, oy + y);
                    out.push(quad(cx, cy, qx, qy, ex, ey));
                    cx = ex;
                    cy = ey;
                    last_ctrl = Some(('Q', qx, qy));
                    true
                }
                None => false,
            },
            'A' => match lx.arc_args() {
                Some([rx, ry, rot, large, sweep, x, y]) => {
                    let (ex, ey) = (ox + x, oy + y);
                    arc_to_cubics(cx, cy, rx, ry, rot, large != 0.0, sweep != 0.0, ex, ey, &mut out);
                    cx = ex;
                    cy = ey;
                    last_ctrl = None;
                    true
                }
                None => false,
            },
            _ => false,
        };
        if !ok {
            break; // render up to the error
        }
        if out.len() > MAX_SEGMENTS {
            return Err(PathError::TooManySegments);
        }
        cmd = Some(c);
    }
    Ok(out)
}

fn quad(x0: f64, y0: f64, qx: f64, qy: f64, x: f64, y: f64) -> Seg {
    Seg::Cubic(
        x0 + 2.0 / 3.0 * (qx - x0),
        y0 + 2.0 / 3.0 * (qy - y0),
        x + 2.0 / 3.0 * (qx - x),
        y + 2.0 / 3.0 * (qy - y),
        x,
        y,
    )
}

/// SVG arc (endpoint parameterization, spec F.6.5/F.6.6) as cubic Béziers of at most 90° each.
#[allow(clippy::too_many_arguments)]
pub fn arc_to_cubics(
    x1: f64,
    y1: f64,
    rx: f64,
    ry: f64,
    rot_deg: f64,
    large: bool,
    sweep: bool,
    x2: f64,
    y2: f64,
    out: &mut Vec<Seg>,
) {
    if (x1 - x2).abs() < 1e-12 && (y1 - y2).abs() < 1e-12 {
        return; // identical endpoints: the arc is omitted
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-12 || ry < 1e-12 {
        out.push(Seg::Line(x2, y2));
        return;
    }
    let (sin_p, cos_p) = rot_deg.to_radians().sin_cos();
    let dx = (x1 - x2) / 2.0;
    let dy = (y1 - y2) / 2.0;
    let x1p = cos_p * dx + sin_p * dy;
    let y1p = -sin_p * dx + cos_p * dy;
    // Scale up radii that are too small (F.6.6).
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = if den == 0.0 { 0.0 } else { (num / den).max(0.0).sqrt() };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cos_p * cxp - sin_p * cyp + (x1 + x2) / 2.0;
    let cy = sin_p * cxp + cos_p * cyp + (y1 + y2) / 2.0;
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = angle(1.0, 0.0, ux, uy);
    let mut delta = angle(ux, uy, vx, vy);
    let tau = std::f64::consts::TAU;
    if !sweep && delta > 0.0 {
        delta -= tau;
    } else if sweep && delta < 0.0 {
        delta += tau;
    }
    let n = (delta.abs() / (std::f64::consts::FRAC_PI_2) - 1e-9).ceil().max(1.0) as usize;
    let step = delta / n as f64;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |t: f64| {
        let (s, c) = t.sin_cos();
        (cx + rx * c * cos_p - ry * s * sin_p, cy + rx * c * sin_p + ry * s * cos_p)
    };
    let deriv = |t: f64| {
        let (s, c) = t.sin_cos();
        (-rx * s * cos_p - ry * c * sin_p, -rx * s * sin_p + ry * c * cos_p)
    };
    let mut t = theta1;
    for i in 0..n {
        let t2 = t + step;
        let p0 = point(t);
        let p3 = if i + 1 == n { (x2, y2) } else { point(t2) };
        let d0 = deriv(t);
        let d3 = deriv(t2);
        out.push(Seg::Cubic(p0.0 + k * d0.0, p0.1 + k * d0.1, p3.0 - k * d3.0, p3.1 - k * d3.1, p3.0, p3.1));
        t = t2;
    }
}

/// Whether the last command has whole sets of arguments (upstream `complete()`): a `d` cut
/// off mid-stream draws nothing instead of a half shape.
fn last_command_complete(d: &str) -> bool {
    let Some(pos) = d.rfind(|c: char| "MmLlHhVvCcSsQqTtAaZz".contains(c)) else {
        return d.trim().is_empty();
    };
    let letter = d[pos..].chars().next().unwrap_or('Z');
    let arity = match letter.to_ascii_lowercase() {
        'm' | 'l' | 't' => 2,
        'h' | 'v' => 1,
        'c' => 6,
        's' | 'q' => 4,
        'a' => 7,
        _ => 0,
    };
    let rest = &d[pos + 1..];
    if rest.trim_end().ends_with(['.', 'e', 'E', '+', '-']) {
        return false;
    }
    let mut lx = Lexer::new(rest);
    let mut count = 0usize;
    while lx.skip_sep() {
        let flag_slot = arity == 7 && matches!(count % 7, 3 | 4);
        let ok = if flag_slot { lx.flag().is_some() } else { lx.number().is_some() };
        if !ok {
            return false;
        }
        count += 1;
    }
    if arity == 0 { count == 0 } else { count > 0 && count.is_multiple_of(arity) }
}

/// A tiny tokenizer for SVG numbers and flags.
struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Lexer<'a> {
    fn new(s: &'a str) -> Self {
        Self { s: s.as_bytes(), i: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).map(|b| *b as char)
    }

    fn bump(&mut self) {
        self.i += 1;
    }

    /// Skips whitespace and commas; false at the end.
    fn skip_sep(&mut self) -> bool {
        while let Some(c) = self.peek() {
            if c.is_ascii_whitespace() || c == ',' {
                self.i += 1;
            } else {
                break;
            }
        }
        self.i < self.s.len()
    }

    fn number(&mut self) -> Option<f64> {
        let start = self.i;
        let mut j = self.i;
        let at = |j: usize| self.s.get(j).copied();
        if matches!(at(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let mut digits = 0;
        while matches!(at(j), Some(b'0'..=b'9')) {
            j += 1;
            digits += 1;
        }
        if at(j) == Some(b'.') {
            j += 1;
            while matches!(at(j), Some(b'0'..=b'9')) {
                j += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return None;
        }
        if matches!(at(j), Some(b'e' | b'E')) {
            let mut k = j + 1;
            if matches!(at(k), Some(b'+' | b'-')) {
                k += 1;
            }
            let exp_start = k;
            while matches!(at(k), Some(b'0'..=b'9')) {
                k += 1;
            }
            if k > exp_start {
                j = k;
            }
        }
        let text = std::str::from_utf8(&self.s[start..j]).ok()?;
        let n = text.parse::<f64>().ok().filter(|n| n.is_finite())?;
        self.i = j;
        Some(n)
    }

    fn flag(&mut self) -> Option<f64> {
        match self.peek() {
            Some('0') => {
                self.i += 1;
                Some(0.0)
            }
            Some('1') => {
                self.i += 1;
                Some(1.0)
            }
            _ => None,
        }
    }

    fn nums<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut out = [0.0; N];
        for slot in out.iter_mut() {
            self.skip_sep();
            *slot = self.number()?;
        }
        Some(out)
    }

    fn arc_args(&mut self) -> Option<[f64; 7]> {
        let mut out = [0.0; 7];
        for (k, slot) in out.iter_mut().enumerate() {
            self.skip_sep();
            *slot = if k == 3 || k == 4 { self.flag()? } else { self.number()? };
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[derive(Debug)]
    struct Bounds {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    }

    /// Bounds of the drawn outline under `m` (cubics sampled at 32 points).
    fn segments_bounds(segs: &[Seg], m: &Affine) -> Bounds {
        let mut b = Bounds { x0: f64::INFINITY, y0: f64::INFINITY, x1: f64::NEG_INFINITY, y1: f64::NEG_INFINITY };
        let mut add = |p: (f64, f64)| {
            let (x, y) = m.apply(p);
            b.x0 = b.x0.min(x);
            b.y0 = b.y0.min(y);
            b.x1 = b.x1.max(x);
            b.y1 = b.y1.max(y);
        };
        let mut cur = (0.0, 0.0);
        for s in segs {
            match *s {
                Seg::Move(x, y) | Seg::Line(x, y) => {
                    cur = (x, y);
                    add(cur);
                }
                Seg::Cubic(ax, ay, bx, by, x, y) => {
                    for i in 1..=32 {
                        let t = i as f64 / 32.0;
                        let u = 1.0 - t;
                        let px = u * u * u * cur.0 + 3.0 * u * u * t * ax + 3.0 * u * t * t * bx + t * t * t * x;
                        let py = u * u * u * cur.1 + 3.0 * u * u * t * ay + 3.0 * u * t * t * by + t * t * t * y;
                        add((px, py));
                    }
                    cur = (x, y);
                }
                Seg::Close => {}
            }
        }
        b
    }

    #[test]
    fn view_box_parses_or_falls_back() {
        assert_eq!(ViewBox::parse("0 0 240 160"), ViewBox { x: 0.0, y: 0.0, w: 240.0, h: 160.0 });
        assert_eq!(ViewBox::parse("-10,-5, 20 10"), ViewBox { x: -10.0, y: -5.0, w: 20.0, h: 10.0 });
        assert_eq!(ViewBox::parse("0 0 100"), ViewBox::DEFAULT);
        assert_eq!(ViewBox::parse("0 0 -1 5"), ViewBox::DEFAULT);
        assert_eq!(ViewBox::parse("url(#x)"), ViewBox::DEFAULT);
        // meet: a 200x100 box in 100x100 px scales by 0.5 and centers vertically.
        let m = ViewBox::parse("0 0 200 100").fit(100.0, 100.0);
        assert_eq!(m.apply((0.0, 0.0)), (0.0, 25.0));
        assert_eq!(m.apply((200.0, 100.0)), (100.0, 75.0));
    }

    #[test]
    fn points_validate_like_upstream() {
        assert_eq!(parse_points("0,0 10,5 20,0"), Some(vec![(0.0, 0.0), (10.0, 5.0), (20.0, 0.0)]));
        assert_eq!(parse_points("1e1,-2 3"), Some(vec![(10.0, -2.0)]));
        assert_eq!(parse_points("0,0 url(x)"), None);
        assert_eq!(parse_points(""), Some(vec![]));
    }

    #[test]
    fn transforms_compose_and_reject_bad_arity() {
        let t = parse_transform("translate(10 0)").unwrap();
        assert_eq!(t.apply((1.0, 1.0)), (11.0, 1.0));
        let r = parse_transform("rotate(90 50 50)").unwrap();
        let p = r.apply((100.0, 50.0));
        assert!(close(p.0, 50.0) && close(p.1, 100.0), "{p:?}");
        // "translate scale": scale first, then translate.
        let ts = parse_transform("translate(10,20) scale(2)").unwrap();
        assert_eq!(ts.apply((1.0, 1.0)), (12.0, 22.0));
        let m = parse_transform("matrix(1 0 0 1 5 6)").unwrap();
        assert_eq!(m.apply((0.0, 0.0)), (5.0, 6.0));
        let skew = parse_transform("skewX(45)").unwrap();
        let p = skew.apply((0.0, 10.0));
        assert!(close(p.0, 10.0));
        for bad in ["rotate( 90 80)", "translate(1 2 3)", "scale()", "foo(1)", "translate(1", "rotate(NaN)", ""] {
            assert_eq!(parse_transform(bad), None, "{bad}");
        }
        assert_eq!(parse_transform(&"translate(1) ".repeat(100)), None, "over 500 chars");
    }

    #[test]
    fn path_commands_normalize_to_absolute() {
        let segs = parse_path("M10 10 h 10 v10 H 10 z m 5 5 l 1 1").unwrap();
        assert_eq!(
            segs,
            vec![
                Seg::Move(10.0, 10.0),
                Seg::Line(20.0, 10.0),
                Seg::Line(20.0, 20.0),
                Seg::Line(10.0, 20.0),
                Seg::Close,
                Seg::Move(15.0, 15.0),
                Seg::Line(16.0, 16.0),
            ]
        );
        // Implicit lineto after moveto, compact numbers, exponent.
        let segs = parse_path("M0,0 10,10-5.5.5e1").unwrap();
        assert_eq!(segs, vec![Seg::Move(0.0, 0.0), Seg::Line(10.0, 10.0), Seg::Line(-5.5, 5.0)]);
        // Quadratic and smooth curves become cubics ending at the right points.
        let segs = parse_path("M0 0 Q 10 10 20 0 T 40 0 C 40 10 50 10 50 0 S 60 -10 70 0").unwrap();
        assert_eq!(segs.len(), 5);
        assert!(matches!(segs[2], Seg::Cubic(.., x, y) if close(x, 40.0) && close(y, 0.0)));
        // T reflects the previous Q control point (10,10) about (20,0) → (30,-10).
        if let Seg::Cubic(x1, y1, ..) = segs[2] {
            assert!(close(x1, 20.0 + 2.0 / 3.0 * 10.0) && close(y1, -20.0 / 3.0));
        }
        if let Seg::Cubic(x1, y1, ..) = segs[4] {
            assert!(close(x1, 50.0) && close(y1, -10.0), "S reflects C's second control point");
        }
    }

    #[test]
    fn arcs_are_exact_and_flags_may_touch() {
        // Half circle from (0,50) to (100,50), radius 50, sweep 1 → passes through (50,0)? In SVG
        // y-down coordinates sweep=1 runs clockwise, through the top (50, 0).
        let segs = parse_path("M0 50 A50 50 0 0 1 100 50").unwrap();
        let b = segments_bounds(&segs, &Affine::IDENTITY);
        assert!(close(b.x0, 0.0) && close(b.x1, 100.0));
        assert!((b.y0 - 0.0).abs() < 0.05 && close(b.y1, 50.0), "{b:?}");
        // Flags written without separators: "0 01 240 98" style.
        let segs = parse_path("M10 10 a5 5 0 0110 0").unwrap();
        assert!(matches!(segs.last(), Some(Seg::Cubic(.., x, y)) if close(*x, 20.0) && close(*y, 10.0)));
        // Radii too small are scaled up; zero radius is a line.
        assert!(parse_path("M0 0 A1 1 0 0 1 100 0").unwrap().len() > 1);
        assert_eq!(parse_path("M0 0 A0 5 0 0 1 10 0").unwrap()[1], Seg::Line(10.0, 0.0));
        // A full circle as two arcs (a common donut idiom).
        let segs = parse_path("M50 0 A50 50 0 1 1 50 100 A50 50 0 1 1 50 0 Z").unwrap();
        let b = segments_bounds(&segs, &Affine::IDENTITY);
        assert!((b.x0 - 0.0).abs() < 0.05 && (b.x1 - 100.0).abs() < 0.05, "{b:?}");
    }

    #[test]
    fn malformed_paths_draw_nothing_or_up_to_the_error() {
        assert_eq!(parse_path("M 10 10 L 20 20 <script>"), Err(PathError::InvalidCharacter('<')));
        assert_eq!(parse_path("M0 0 L url(#a)"), Err(PathError::InvalidCharacter('u')));
        assert_eq!(parse_path("M0 0 A 18 18 0 0 1 24"), Err(PathError::Incomplete));
        assert_eq!(parse_path("M0 0 L 1."), Err(PathError::Incomplete));
        assert_eq!(parse_path("M0 0 L 1 2 3"), Err(PathError::Incomplete));
        assert_eq!(parse_path(&"M0 0 ".repeat(5000)), Err(PathError::TooLong));
        // Valid characters, error in the middle: keep what came before.
        assert_eq!(parse_path("M0 0 L 10 10 L 5 Z").unwrap(), vec![Seg::Move(0.0, 0.0), Seg::Line(10.0, 10.0)]);
        // No leading move: nothing.
        assert_eq!(parse_path("L 10 10").unwrap(), vec![]);
        assert_eq!(parse_path("").unwrap(), vec![]);
        // A bad arc flag in the last command: incomplete, nothing draws (upstream `complete()`).
        assert_eq!(parse_path("M0 0 A5 5 0 2 1 10 0"), Err(PathError::Incomplete));
        // ... and in an earlier command: drawn up to it.
        assert_eq!(parse_path("M0 0 A5 5 0 2 1 10 0 L 5 5").unwrap(), vec![Seg::Move(0.0, 0.0)]);
    }

    #[test]
    fn segment_budget_is_enforced() {
        let d = format!("M0 0{}", " A1 1 0 1 1 0 1 A1 1 0 1 1 0 0".repeat(600));
        assert!(d.len() < MAX_DATA_LEN);
        assert!(parse_path(&d).is_ok());
        let d = format!("M0 0{}", " l1 1".repeat(3900));
        assert!(parse_path(&d).unwrap().len() == 3901);
    }

    #[test]
    fn bounds_follow_transforms() {
        let segs = parse_path("M0 0 L10 0 L10 10 Z").unwrap();
        let m = parse_transform("translate(5 5) scale(2)").unwrap();
        let b = segments_bounds(&segs, &m);
        assert_eq!((b.x0, b.y0, b.x1, b.y1), (5.0, 5.0, 25.0, 25.0));
        let r = parse_transform("rotate(45)").unwrap();
        let b = segments_bounds(&parse_path("M0 0 L10 0").unwrap(), &r);
        assert!(close(b.x1, 10.0 / 2f64.sqrt()) && close(b.y1, 10.0 / 2f64.sqrt()));
    }
}
