//! `new Date(text)` as V8 reads it: a port of V8's `DateParser` (`src/date/dateparser*.{h,cc}`),
//! the ES5 ISO 8601 date-time format first and then the legacy fallback that browsers share
//! ("Oct 9, 2026 9:30 PM EDT", "10/9/2026", "9 October", "1", "1,2,3", ...). The upstream date
//! functions call `new Date(value)` on any text that is not "YYYY-MM-DD", so reading text the
//! same way is what makes the date functions match.
//!
//! The port works on UTF-16 units like V8 and keeps its quirks: numbers keep their first nine
//! significant digits, words are matched by their first three letters, a lone number is a month
//! with day and year defaulting to 1 (so "1" is January 1, 2001), two-digit years below 50 are
//! 20xx and 50 to 99 are 19xx.

const NONE: i32 = i32::MAX;
const MAX_SIGNIFICANT_DIGITS: usize = 9;

/// The parsed fields; `utc_offset_secs` is `None` for local time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fields {
    pub year: i64,
    /// 0-based.
    pub month0: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub millisecond: i64,
    pub utc_offset_secs: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kw {
    Invalid,
    MonthName,
    TimeZoneName,
    TimeSeparator,
    AmPm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Invalid,
    Unknown,
    WhiteSpace,
    Number { value: i32, len: usize },
    Symbol(u16),
    EndOfInput,
    Keyword { kind: Kw, value: i32, len: usize },
}

impl Token {
    fn is_number(self) -> bool {
        matches!(self, Token::Number { .. })
    }
    fn number(self) -> i32 {
        match self {
            Token::Number { value, .. } => value,
            _ => 0,
        }
    }
    fn is_fixed_length_number(self, n: usize) -> bool {
        matches!(self, Token::Number { len, .. } if len == n)
    }
    fn is_symbol(self, c: u8) -> bool {
        self == Token::Symbol(u16::from(c))
    }
    fn is_ascii_sign(self) -> bool {
        self.is_symbol(b'+') || self.is_symbol(b'-')
    }
    fn ascii_sign(self) -> i32 {
        if self.is_symbol(b'-') { -1 } else { 1 }
    }
    fn is_keyword_z(self) -> bool {
        matches!(self, Token::Keyword { kind: Kw::TimeZoneName, value: 0, len: 1 })
    }
    fn is_time_separator(self) -> bool {
        matches!(self, Token::Keyword { kind: Kw::TimeSeparator, .. })
    }
}

/// ECMAScript `WhiteSpace` and `LineTerminator`.
fn is_space(c: u16) -> bool {
    matches!(
        c,
        0x09 | 0x0A | 0x0B | 0x0C | 0x0D | 0x20 | 0xA0 | 0x1680 | 0x2000
            ..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF
    )
}

const KEYWORDS: &[([u8; 3], Kw, i32)] = &[
    (*b"jan", Kw::MonthName, 1),
    (*b"feb", Kw::MonthName, 2),
    (*b"mar", Kw::MonthName, 3),
    (*b"apr", Kw::MonthName, 4),
    (*b"may", Kw::MonthName, 5),
    (*b"jun", Kw::MonthName, 6),
    (*b"jul", Kw::MonthName, 7),
    (*b"aug", Kw::MonthName, 8),
    (*b"sep", Kw::MonthName, 9),
    (*b"oct", Kw::MonthName, 10),
    (*b"nov", Kw::MonthName, 11),
    (*b"dec", Kw::MonthName, 12),
    (*b"am\0", Kw::AmPm, 0),
    (*b"pm\0", Kw::AmPm, 12),
    (*b"ut\0", Kw::TimeZoneName, 0),
    (*b"utc", Kw::TimeZoneName, 0),
    (*b"z\0\0", Kw::TimeZoneName, 0),
    (*b"gmt", Kw::TimeZoneName, 0),
    (*b"cdt", Kw::TimeZoneName, -5),
    (*b"cst", Kw::TimeZoneName, -6),
    (*b"edt", Kw::TimeZoneName, -4),
    (*b"est", Kw::TimeZoneName, -5),
    (*b"mdt", Kw::TimeZoneName, -6),
    (*b"mst", Kw::TimeZoneName, -7),
    (*b"pdt", Kw::TimeZoneName, -7),
    (*b"pst", Kw::TimeZoneName, -8),
    (*b"t\0\0", Kw::TimeSeparator, 0),
];

/// `KeywordTable::Lookup`: the first three units (lowercased with `| 0x20`, zero padded); a
/// longer word only matches a month name.
fn keyword(prefix: [u32; 3], len: usize) -> (Kw, i32) {
    for (word, kind, value) in KEYWORDS {
        if (0..3).all(|j| prefix[j] == u32::from(word[j])) && (len <= 3 || *kind == Kw::MonthName) {
            return (*kind, *value);
        }
    }
    (Kw::Invalid, 0)
}

struct Scanner<'a> {
    s: &'a [u16],
    pos: usize,
    next: Token,
}

impl<'a> Scanner<'a> {
    fn new(s: &'a [u16]) -> Self {
        let mut sc = Scanner { s, pos: 0, next: Token::EndOfInput };
        sc.next = sc.scan();
        sc
    }

    /// The current unit, 0 at the end (as V8's `InputReader`).
    fn ch(&self) -> u16 {
        self.s.get(self.pos).copied().unwrap_or(0)
    }

    fn is_digit(&self) -> bool {
        (u16::from(b'0')..=u16::from(b'9')).contains(&self.ch())
    }

    fn is_alpha_or_above(&self) -> bool {
        self.ch() >= u16::from(b'A')
    }

    fn scan(&mut self) -> Token {
        let start = self.pos;
        if self.pos >= self.s.len() {
            return Token::EndOfInput;
        }
        if self.is_digit() {
            // `ReadUnsignedNumeral`: leading zeros skipped, then at most nine digits kept.
            while self.ch() == u16::from(b'0') {
                self.pos += 1;
            }
            let (mut n, mut i) = (0i32, 0usize);
            while self.is_digit() {
                if i < MAX_SIGNIFICANT_DIGITS {
                    n = n * 10 + i32::from(self.ch() - u16::from(b'0'));
                }
                i += 1;
                self.pos += 1;
            }
            return Token::Number { value: n, len: self.pos - start };
        }
        for c in *b":-+.)" {
            if self.ch() == u16::from(c) {
                self.pos += 1;
                return Token::Symbol(u16::from(c));
            }
        }
        if self.is_alpha_or_above() && !is_space(self.ch()) {
            let mut prefix = [0u32; 3];
            let mut len = 0;
            while self.pos < self.s.len() && self.is_alpha_or_above() && !is_space(self.ch()) {
                if len < 3 {
                    prefix[len] = u32::from(self.ch() | 0x20);
                }
                len += 1;
                self.pos += 1;
            }
            let (kind, value) = keyword(prefix, len);
            return Token::Keyword { kind, value, len };
        }
        if is_space(self.ch()) {
            self.pos += 1;
            return Token::WhiteSpace;
        }
        if self.ch() == u16::from(b'(') {
            // `SkipParentheses`: balanced, or to the end (or a NUL unit).
            let mut balance = 0;
            loop {
                if self.ch() == u16::from(b')') {
                    balance -= 1;
                } else if self.ch() == u16::from(b'(') {
                    balance += 1;
                }
                self.pos += 1;
                if !(balance > 0 && self.ch() != 0) {
                    break;
                }
            }
            return Token::Unknown;
        }
        self.pos += 1;
        Token::Unknown
    }

    fn next(&mut self) -> Token {
        let t = self.next;
        self.next = self.scan();
        t
    }

    fn peek(&self) -> Token {
        self.next
    }

    fn skip_symbol(&mut self, c: u8) -> bool {
        if self.next.is_symbol(c) {
            self.next = self.scan();
            true
        } else {
            false
        }
    }
}

fn between(x: i32, lo: i32, hi: i32) -> bool {
    (lo..=hi).contains(&x)
}
fn is_month(x: i32) -> bool {
    between(x, 1, 12)
}
fn is_day(x: i32) -> bool {
    between(x, 1, 31)
}
fn is_hour(x: i32) -> bool {
    between(x, 0, 23)
}
fn is_minute(x: i32) -> bool {
    between(x, 0, 59)
}
fn is_hour12(x: i32) -> bool {
    between(x, 0, 12)
}
fn is_millisecond(x: i32) -> bool {
    between(x, 0, 999)
}

#[derive(Default)]
struct Day {
    comp: [i32; 3],
    index: usize,
    named_month: Option<i32>,
    iso: bool,
}

impl Day {
    fn add(&mut self, n: i32) -> bool {
        if self.index < 3 {
            self.comp[self.index] = n;
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn write(&mut self) -> Option<(i64, i64, i64)> {
        if self.index < 1 {
            return None;
        }
        // Day and month default to 1.
        while self.index < 3 {
            self.comp[self.index] = 1;
            self.index += 1;
        }
        let c = self.comp;
        let (mut year, month, day);
        match self.named_month {
            None => {
                if self.iso || !is_day(c[0]) {
                    (year, month, day) = (c[0], c[1], c[2]);
                } else {
                    (month, day, year) = (c[0], c[1], c[2]);
                }
            }
            Some(m) => {
                month = m;
                if !is_day(c[0]) {
                    (year, day) = (c[0], c[1]);
                } else {
                    (day, year) = (c[0], c[1]);
                }
            }
        }
        if !self.iso {
            if between(year, 0, 49) {
                year += 2000;
            } else if between(year, 50, 99) {
                year += 1900;
            }
        }
        if !is_month(month) || !is_day(day) {
            return None;
        }
        Some((i64::from(year), i64::from(month - 1), i64::from(day)))
    }
}

#[derive(Default)]
struct Time {
    comp: [i32; 4],
    index: usize,
    hour_offset: Option<i32>,
}

impl Time {
    fn is_empty(&self) -> bool {
        self.index == 0
    }
    fn add(&mut self, n: i32) -> bool {
        if self.index < 4 {
            self.comp[self.index] = n;
            self.index += 1;
            true
        } else {
            false
        }
    }
    fn add_final(&mut self, n: i32) -> bool {
        if !self.add(n) {
            return false;
        }
        while self.index < 4 {
            self.comp[self.index] = 0;
            self.index += 1;
        }
        true
    }
    fn is_expecting(&self, n: i32) -> bool {
        (self.index == 1 && is_minute(n)) || (self.index == 2 && is_minute(n)) || (self.index == 3 && is_millisecond(n))
    }
    fn write(&mut self) -> Option<(i64, i64, i64, i64)> {
        while self.index < 4 {
            self.comp[self.index] = 0;
            self.index += 1;
        }
        let [mut hour, minute, second, ms] = self.comp;
        if let Some(offset) = self.hour_offset {
            if !is_hour12(hour) {
                return None;
            }
            hour %= 12;
            hour += offset;
        }
        if !(is_hour(hour) && is_minute(minute) && is_minute(second) && is_millisecond(ms))
            && (hour != 24 || minute != 0 || second != 0 || ms != 0)
        {
            return None;
        }
        Some((i64::from(hour), i64::from(minute), i64::from(second), i64::from(ms)))
    }
}

struct Zone {
    sign: i32,
    hour: i32,
    minute: i32,
}

impl Default for Zone {
    fn default() -> Self {
        Zone { sign: NONE, hour: NONE, minute: NONE }
    }
}

impl Zone {
    fn set(&mut self, offset_hours: i32) {
        self.sign = if offset_hours < 0 { -1 } else { 1 };
        self.hour = offset_hours * self.sign;
        self.minute = 0;
    }
    fn set_sign(&mut self, sign: i32) {
        self.sign = if sign < 0 { -1 } else { 1 };
    }
    fn is_expecting(&self, n: i32) -> bool {
        self.hour != NONE && self.minute == NONE && is_minute(n)
    }
    fn is_utc(&self) -> bool {
        self.hour == 0 && self.minute == 0
    }
    fn is_empty(&self) -> bool {
        self.hour == NONE
    }
    fn write(&mut self) -> Option<Option<i64>> {
        if self.sign == NONE {
            return Some(None);
        }
        if self.hour == NONE {
            self.hour = 0;
        }
        if self.minute == NONE {
            self.minute = 0;
        }
        // Unsigned arithmetic, as V8 does to avoid overflow.
        let total = (self.hour as u32).wrapping_mul(3600).wrapping_add((self.minute as u32).wrapping_mul(60));
        if total > (i32::MAX as u32) {
            return None;
        }
        let total = i64::from(total);
        Some(Some(if self.sign < 0 { -total } else { total }))
    }
}

/// `ReadMilliseconds`: the first three significant digits of a numeral, from its value and
/// length.
fn read_milliseconds(t: Token) -> i32 {
    let Token::Number { value, len } = t else { return 0 };
    let mut number = value;
    let mut length = len;
    if length == 1 {
        number *= 100;
    } else if length == 2 {
        number *= 10;
    } else if length > 3 {
        length = length.min(MAX_SIGNIFICANT_DIGITS);
        let mut factor = 1;
        while length > 3 {
            factor *= 10;
            length -= 1;
        }
        number /= factor;
    }
    number
}

/// `ParseES5DateTime`: the next unhandled token (`EndOfInput` when the whole text was an ES5
/// date-time string, `Invalid` when it can be nothing else and is wrong).
fn parse_es5(sc: &mut Scanner<'_>, day: &mut Day, time: &mut Time, tz: &mut Zone) -> Token {
    if sc.peek().is_ascii_sign() {
        let sign_token = sc.next();
        if !sc.peek().is_fixed_length_number(6) {
            return sign_token;
        }
        let sign = sign_token.ascii_sign();
        let year = sc.next().number();
        if sign < 0 && year == 0 {
            return sign_token;
        }
        day.add(sign * year);
    } else if sc.peek().is_fixed_length_number(4) {
        day.add(sc.next().number());
    } else {
        return sc.next();
    }
    if sc.skip_symbol(b'-') {
        if !sc.peek().is_fixed_length_number(2) || !is_month(sc.peek().number()) {
            return sc.next();
        }
        day.add(sc.next().number());
        if sc.skip_symbol(b'-') {
            if !sc.peek().is_fixed_length_number(2) || !is_day(sc.peek().number()) {
                return sc.next();
            }
            day.add(sc.next().number());
        }
    }
    if !sc.peek().is_time_separator() {
        if sc.peek() != Token::EndOfInput {
            return sc.next();
        }
    } else {
        sc.next();
        if !sc.peek().is_fixed_length_number(2) || !between(sc.peek().number(), 0, 24) {
            return Token::Invalid;
        }
        // 24:00[:00[.000]] is allowed, no other time starting with 24.
        let hour_is_24 = sc.peek().number() == 24;
        time.add(sc.next().number());
        if !sc.skip_symbol(b':') {
            return Token::Invalid;
        }
        if !sc.peek().is_fixed_length_number(2)
            || !is_minute(sc.peek().number())
            || (hour_is_24 && sc.peek().number() > 0)
        {
            return Token::Invalid;
        }
        time.add(sc.next().number());
        if sc.skip_symbol(b':') {
            if !sc.peek().is_fixed_length_number(2)
                || !is_minute(sc.peek().number())
                || (hour_is_24 && sc.peek().number() > 0)
            {
                return Token::Invalid;
            }
            time.add(sc.next().number());
            if sc.skip_symbol(b'.') {
                if !sc.peek().is_number() || (hour_is_24 && sc.peek().number() > 0) {
                    return Token::Invalid;
                }
                // More or fewer than three digits are allowed.
                time.add(read_milliseconds(sc.next()));
            }
        }
        if sc.peek().is_keyword_z() {
            sc.next();
            tz.set(0);
        } else if sc.peek().is_ascii_sign() {
            tz.set_sign(sc.next().ascii_sign());
            if sc.peek().is_fixed_length_number(4) {
                // hhmm extension.
                let hourmin = sc.next().number();
                let (hour, min) = (hourmin / 100, hourmin % 100);
                if !is_hour(hour) || !is_minute(min) {
                    return Token::Invalid;
                }
                tz.hour = hour;
                tz.minute = min;
            } else {
                if !sc.peek().is_fixed_length_number(2) || !is_hour(sc.peek().number()) {
                    return Token::Invalid;
                }
                tz.hour = sc.next().number();
                if !sc.skip_symbol(b':') {
                    return Token::Invalid;
                }
                if !sc.peek().is_fixed_length_number(2) || !is_minute(sc.peek().number()) {
                    return Token::Invalid;
                }
                tz.minute = sc.next().number();
            }
        }
        if sc.peek() != Token::EndOfInput {
            return Token::Invalid;
        }
    }
    // A date-only form without a zone is UTC; a date-time form is local time.
    if tz.is_empty() && time.is_empty() {
        tz.set(0);
    }
    day.iso = true;
    Token::EndOfInput
}

/// `DateParser::Parse`. `None` is an invalid date.
pub(super) fn parse(text: &str) -> Option<Fields> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut sc = Scanner::new(&units);
    let (mut day, mut time, mut tz) = (Day::default(), Time::default(), Zone::default());
    let mut token = parse_es5(&mut sc, &mut day, &mut time, &mut tz);
    if token == Token::Invalid {
        return None;
    }
    let mut has_read_number = day.index > 0;
    while token != Token::EndOfInput {
        match token {
            Token::Number { value: n, .. } => {
                has_read_number = true;
                if sc.skip_symbol(b':') {
                    if sc.skip_symbol(b':') {
                        // n + "::"
                        if !time.is_empty() {
                            return None;
                        }
                        time.add(n);
                        time.add(0);
                    } else {
                        // n + ":"
                        if !time.add(n) {
                            return None;
                        }
                        if sc.peek().is_symbol(b'.') {
                            sc.next();
                        }
                    }
                } else if sc.skip_symbol(b'.') && time.is_expecting(n) {
                    // (V8 consumes the '.' even when no time is expected.)
                    time.add(n);
                    if !sc.peek().is_number() {
                        return None;
                    }
                    let ms = read_milliseconds(sc.next());
                    if ms < 0 {
                        return None;
                    }
                    time.add_final(ms);
                } else if tz.is_expecting(n) {
                    tz.minute = n;
                } else if time.is_expecting(n) {
                    time.add_final(n);
                    // End, white space, "Z", "+" or "-" must follow a completed time.
                    let p = sc.peek();
                    if !(p == Token::EndOfInput || p == Token::WhiteSpace || p.is_keyword_z() || p.is_ascii_sign()) {
                        return None;
                    }
                } else {
                    if !day.add(n) {
                        return None;
                    }
                    sc.skip_symbol(b'-');
                }
            }
            Token::Keyword { kind, value, .. } => {
                if kind == Kw::AmPm && !time.is_empty() {
                    time.hour_offset = Some(value);
                } else if kind == Kw::MonthName {
                    day.named_month = Some(value);
                    sc.skip_symbol(b'-');
                } else if kind == Kw::TimeZoneName && has_read_number {
                    tz.set(value);
                } else {
                    // Words are not allowed after a number, and the first number must be set
                    // apart from a word.
                    if has_read_number || sc.peek().is_number() {
                        return None;
                    }
                }
            }
            t if t.is_ascii_sign() && (tz.is_utc() || !time.is_empty()) => {
                // A UTC offset (only after UTC or a time); its number may be missing.
                tz.set_sign(t.ascii_sign());
                let (mut n, mut length) = (0, 0);
                if sc.peek().is_number()
                    && let Token::Number { value, len } = sc.next()
                {
                    (n, length) = (value, len);
                }
                has_read_number = true;
                if sc.peek().is_symbol(b':') {
                    tz.hour = n;
                    tz.minute = NONE;
                } else if length == 1 || length == 2 {
                    // GMT-8
                    tz.hour = n;
                    tz.minute = 0;
                } else if length == 3 || length == 4 {
                    // GMT-0800
                    tz.hour = n / 100;
                    tz.minute = n % 100;
                } else {
                    return None;
                }
            }
            t if (t.is_ascii_sign() || t.is_symbol(b')')) && has_read_number => return None,
            _ => {}
        }
        token = sc.next();
    }
    let (year, month0, d) = day.write()?;
    let (hour, minute, second, millisecond) = time.write()?;
    let utc_offset_secs = tz.write()?;
    Some(Fields { year, month0, day: d, hour, minute, second, millisecond, utc_offset_secs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(t: &str) -> Option<(i64, i64, i64)> {
        parse(t).map(|f| (f.year, f.month0 + 1, f.day))
    }

    #[test]
    fn legacy_forms_read_as_v8_reads_them() {
        assert_eq!(ymd("1"), Some((2001, 1, 1)));
        assert_eq!(ymd("1,2,3"), Some((2003, 1, 2)));
        assert_eq!(ymd("Oct 9"), Some((2001, 10, 9)));
        assert_eq!(ymd("Oct 9, 2026"), Some((2026, 10, 9)));
        assert_eq!(ymd("9 October 2026"), Some((2026, 10, 9)));
        assert_eq!(ymd("2026/10/09"), Some((2026, 10, 9)));
        assert_eq!(ymd("10/09/2026"), Some((2026, 10, 9)));
        assert_eq!(ymd("banana"), None);
        assert_eq!(ymd(""), None);
        let f = parse("Fri, Oct 9 2026 9:30 PM EDT").unwrap();
        assert_eq!((f.hour, f.minute, f.utc_offset_secs), (21, 30, Some(-4 * 3600)));
        let f = parse("2026-10-09").unwrap();
        assert_eq!(f.utc_offset_secs, Some(0));
        assert_eq!(parse("2026-10-09T21:30").unwrap().utc_offset_secs, None);
        assert_eq!(parse("2026-10-09T25:00"), None);
    }
}
