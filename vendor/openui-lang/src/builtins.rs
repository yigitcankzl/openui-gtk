//! The built-in functions (spec §3.4), except `@Each`, which the evaluator runs.

use std::cmp::Ordering;
use std::sync::LazyLock;

use icu_collator::options::CollatorOptions;
use icu_collator::{Collator, CollatorBorrowed};

use crate::js::{self, loose_eq, to_number};
use crate::value::{Map, Value};

static COLLATOR: LazyLock<CollatorBorrowed<'static>> =
    LazyLock::new(|| Collator::try_new(Default::default(), CollatorOptions::default()).expect("root collation"));

/// Text compared as `localeCompare` does, in the root locale.
pub fn collate(a: &str, b: &str) -> Ordering {
    COLLATOR.compare(a, b)
}

fn arg<'a>(args: &'a Map, name: &str) -> &'a Value {
    args.get(name).unwrap_or(&Value::Null)
}

/// `obj[key]` as upstream's `resolveField` reads it: an object's own field; a list's canonical
/// index (`"1"`, not `"01"` or `"+1"`) or its `length`; a string's UTF-16 unit at a canonical
/// index (one unit, so half of a surrogate pair reads as U+FFFD) or its `length` in UTF-16
/// units. Anything else is `undefined` (None).
fn property(v: &Value, key: &str) -> Option<Value> {
    let index = || key.parse::<usize>().ok().filter(|i| i.to_string() == key);
    match v {
        Value::Map(m) => m.get(key).cloned(),
        Value::List(items) if key == "length" => Some(Value::Num(items.len() as f64)),
        Value::List(items) => items.get(index()?).cloned(),
        Value::Str(s) if key == "length" => Some(Value::Num(js::utf16_len(s) as f64)),
        Value::Str(s) => js::utf16_at(s, index()?).map(Value::Str),
        _ => None,
    }
}

/// A dot path (`"customer.name"`) into a value; null on the way is `undefined`.
fn field(v: &Value, path: &str) -> Option<Value> {
    if path.is_empty() {
        return None;
    }
    let mut cur = v.clone();
    for part in path.split('.') {
        if cur.is_null() {
            return None;
        }
        cur = property(&cur, part)?;
    }
    Some(cur)
}

fn numbers(v: &Value) -> Option<&[Value]> {
    match v {
        Value::List(items) => Some(items),
        _ => None,
    }
}

/// `arr.reduce((a, b) => a + toNumber(b), 0)`: starts at +0, so an empty or all `-0` sum is 0.
fn sum(items: &[Value]) -> f64 {
    items.iter().fold(0.0, |acc, v| acc + to_number(v))
}

/// A number, or each element of a list (nested lists too).
fn elementwise(v: &Value, f: &dyn Fn(f64) -> f64) -> Value {
    match v {
        Value::List(items) => Value::List(items.iter().map(|i| elementwise(i, f)).collect()),
        v => Value::Num(f(to_number(v))),
    }
}

fn numeric(v: &Value) -> bool {
    match v {
        Value::Num(_) => true,
        Value::Str(s) => !s.is_empty() && !js::string_to_number(s).is_nan(),
        _ => false,
    }
}

/// `Array.prototype.sort` as V8 runs it: TimSort (runs, binary insertion sort below the
/// minimum run length, merging with galloping), ported step by step from V8's
/// `third_party/v8/builtins/array-sort.tq`. Upstream's `@Sort` comparator is not a consistent
/// order when numbers and text mix (`10 < "9"` numerically but `"9" < "x" < 10` as text), and
/// then the result depends on which pairs the algorithm compares; doing exactly V8's
/// comparisons gives exactly V8's order. `cmp` sees element indices; NaN counts as 0.
/// Returns the sorted order of `0..len`.
fn v8_sort(len: usize, cmp: &dyn Fn(usize, usize) -> f64) -> Vec<usize> {
    let mut s = TimSort { cmp, a: (0..len).collect(), runs: Vec::new(), min_gallop: MIN_GALLOP };
    if len < 2 {
        return s.a;
    }
    let (mut low, mut remaining) = (0, len);
    let min_run = min_run_length(remaining);
    while remaining != 0 {
        let mut run = s.count_and_make_run(low, low + remaining);
        if run < min_run {
            let forced = min_run.min(remaining);
            s.binary_insertion_sort(low, low + run, low + forced);
            run = forced;
        }
        s.runs.push((low, run));
        s.merge_collapse();
        low += run;
        remaining -= run;
    }
    s.merge_force_collapse();
    s.a
}

const MIN_GALLOP: isize = 7;

fn min_run_length(mut n: usize) -> usize {
    let mut r = 0;
    while n >= 64 {
        r |= n & 1;
        n >>= 1;
    }
    n + r
}

struct TimSort<'a> {
    cmp: &'a dyn Fn(usize, usize) -> f64,
    /// The work array (element indices).
    a: Vec<usize>,
    /// Pending runs: (base, length).
    runs: Vec<(usize, usize)>,
    min_gallop: isize,
}

/// Which array a gallop searches: the work array or the merge's temporary copy.
#[derive(Clone, Copy)]
enum Arr {
    Work,
    Temp,
}

impl TimSort<'_> {
    /// `order < 0` means x sorts before y.
    fn order(&self, x: usize, y: usize) -> f64 {
        let o = (self.cmp)(x, y);
        if o.is_nan() { 0.0 } else { o }
    }

    fn count_and_make_run(&mut self, low_arg: usize, high: usize) -> usize {
        let low = low_arg + 1;
        if low == high {
            return 1;
        }
        let mut run = 2;
        let desc = self.order(self.a[low], self.a[low - 1]) < 0.0;
        let mut prev = self.a[low];
        for idx in low + 1..high {
            let cur = self.a[idx];
            let order = self.order(cur, prev);
            if desc {
                if order >= 0.0 {
                    break;
                }
            } else if order < 0.0 {
                break;
            }
            prev = cur;
            run += 1;
        }
        if desc {
            self.a[low_arg..low_arg + run].reverse();
        }
        run
    }

    fn binary_insertion_sort(&mut self, low: usize, start: usize, high: usize) {
        let mut start = if low == start { start + 1 } else { start };
        while start < high {
            let pivot = self.a[start];
            let (mut left, mut right) = (low, start);
            while left < right {
                let mid = left + ((right - left) >> 1);
                if self.order(pivot, self.a[mid]) < 0.0 {
                    right = mid;
                } else {
                    left = mid + 1;
                }
            }
            self.a.copy_within(left..start, left + 1);
            self.a[left] = pivot;
            start += 1;
        }
    }

    /// run_length(n - 2) > run_length(n - 1) + run_length(n).
    fn invariant(&self, n: usize) -> bool {
        n < 2 || self.runs[n - 2].1 > self.runs[n - 1].1 + self.runs[n].1
    }

    fn merge_collapse(&mut self) {
        while self.runs.len() > 1 {
            let mut n = self.runs.len() - 2;
            if !self.invariant(n + 1) || !self.invariant(n) {
                if self.runs[n - 1].1 < self.runs[n + 1].1 {
                    n -= 1;
                }
                self.merge_at(n);
            } else if self.runs[n].1 <= self.runs[n + 1].1 {
                self.merge_at(n);
            } else {
                break;
            }
        }
    }

    fn merge_force_collapse(&mut self) {
        while self.runs.len() > 1 {
            let mut n = self.runs.len() - 2;
            if n > 0 && self.runs[n - 1].1 < self.runs[n + 1].1 {
                n -= 1;
            }
            self.merge_at(n);
        }
    }

    fn merge_at(&mut self, i: usize) {
        let (mut base_a, mut len_a) = self.runs[i];
        let (base_b, mut len_b) = self.runs[i + 1];
        self.runs[i].1 = len_a + len_b;
        self.runs.remove(i + 1);
        let key_right = self.a[base_b];
        let k = self.gallop_right(Arr::Work, &[], key_right, base_a, len_a, 0);
        base_a += k;
        len_a -= k;
        if len_a == 0 {
            return;
        }
        let key_left = self.a[base_a + len_a - 1];
        len_b = self.gallop_left(Arr::Work, &[], key_left, base_b, len_b, len_b - 1);
        if len_b == 0 {
            return;
        }
        if len_a <= len_b {
            self.merge_low(base_a, len_a, base_b, len_b);
        } else {
            self.merge_high(base_a, len_a, base_b, len_b);
        }
    }

    fn at(&self, arr: Arr, temp: &[usize], i: usize) -> usize {
        match arr {
            Arr::Work => self.a[i],
            Arr::Temp => temp[i],
        }
    }

    /// The leftmost position for `key` in `arr[base..base + len]`, starting at `hint`.
    fn gallop_left(&self, arr: Arr, temp: &[usize], key: usize, base: usize, len: usize, hint: usize) -> usize {
        let (len, hint) = (len as isize, hint as isize);
        let el = |i: isize| self.at(arr, temp, (base as isize + i) as usize);
        let (mut last, mut ofs) = (0isize, 1isize);
        if self.order(el(hint), key) < 0.0 {
            let max = len - hint;
            while ofs < max {
                if self.order(el(hint + ofs), key) >= 0.0 {
                    break;
                }
                last = ofs;
                ofs = (ofs << 1) + 1;
            }
            ofs = ofs.min(max);
            last += hint;
            ofs += hint;
        } else {
            let max = hint + 1;
            while ofs < max {
                if self.order(el(hint - ofs), key) < 0.0 {
                    break;
                }
                last = ofs;
                ofs = (ofs << 1) + 1;
            }
            ofs = ofs.min(max);
            let tmp = last;
            last = hint - ofs;
            ofs = hint - tmp;
        }
        last += 1;
        while last < ofs {
            let m = last + ((ofs - last) >> 1);
            if self.order(el(m), key) < 0.0 {
                last = m + 1;
            } else {
                ofs = m;
            }
        }
        ofs as usize
    }

    /// The rightmost position for `key` in `arr[base..base + len]`, starting at `hint`.
    fn gallop_right(&self, arr: Arr, temp: &[usize], key: usize, base: usize, len: usize, hint: usize) -> usize {
        let (len, hint) = (len as isize, hint as isize);
        let el = |i: isize| self.at(arr, temp, (base as isize + i) as usize);
        let (mut last, mut ofs) = (0isize, 1isize);
        if self.order(key, el(hint)) < 0.0 {
            let max = hint + 1;
            while ofs < max {
                if self.order(key, el(hint - ofs)) >= 0.0 {
                    break;
                }
                last = ofs;
                ofs = (ofs << 1) + 1;
            }
            ofs = ofs.min(max);
            let tmp = last;
            last = hint - ofs;
            ofs = hint - tmp;
        } else {
            let max = len - hint;
            while ofs < max {
                if self.order(key, el(hint + ofs)) < 0.0 {
                    break;
                }
                last = ofs;
                ofs = (ofs << 1) + 1;
            }
            ofs = ofs.min(max);
            last += hint;
            ofs += hint;
        }
        last += 1;
        while last < ofs {
            let m = last + ((ofs - last) >> 1);
            if self.order(key, el(m)) < 0.0 {
                ofs = m;
            } else {
                last = m + 1;
            }
        }
        ofs as usize
    }

    fn merge_low(&mut self, base_a: usize, len_a: usize, base_b: usize, len_b: usize) {
        let temp: Vec<usize> = self.a[base_a..base_a + len_a].to_vec();
        let (mut len_a, mut len_b) = (len_a, len_b);
        let (mut dest, mut ct, mut cb) = (base_a, 0usize, base_b);
        self.a[dest] = self.a[cb];
        dest += 1;
        cb += 1;
        // Ok(()) = "Succeed", Err(()) = "CopyB" in V8.
        let result: Result<(), ()> = 'merge: {
            len_b -= 1;
            if len_b == 0 {
                break 'merge Ok(());
            }
            if len_a == 1 {
                break 'merge Err(());
            }
            let mut min_gallop = self.min_gallop;
            loop {
                let (mut wins_a, mut wins_b) = (0isize, 0isize);
                loop {
                    if self.order(self.a[cb], temp[ct]) < 0.0 {
                        self.a[dest] = self.a[cb];
                        dest += 1;
                        cb += 1;
                        wins_b += 1;
                        len_b -= 1;
                        wins_a = 0;
                        if len_b == 0 {
                            break 'merge Ok(());
                        }
                        if wins_b >= min_gallop {
                            break;
                        }
                    } else {
                        self.a[dest] = temp[ct];
                        dest += 1;
                        ct += 1;
                        wins_a += 1;
                        len_a -= 1;
                        wins_b = 0;
                        if len_a == 1 {
                            break 'merge Err(());
                        }
                        if wins_a >= min_gallop {
                            break;
                        }
                    }
                }
                min_gallop += 1;
                let mut first = true;
                while wins_a >= MIN_GALLOP || wins_b >= MIN_GALLOP || first {
                    first = false;
                    min_gallop = (min_gallop - 1).max(1);
                    self.min_gallop = min_gallop;
                    let k = self.gallop_right(Arr::Temp, &temp, self.a[cb], ct, len_a, 0);
                    wins_a = k as isize;
                    if k > 0 {
                        self.a[dest..dest + k].copy_from_slice(&temp[ct..ct + k]);
                        dest += k;
                        ct += k;
                        len_a -= k;
                        if len_a == 1 {
                            break 'merge Err(());
                        }
                        if len_a == 0 {
                            break 'merge Ok(());
                        }
                    }
                    self.a[dest] = self.a[cb];
                    dest += 1;
                    cb += 1;
                    len_b -= 1;
                    if len_b == 0 {
                        break 'merge Ok(());
                    }
                    let k = self.gallop_left(Arr::Work, &[], temp[ct], cb, len_b, 0);
                    wins_b = k as isize;
                    if k > 0 {
                        self.a.copy_within(cb..cb + k, dest);
                        dest += k;
                        cb += k;
                        len_b -= k;
                        if len_b == 0 {
                            break 'merge Ok(());
                        }
                    }
                    self.a[dest] = temp[ct];
                    dest += 1;
                    ct += 1;
                    len_a -= 1;
                    if len_a == 1 {
                        break 'merge Err(());
                    }
                }
                min_gallop += 1;
                self.min_gallop = min_gallop;
            }
        };
        match result {
            Ok(()) => {
                if len_a > 0 {
                    self.a[dest..dest + len_a].copy_from_slice(&temp[ct..ct + len_a]);
                }
            }
            Err(()) => {
                // The last element of run A belongs at the end of the merge.
                self.a.copy_within(cb..cb + len_b, dest);
                self.a[dest + len_b] = temp[ct];
            }
        }
    }

    fn merge_high(&mut self, base_a: usize, len_a: usize, base_b: usize, len_b: usize) {
        let temp: Vec<usize> = self.a[base_b..base_b + len_b].to_vec();
        let (mut len_a, mut len_b) = (len_a as isize, len_b as isize);
        let mut dest = (base_b + len_b as usize - 1) as isize;
        let mut ct = len_b - 1;
        let mut ca = (base_a + len_a as usize - 1) as isize;
        let base_a = base_a as isize;
        self.a[dest as usize] = self.a[ca as usize];
        dest -= 1;
        ca -= 1;
        // Ok(()) = "Succeed", Err(()) = "CopyA" in V8.
        let result: Result<(), ()> = 'merge: {
            len_a -= 1;
            if len_a == 0 {
                break 'merge Ok(());
            }
            if len_b == 1 {
                break 'merge Err(());
            }
            let mut min_gallop = self.min_gallop;
            loop {
                let (mut wins_a, mut wins_b) = (0isize, 0isize);
                loop {
                    if self.order(temp[ct as usize], self.a[ca as usize]) < 0.0 {
                        self.a[dest as usize] = self.a[ca as usize];
                        dest -= 1;
                        ca -= 1;
                        wins_a += 1;
                        len_a -= 1;
                        wins_b = 0;
                        if len_a == 0 {
                            break 'merge Ok(());
                        }
                        if wins_a >= min_gallop {
                            break;
                        }
                    } else {
                        self.a[dest as usize] = temp[ct as usize];
                        dest -= 1;
                        ct -= 1;
                        wins_b += 1;
                        len_b -= 1;
                        wins_a = 0;
                        if len_b == 1 {
                            break 'merge Err(());
                        }
                        if wins_b >= min_gallop {
                            break;
                        }
                    }
                }
                min_gallop += 1;
                let mut first = true;
                while wins_a >= MIN_GALLOP || wins_b >= MIN_GALLOP || first {
                    first = false;
                    min_gallop = (min_gallop - 1).max(1);
                    self.min_gallop = min_gallop;
                    let k = self.gallop_right(
                        Arr::Work,
                        &[],
                        temp[ct as usize],
                        base_a as usize,
                        len_a as usize,
                        len_a as usize - 1,
                    ) as isize;
                    wins_a = len_a - k;
                    if wins_a > 0 {
                        dest -= wins_a;
                        ca -= wins_a;
                        let (from, to) = ((ca + 1) as usize, (dest + 1) as usize);
                        self.a.copy_within(from..from + wins_a as usize, to);
                        len_a -= wins_a;
                        if len_a == 0 {
                            break 'merge Ok(());
                        }
                    }
                    self.a[dest as usize] = temp[ct as usize];
                    dest -= 1;
                    ct -= 1;
                    len_b -= 1;
                    if len_b == 1 {
                        break 'merge Err(());
                    }
                    let k = self.gallop_left(
                        Arr::Temp,
                        &temp,
                        self.a[ca as usize],
                        0,
                        len_b as usize,
                        len_b as usize - 1,
                    ) as isize;
                    wins_b = len_b - k;
                    if wins_b > 0 {
                        dest -= wins_b;
                        ct -= wins_b;
                        let (from, to) = ((ct + 1) as usize, (dest + 1) as usize);
                        self.a[to..to + wins_b as usize].copy_from_slice(&temp[from..from + wins_b as usize]);
                        len_b -= wins_b;
                        if len_b == 1 {
                            break 'merge Err(());
                        }
                        if len_b == 0 {
                            break 'merge Ok(());
                        }
                    }
                    self.a[dest as usize] = self.a[ca as usize];
                    dest -= 1;
                    ca -= 1;
                    len_a -= 1;
                    if len_a == 0 {
                        break 'merge Ok(());
                    }
                }
                min_gallop += 1;
                self.min_gallop = min_gallop;
            }
        };
        match result {
            Ok(()) => {
                if len_b > 0 {
                    let to = (dest - (len_b - 1)) as usize;
                    self.a[to..to + len_b as usize].copy_from_slice(&temp[..len_b as usize]);
                }
            }
            Err(()) => {
                // The first element of run B belongs at the front of the merge.
                dest -= len_a;
                ca -= len_a;
                let (from, to) = ((ca + 1) as usize, (dest + 1) as usize);
                self.a.copy_within(from..from + len_a as usize, to);
                self.a[dest as usize] = temp[ct as usize];
            }
        }
    }
}

/// Runs built-in `name` on its named args; None when it is not one (or is `@Each`).
pub fn call(name: &str, args: &Map) -> Option<Value> {
    Some(match name {
        "Count" => Value::Num(numbers(arg(args, "array")).map_or(0, <[Value]>::len) as f64),
        "First" => numbers(arg(args, "array")).and_then(|a| a.first()).cloned().unwrap_or(Value::Null),
        "Last" => numbers(arg(args, "array")).and_then(|a| a.last()).cloned().unwrap_or(Value::Null),
        "Sum" => Value::Num(numbers(arg(args, "numbers")).map_or(0.0, sum)),
        "Avg" => Value::Num(match numbers(arg(args, "numbers")) {
            Some(a) if !a.is_empty() => sum(a) / a.len() as f64,
            _ => 0.0,
        }),
        "Min" | "Max" => Value::Num(match numbers(arg(args, "numbers")) {
            Some(a) if !a.is_empty() => {
                let pick = |x: f64, y: f64| if name == "Min" { js::min(x, y) } else { js::max(x, y) };
                a.iter().map(to_number).fold(to_number(&a[0]), pick)
            }
            _ => 0.0,
        }),
        "Sort" => {
            let array = arg(args, "array");
            let Value::List(items) = array else { return Some(array.clone()) };
            let f = match arg(args, "field") {
                Value::Null => String::new(),
                v => js::to_string(v),
            };
            let desc = match arg(args, "direction") {
                Value::Null => false,
                v => js::to_string(v) == "desc",
            };
            // Keys once per element; the comparator itself is upstream's.
            let keys: Vec<Value> =
                items.iter().map(|v| if f.is_empty() { v.clone() } else { field(v, &f).unwrap_or(Value::Null) }).collect();
            let texts: Vec<String> =
                keys.iter().map(|v| if v.is_null() { String::new() } else { js::to_string(v) }).collect();
            let cmp = |a: usize, b: usize| -> f64 {
                let (av, bv) = (&keys[a], &keys[b]);
                let order = if numeric(av) && numeric(bv) {
                    to_number(av) - to_number(bv)
                } else {
                    collate(&texts[a], &texts[b]) as i8 as f64
                };
                if desc { -order } else { order }
            };
            let order = v8_sort(items.len(), &cmp);
            Value::List(order.into_iter().map(|i| items[i].clone()).collect())
        }
        "Filter" => {
            let Value::List(items) = arg(args, "array") else { return Some(Value::List(Vec::new())) };
            let f = match arg(args, "field") {
                Value::Null => String::new(),
                v => js::to_string(v),
            };
            let op = match arg(args, "operator") {
                Value::Null => "==".to_string(),
                v => js::to_string(v),
            };
            let value = arg(args, "value");
            let keep = |item: &Value| -> bool {
                let v = if f.is_empty() { item.clone() } else { field(item, &f).unwrap_or(Value::Null) };
                match op.as_str() {
                    "==" => loose_eq(&v, value),
                    "!=" => !loose_eq(&v, value),
                    ">" => to_number(&v) > to_number(value),
                    "<" => to_number(&v) < to_number(value),
                    ">=" => to_number(&v) >= to_number(value),
                    "<=" => to_number(&v) <= to_number(value),
                    "contains" => {
                        let text = |v: &Value| if v.is_null() { String::new() } else { js::to_string(v) };
                        text(&v).contains(&text(value))
                    }
                    _ => false,
                }
            };
            Value::List(items.iter().filter(|i| keep(i)).cloned().collect())
        }
        "Round" => {
            let d = match arg(args, "decimals") {
                Value::Null => 0.0,
                v => to_number(v),
            };
            let factor = 10f64.powf(d);
            elementwise(arg(args, "number"), &|n| js::round(n * factor) / factor)
        }
        "Abs" => elementwise(arg(args, "number"), &f64::abs),
        "Floor" => elementwise(arg(args, "number"), &f64::floor),
        "Ceil" => elementwise(arg(args, "number"), &f64::ceil),
        _ => return None,
    })
}
