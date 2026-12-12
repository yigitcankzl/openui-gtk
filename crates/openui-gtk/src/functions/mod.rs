//! The 59 library functions of the Intelligent UI `LibrarySpec`, in pure Rust (no GTK types).
//!
//! They follow the pinned upstream TypeScript implementation (`UPSTREAM.md`) call for call; the
//! behaviour is pinned by generated golden fixtures (`tests/fixtures/local/functions`). Install
//! them on a [`Library`](crate::Library) with
//! [`Library::with_intelligent_ui_functions`](crate::Library::with_intelligent_ui_functions);
//! [`Library::intelligent_ui`](crate::Library::intelligent_ui) already does.
//!
//! Arguments reach a function already checked against the spec's schema by the runtime (a wrong
//! type or a missing required value makes the call evaluate to null before it gets here), and
//! the result is checked against the declared return type. An `Err` is reported as
//! `@Name threw: ...` and the call evaluates to null, exactly like a throw in the reference.
//!
//! Time and randomness are injected through [`FunctionEnv`]: `@Now`, `@Today` and every date
//! given as a timestamp or an ISO date-time read the clock and time zone from it, and `@Random`,
//! `@Pick` and `@Shuffle` read its random source. The default environment uses the system clock,
//! the system time zone and a process-seeded random generator.

use std::sync::{Arc, Mutex};

use serde_json::Value as Json;

mod color;
mod currency_prefixes;
mod data;
mod dates;
mod decimal;
mod helpers;
mod lists;
mod numbers;
#[cfg(test)]
mod tests;
mod text;
mod v8_date;

type Impl = fn(&FunctionEnv, &helpers::Args) -> helpers::Res;

/// Clock, time zone and random source of the library functions.
#[derive(Clone)]
pub struct FunctionEnv {
    now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
    utc_offset_secs: Arc<dyn Fn(i64) -> i64 + Send + Sync>,
    random: Arc<dyn Fn() -> f64 + Send + Sync>,
}

impl std::fmt::Debug for FunctionEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FunctionEnv").finish_non_exhaustive()
    }
}

impl Default for FunctionEnv {
    fn default() -> Self {
        Self::system()
    }
}

impl FunctionEnv {
    /// The system clock, the system (local) time zone and a process-seeded random generator.
    pub fn system() -> Self {
        Self {
            now_ms: Arc::new(system_now_ms),
            utc_offset_secs: Arc::new(system_utc_offset_secs),
            random: Arc::new(system_random()),
        }
    }

    /// Replaces the clock: milliseconds since the Unix epoch.
    #[must_use]
    pub fn with_clock(mut self, now_ms: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.now_ms = Arc::new(now_ms);
        self
    }

    /// A clock that always reads `ms`.
    #[must_use]
    pub fn with_fixed_clock(self, ms: i64) -> Self {
        self.with_clock(move || ms)
    }

    /// Replaces the time zone: seconds east of UTC at the instant (milliseconds since the epoch).
    #[must_use]
    pub fn with_utc_offset(mut self, offset_secs: impl Fn(i64) -> i64 + Send + Sync + 'static) -> Self {
        self.utc_offset_secs = Arc::new(offset_secs);
        self
    }

    /// Replaces the random source: numbers in `[0, 1)`.
    #[must_use]
    pub fn with_random(mut self, random: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        self.random = Arc::new(random);
        self
    }

    pub(crate) fn now_ms(&self) -> i64 {
        (self.now_ms)()
    }

    pub(crate) fn utc_offset_secs(&self, ms: i64) -> i64 {
        (self.utc_offset_secs)(ms)
    }

    pub(crate) fn random(&self) -> f64 {
        (self.random)()
    }
}

fn system_now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

/// Seconds east of UTC in the process's local zone (the `TZ` variable or the system zone).
fn system_utc_offset_secs(ms: i64) -> i64 {
    let zone = gtk::glib::TimeZone::local();
    let interval = zone.find_interval(gtk::glib::TimeType::Universal, ms.div_euclid(1000));
    i64::from(zone.offset(interval))
}

/// xorshift64*, seeded from the standard library's per-process random hasher keys.
fn system_random() -> impl Fn() -> f64 + Send + Sync + 'static {
    use std::hash::{BuildHasher, Hasher};
    let seed = std::collections::hash_map::RandomState::new().build_hasher().finish() | 1;
    let state = Mutex::new(seed);
    move || {
        let mut x = state.lock().map_or(seed, |g| *g);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        if let Ok(mut g) = state.lock() {
            *g = x;
        }
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Every implemented function, by name, in spec order.
fn table() -> [(&'static str, Impl); 59] {
    [
        ("Append", lists::append),
        ("Prepend", lists::prepend),
        ("Concat", lists::concat),
        ("Remove", lists::remove),
        ("RemoveAt", lists::remove_at),
        ("Update", lists::update),
        ("Toggle", lists::toggle),
        ("Includes", lists::includes),
        ("Find", lists::find),
        ("IndexOf", lists::index_of),
        ("Take", lists::take),
        ("Slice", lists::slice),
        ("Unique", lists::unique),
        ("Reverse", lists::reverse),
        ("Range", lists::range),
        ("Pick", lists::pick),
        ("Shuffle", lists::shuffle),
        ("Flatten", lists::flatten),
        ("Chunk", lists::chunk),
        ("Pow", numbers::pow),
        ("Sqrt", numbers::sqrt),
        ("Random", numbers::random),
        ("Clamp", numbers::clamp),
        ("Percent", numbers::percent),
        ("Lerp", numbers::lerp),
        ("Allocate", numbers::allocate),
        ("Payment", numbers::payment),
        ("Convert", numbers::convert),
        ("Format", text::format),
        ("Join", text::join),
        ("Plural", text::plural),
        ("Pad", text::pad),
        ("Upper", text::upper),
        ("Lower", text::lower),
        ("Trim", text::trim),
        ("Capitalize", text::capitalize),
        ("Split", text::split),
        ("Replace", text::replace),
        ("Duration", text::duration),
        ("Default", text::default),
        ("MixColor", color::mix_color),
        ("Now", dates::now),
        ("Today", dates::today),
        ("FormatDate", dates::format_date),
        ("AddDays", dates::add_days),
        ("AddMonths", dates::add_months),
        ("DaysBetween", dates::days_between),
        ("MonthsBetween", dates::months_between),
        ("StartOf", dates::start_of),
        ("GroupBy", data::group_by),
        ("Pivot", data::pivot),
        ("Top", data::top),
        ("Between", data::between),
        ("Bucket", data::bucket),
        ("Cumulative", data::cumulative),
        ("MovingAvg", data::moving_avg),
        ("Change", data::change),
        ("Histogram", data::histogram),
        ("Stats", data::stats),
    ]
}

/// A runtime value as the function layer reads it: like `Value::to_json`, except that a negative
/// zero stays negative (`@Format(-0)` is "-0", as in JavaScript) and Infinity and NaN stay
/// numbers (written as a string carrying a private per-process token; hosts read them with
/// [`number_of`]).
pub fn value_to_json(v: &openui_lang::Value) -> Json {
    use openui_lang::Value;
    match v {
        Value::Num(x) if *x == 0.0 && x.is_sign_negative() => {
            serde_json::Number::from_f64(-0.0).map_or(Json::Null, Json::Number)
        }
        // Infinity and NaN (results of other functions) arrive as numbers too (see `non_finite`).
        Value::Num(x) if !x.is_finite() => non_finite(*x),
        Value::List(items) => Json::Array(items.iter().map(value_to_json).collect()),
        Value::Map(fields) => Json::Object(fields.iter().map(|(k, v)| (k.clone(), value_to_json(v))).collect()),
        other => other.to_json(),
    }
}

/// Names of the implemented functions (without `@`), in spec order.
pub fn implemented_names() -> Vec<&'static str> {
    table().iter().map(|(name, _)| *name).collect()
}

/// Calls one function by name with arguments by parameter name; `None` for an unknown name.
/// This is the function layer without the runtime's argument checks, for hosts and tests. JSON
/// has no NaN or Infinity, so a non-finite number in the result (a sum that overflows) is null
/// here; [`call_value`] keeps it.
pub fn call(env: &FunctionEnv, name: &str, args: &serde_json::Map<String, Json>) -> Option<Result<Json, String>> {
    call_value(env, name, args).map(|r| r.map(|v| v.to_json()))
}

/// [`call`] with the result as a runtime value, non-finite numbers included (as the runtime
/// receives it: `@Stats([1e308, 1e308])` has an infinite mean, as in JavaScript).
pub fn call_value(
    env: &FunctionEnv,
    name: &str,
    args: &serde_json::Map<String, Json>,
) -> Option<Result<openui_lang::Value, String>> {
    table().iter().find(|(n, _)| *n == name).map(|(_, f)| f(env, args).map(|j| json_to_value(&j)))
}

/// The token that marks a non-finite number in a function result (see [`non_finite`]): random
/// per process, so text from a program or a host can never contain it.
static NON_FINITE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    use std::hash::{BuildHasher, Hasher};
    let a = std::collections::hash_map::RandomState::new().build_hasher().finish();
    let b = std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("\u{0}openui-non-finite-{a:016x}{b:016x}:")
});

/// A non-finite number in a function result. The functions build JSON, which cannot hold NaN or
/// Infinity, so the number is written as a string with [`NON_FINITE`]'s token and
/// [`json_to_value`] turns it back into the number on the way into the runtime.
pub(crate) fn non_finite(x: f64) -> Json {
    let tag = if x.is_nan() {
        "NaN"
    } else if x > 0.0 {
        "+Infinity"
    } else {
        "-Infinity"
    };
    Json::String(format!("{}{tag}", *NON_FINITE))
}

/// The number of a JSON value the function layer received: a JSON number, or Infinity / NaN
/// written by the function layer (a string carrying its private per-process token, which
/// program or host text can never contain). `None` for anything else.
pub fn number_of(j: &Json) -> Option<f64> {
    match j {
        Json::Number(x) => x.as_f64(),
        Json::String(s) => match s.strip_prefix(NON_FINITE.as_str())? {
            "NaN" => Some(f64::NAN),
            "+Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            _ => None,
        },
        _ => None,
    }
}

/// True for a number written by [`non_finite`].
pub(crate) fn is_non_finite(j: &Json) -> bool {
    matches!(j, Json::String(s) if s.starts_with(NON_FINITE.as_str()))
}

/// A function result as a runtime value: like `Value::from_json`, with the non-finite numbers
/// written by the function layer restored.
pub fn json_to_value(j: &Json) -> openui_lang::Value {
    use openui_lang::Value;
    match j {
        Json::String(s) => match number_of(j) {
            Some(x) => Value::Num(x),
            None => Value::Str(s.clone()),
        },
        Json::Array(items) => Value::List(items.iter().map(json_to_value).collect()),
        Json::Object(fields) => Value::Map(fields.iter().map(|(k, v)| (k.clone(), json_to_value(v))).collect()),
        other => Value::from_json(other),
    }
}

impl crate::Library {
    /// Adds the implementations of the 59 Intelligent UI library functions, reading time and
    /// randomness from `env`. Replaces any implementation of the same name added before.
    #[must_use]
    pub fn with_intelligent_ui_functions(mut self, env: FunctionEnv) -> Self {
        for (name, f) in table() {
            let env = env.clone();
            self = self.with_function(name, move |args| f(&env, args));
        }
        self
    }
}
