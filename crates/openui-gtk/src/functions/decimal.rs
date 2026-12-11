//! Decimal digit strings: the rounding `Intl.NumberFormat`, `Number#toFixed` and
//! `Number#toPrecision` do, without floating point error of our own.
//!
//! `Intl` (ICU) rounds the shortest decimal that reads back as the double (1.005 is "1.005", so
//! it rounds to 1.01); `toFixed` and `toPrecision` round the exact binary value (1.005 is
//! 1.00499999999999989..., so `toFixed(2)` is "1.00"). Both round halves away from zero.

/// A non-negative decimal number: `digits[..int_len]` before the point, the rest after it.
#[derive(Clone, Debug)]
pub(crate) struct Dec {
    digits: Vec<u8>,
    int_len: usize,
}

impl Dec {
    /// The shortest decimal that reads back as `x` (what ICU formats). `x` is finite and >= 0.
    pub(crate) fn shortest(x: f64) -> Dec {
        let sci = format!("{:e}", x.abs());
        let (mantissa, exponent) = sci.split_once('e').unwrap_or((&sci, "0"));
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
        Dec::from_scientific(digits, exponent)
    }

    /// The exact value of `x` (what `toFixed` and `toPrecision` round). `x` is finite and >= 0.
    pub(crate) fn exact(x: f64) -> Dec {
        let text = format!("{:.1100}", x.abs());
        let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
        let mut digits: Vec<u8> = int.bytes().map(|b| b - b'0').collect();
        let int_len = digits.len();
        digits.extend(frac.bytes().map(|b| b - b'0'));
        let mut dec = Dec { digits, int_len };
        dec.normalize();
        dec
    }

    /// `d.ddd x 10^exponent` as a decimal.
    fn from_scientific(mut digits: Vec<u8>, exponent: i32) -> Dec {
        if digits.iter().all(|d| *d == 0) {
            return Dec { digits: vec![0], int_len: 1 };
        }
        let point = exponent + 1; // digits before the point
        let int_len = if point <= 0 {
            let mut padded = vec![0; (-point) as usize];
            padded.append(&mut digits);
            digits = padded;
            digits.insert(0, 0);
            1
        } else if (point as usize) < digits.len() {
            point as usize
        } else {
            digits.resize(point as usize, 0);
            point as usize
        };
        let mut dec = Dec { digits, int_len };
        dec.normalize();
        dec
    }

    /// Drops leading zeros of the integer part (keeping one digit) and trailing fraction zeros.
    fn normalize(&mut self) {
        let lead = self.digits[..self.int_len].iter().take_while(|d| **d == 0).count().min(self.int_len - 1);
        self.digits.drain(..lead);
        self.int_len -= lead;
        while self.digits.len() > self.int_len && self.digits.last() == Some(&0) {
            self.digits.pop();
        }
    }

    /// Number of digits before the point (a value below 1 has 1).
    pub(crate) fn int_len(&self) -> usize {
        self.int_len
    }

    /// The decimal exponent of the first non-zero digit (0 for 1.x, -1 for 0.x, 3 for 1234).
    pub(crate) fn exponent10(&self) -> Option<i32> {
        let first = self.digits.iter().position(|d| *d != 0)?;
        Some(self.int_len as i32 - 1 - first as i32)
    }

    /// Multiplies by 10^k.
    pub(crate) fn shift(&mut self, k: i32) {
        let new_int = self.int_len as i32 + k;
        if new_int >= 1 {
            if self.digits.len() < new_int as usize {
                self.digits.resize(new_int as usize, 0);
            }
            self.int_len = new_int as usize;
        } else {
            let mut padded = vec![0; (1 - new_int) as usize];
            padded.append(&mut self.digits);
            self.digits = padded;
            self.int_len = 1;
        }
        self.normalize();
    }

    /// Rounds half up (away from zero) to `places` digits after the point; negative `places`
    /// round to tens, hundreds, ...
    pub(crate) fn round_to(&mut self, places: i32) {
        let keep = self.int_len as i32 + places;
        if keep >= self.digits.len() as i32 {
            return;
        }
        let round_up = keep >= 0 && self.digits[keep as usize] >= 5;
        let start = keep.max(0) as usize;
        for d in &mut self.digits[start..] {
            *d = 0;
        }
        if round_up {
            let mut i = start;
            loop {
                if i == 0 {
                    self.digits.insert(0, 1);
                    self.int_len += 1;
                    break;
                }
                i -= 1;
                if self.digits[i] == 9 {
                    self.digits[i] = 0;
                } else {
                    self.digits[i] += 1;
                    break;
                }
            }
        }
        if places >= 0 {
            self.digits.truncate(self.int_len + places as usize);
        }
        self.normalize();
    }

    /// The integer digits as text.
    fn int_text(&self) -> String {
        self.digits[..self.int_len].iter().map(|d| char::from(b'0' + d)).collect()
    }

    /// The fraction digits as text, with trailing zeros removed down to `min_frac` digits.
    fn frac_text(&self, min_frac: usize) -> String {
        let mut frac: Vec<u8> = self.digits[self.int_len.min(self.digits.len())..].to_vec();
        while frac.len() > min_frac && frac.last() == Some(&0) {
            frac.pop();
        }
        while frac.len() < min_frac {
            frac.push(0);
        }
        frac.iter().map(|d| char::from(b'0' + d)).collect()
    }

    /// `12345.6` as "12345.60" for `min_frac` 2, with `,` grouping when `group` is set.
    pub(crate) fn to_text(&self, min_frac: usize, group: bool) -> String {
        let int = self.int_text();
        let int = if group { group_thousands(&int) } else { int };
        let frac = self.frac_text(min_frac);
        if frac.is_empty() { int } else { format!("{int}.{frac}") }
    }

    /// Plain digits for parsing back to a double.
    pub(crate) fn to_parseable(&self) -> String {
        self.to_text(0, false)
    }
}

fn group_thousands(int: &str) -> String {
    let mut out = String::with_capacity(int.len() + int.len() / 3);
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `Number(x.toFixed(places))` as the text JS would give to `Number#toFixed` (0..=100 places).
pub(crate) fn to_fixed(x: f64, places: usize) -> String {
    let mut dec = Dec::exact(x);
    dec.round_to(places as i32);
    let text = dec.to_text(places, false);
    if x < 0.0 { format!("-{text}") } else { text }
}

/// `Number(x.toPrecision(sig))`: `x` rounded to `sig` significant digits, as a double.
pub(crate) fn round_significant(x: f64, sig: i32) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let mut dec = Dec::exact(x);
    let Some(e) = dec.exponent10() else { return x };
    dec.round_to(sig - 1 - e);
    let text = dec.to_parseable();
    let value: f64 = text.parse().unwrap_or(x.abs());
    if x < 0.0 { -value } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(x: f64, places: usize) -> String {
        to_fixed(x, places)
    }

    #[test]
    fn shortest_rounds_like_icu() {
        let mut d = Dec::shortest(1.005);
        d.round_to(2);
        assert_eq!(d.to_text(0, true), "1.01");
        let mut d = Dec::shortest(123456789012345678.0);
        d.round_to(0);
        assert_eq!(d.to_text(0, true), "123,456,789,012,345,680");
    }

    #[test]
    fn exact_rounds_like_to_fixed() {
        assert_eq!(fixed(1.005, 2), "1.00");
        assert_eq!(fixed(2.5, 0), "3");
        assert_eq!(fixed(0.000001, 7), "0.0000010");
        assert_eq!(fixed(1.45, 1), "1.4");
        assert_eq!(fixed(1e-10, 3), "0.000");
    }

    #[test]
    fn shift_moves_the_point() {
        let mut d = Dec::shortest(1234567.0);
        d.shift(-3);
        assert_eq!(d.to_text(0, false), "1234.567");
        let mut d = Dec::shortest(5.0);
        d.shift(-3);
        assert_eq!(d.to_text(0, false), "0.005");
        let mut d = Dec::shortest(0.5);
        d.shift(3);
        assert_eq!(d.to_text(0, false), "500");
    }

    #[test]
    fn significant_digits() {
        assert_eq!(round_significant(0.30000000000000004, 12), 0.3);
        assert_eq!(round_significant(123456789012.5, 12), 123456789013.0);
        assert_eq!(round_significant(123456789012.4, 12), 123456789012.0);
    }
}
