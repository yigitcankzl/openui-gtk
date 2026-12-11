//! GTK-free tests of the library functions: the spec is covered exactly, one program per family
//! runs through the real runtime adapter (the pipeline a rendered view uses), the
//! non-deterministic functions are checked by invariants and by injected clock and random source,
//! and the function layer is called directly for errors that never reach a program.
//!
//! The ~7,000 generated goldens against the upstream implementation are in
//! `tests/functions_golden.rs`.

use serde_json::{Value as Json, json};

use super::{FunctionEnv, call, implemented_names};
use crate::Library;
use crate::node::{PropValue, RenderNode};
use crate::runtime_adapter::Adapter;

/// 2026-12-11T21:30:45.123Z.
const CLOCK: i64 = 1_797_024_645_123;

fn lib(env: FunctionEnv) -> Library {
    Library::intelligent_ui_spec_only().with_intelligent_ui_functions(env)
}

fn fixed_env() -> FunctionEnv {
    FunctionEnv::system().with_fixed_clock(CLOCK).with_utc_offset(|_| -5 * 3600).with_random(|| 0.5)
}

/// Renders a program through the runtime adapter, as a view does, and returns the root node and
/// every diagnostic message.
fn render_with(env: FunctionEnv, program: &str) -> (RenderNode, Vec<String>) {
    let mut adapter = Adapter::new(lib(env));
    adapter.set_program(program);
    let (tree, diagnostics) = adapter.tree();
    (tree.expect("a rendered tree"), diagnostics.into_iter().map(|d| d.message).collect())
}

fn text_of(program: &str) -> String {
    let (root, problems) = render_with(fixed_env(), program);
    assert!(problems.is_empty(), "{program}: {problems:?}");
    root.str_prop("text").unwrap_or_else(|| panic!("{program}: no text prop in {root:?}")).to_string()
}

fn json_of(v: &PropValue) -> Json {
    match v {
        PropValue::Null => Json::Null,
        PropValue::Bool(b) => json!(b),
        PropValue::Number(n) if n.fract() == 0.0 => json!(*n as i64),
        PropValue::Number(n) => json!(n),
        PropValue::String(s) => json!(s),
        PropValue::List(items) => Json::Array(items.iter().map(json_of).collect()),
        PropValue::Map(m) => Json::Object(m.iter().map(|(k, v)| (k.clone(), json_of(v))).collect()),
        other => panic!("not plain data: {other:?}"),
    }
}

fn chart_data(program: &str) -> Json {
    let (root, problems) = render_with(fixed_env(), program);
    assert!(problems.is_empty(), "{program}: {problems:?}");
    json_of(root.prop("data").expect("data prop"))
}

fn args(v: Json) -> serde_json::Map<String, Json> {
    v.as_object().cloned().expect("an object")
}

#[test]
fn implements_exactly_the_functions_the_spec_declares() {
    let spec = Library::intelligent_ui_spec_only();
    assert_eq!(implemented_names(), spec.function_names());
    assert_eq!(implemented_names().len(), 59);
}

#[test]
fn the_default_intelligent_ui_library_has_every_function() {
    // `Library::intelligent_ui()` is what `OpenUiView::new` gets in the README example.
    let mut adapter = Adapter::new(Library::intelligent_ui());
    adapter.set_program("root = Text(@Upper(@Join(@Take(@Reverse([\"a\", \"b\", \"c\"]), 2), \"+\")))");
    let (tree, problems) = adapter.tree();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(tree.unwrap().str_prop("text"), Some("C+B"));
}

#[test]
fn list_functions_run_in_a_rendered_program() {
    assert_eq!(text_of("root = Text(@Join(@Toggle(@Append([1, 2], 3), 2)))"), "1, 3");
    assert_eq!(
        text_of("root = Text(@Join(@Update([{\"n\": \"a\", \"v\": 1}], \"n\", \"a\", \"v\", 9), \"|\", \"v\"))"),
        "9"
    );
    assert_eq!(text_of("root = Text(@Join(@Chunk(@Range(0, 5), 2), \" / \"))"), "[0,1] / [2,3] / [4]");
    assert_eq!(text_of("root = Text(@Join(@Unique(@Flatten([[1, 2], [2, 3], 1]))))"), "1, 2, 3");
    assert_eq!(text_of("root = Text(@Slice(\"hello\", 1, -1))"), "ell");
    assert_eq!(text_of("root = Text(@IndexOf([\"a\", \"b\"], \"b\") + \"\")"), "1");
}

#[test]
fn number_functions_run_in_a_rendered_program() {
    assert_eq!(text_of("root = Text(@Pow(2, 10) + \"\")"), "1024");
    assert_eq!(text_of("root = Text(@Join(@Allocate(100, [1, 1, 1])))"), "33.34, 33.33, 33.33");
    assert_eq!(text_of("root = Text(@Format(@Payment(300000, 6 / 12, 360), \"currency\"))"), "$1,798.65");
    assert_eq!(text_of("root = Text(@Convert(100, \"c\", \"f\") + \"\")"), "212");
    assert_eq!(text_of("root = Text(@Percent(3, 4) + \"%\")"), "75%");
    assert_eq!(text_of("root = Text(@Clamp(15, 0, 10) + \"\")"), "10");
}

#[test]
fn a_function_that_errors_makes_the_prop_null_with_a_diagnostic() {
    let (root, problems) = render_with(fixed_env(), "root = Text(@Pow(10, 400))");
    assert_eq!(root.prop("text"), None);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("@Pow threw: result is not a finite number"), "{}", problems[0]);
}

#[test]
fn text_functions_run_in_a_rendered_program() {
    assert_eq!(text_of("root = Text(@Capitalize(\"new york-style (café)\"))"), "New York-Style (Café)");
    assert_eq!(text_of("root = Text(@Format(1234567.891, \"compact\", 1))"), "1.2M");
    assert_eq!(text_of("root = Text(@Plural(3, \"guest\"))"), "3 guests");
    assert_eq!(text_of("root = Text(@Duration(4800))"), "1h 20m");
    assert_eq!(text_of("root = Text(@Pad(7, 3) + @Upper(\"ß\") + @Trim(\"  x \"))"), "007SSx");
    assert_eq!(text_of("root = Text(@Join(@Split(\"a, b,,c\"), \"|\"))"), "a|b|c");
    assert_eq!(text_of("root = Text(@Default($missing, \"fallback\"))"), "fallback");
    assert_eq!(text_of("root = Text(@Replace(\"a-b-c\", \"-\", \"\"))"), "abc");
    assert_eq!(text_of("root = Text(@Lower(\"ÀB\"))"), "àb");
}

#[test]
fn color_function_runs_in_a_rendered_program() {
    assert_eq!(text_of("root = Text(@MixColor(\"#ffffff\", \"#0285ff\", 0.5))"), "#81c2ff");
    assert_eq!(text_of("root = Text(@MixColor(\"#000\", \"#fff\", 2))"), "#ffffff");
}

#[test]
fn date_functions_run_in_a_rendered_program() {
    assert_eq!(text_of("root = Text(@FormatDate(\"2026-10-09\", \"long\"))"), "Friday, October 9, 2026");
    assert_eq!(text_of("root = Text(@AddMonths(\"2026-01-31\", 1))"), "2026-02-28");
    assert_eq!(text_of("root = Text(@StartOf(\"2026-10-09\", \"week\"))"), "2026-10-05");
    assert_eq!(text_of("root = Text(@DaysBetween(\"2026-10-09\", \"2026-10-19\") + \"\")"), "10");
    assert_eq!(text_of("root = Text(@MonthsBetween(\"1990-05-20\", @Today()) + \"\")"), "438");
    // the fixed clock is 2026-12-11T21:30:45.123Z, the fixed zone is UTC-5
    assert_eq!(text_of("root = Text(@Now())"), "2026-12-11T21:30:45.123Z");
    assert_eq!(text_of("root = Text(@Today())"), "2026-12-11");
    assert_eq!(text_of("root = Text(@FormatDate(@Now(), \"datetime\"))"), "Dec 11, 4:30 PM");
}

#[test]
fn today_follows_the_injected_time_zone() {
    // 2026-12-12T03:30Z is still December 11 in New York and already December 12 in Tokyo.
    let at = 1_797_046_200_000;
    let ny = FunctionEnv::system().with_fixed_clock(at).with_utc_offset(|_| -5 * 3600);
    let tokyo = FunctionEnv::system().with_fixed_clock(at).with_utc_offset(|_| 9 * 3600);
    let today = |env| call(&env, "Today", &args(json!({}))).unwrap().unwrap();
    assert_eq!(today(ny), json!("2026-12-11"));
    assert_eq!(today(tokyo), json!("2026-12-12"));
}

#[test]
fn data_functions_feed_a_chart() {
    let sales = r#"[{"r": "N", "amt": 10, "d": "2026-01-05"}, {"r": "S", "amt": 20, "d": "2026-01-06"}, {"r": "N", "amt": 5, "d": "2026-03-02"}]"#;
    assert_eq!(
        chart_data(&format!("root = Chart(\"bar\", @GroupBy({sales}, \"r\", \"amt\"))")),
        json!([{"key": "N", "value": 15}, {"key": "S", "value": 20}])
    );
    assert_eq!(
        chart_data(&format!("root = Chart(\"line\", @Bucket({sales}, \"d\", \"month\", \"amt\"))")),
        json!([{"key": "2026-01", "value": 30}, {"key": "2026-02", "value": 0}, {"key": "2026-03", "value": 5}])
    );
    assert_eq!(
        chart_data(&format!("root = Chart(\"bar\", @Pivot({sales}, \"r\", \"r\", \"amt\"))")),
        json!([{"key": "N", "N": 15, "S": 0}, {"key": "S", "N": 0, "S": 20}])
    );
    assert_eq!(
        chart_data("root = Chart(\"bar\", @Histogram([1, 2, 2, 3, 9], 2))"),
        json!([{"key": "1", "value": 4}, {"key": "5", "value": 1}])
    );
    assert_eq!(text_of("root = Text(@Top([{\"n\": \"a\", \"v\": 3}, {\"n\": \"b\", \"v\": 9}], \"v\", 1)[0].n)"), "b");
    assert_eq!(text_of("root = Text(@Join(@Cumulative([1, 2, 3], \"\")))"), "1, 3, 6");
    assert_eq!(text_of("root = Text(@Join(@MovingAvg([1, 2, 3, 4], \"\", 2)))"), "1, 1.5, 2.5, 3.5");
    assert_eq!(text_of("root = Text(@Change(120, 100) + \"\")"), "20");
    assert_eq!(text_of("root = Text(@Stats([1, 2, 3, 4]).median + \"\")"), "2.5");
    assert_eq!(
        text_of("root = Text(@Join(@Between([{\"x\": 1}, {\"x\": 5}, {\"x\": 9}], \"x\", 2, 8), \",\", \"x\"))"),
        "5"
    );
}

#[test]
fn random_functions_use_the_injected_source() {
    let env = FunctionEnv::system().with_random(|| 0.75);
    let (root, problems) =
        render_with(env, "root = Text(@Pick([\"a\", \"b\", \"c\", \"d\"]) + @Random(10, 20, true) + \"\")");
    assert!(problems.is_empty(), "{problems:?}");
    // floor(0.75 * 4) = 3 -> "d"; 10 + floor(0.75 * 11) = 18
    assert_eq!(root.str_prop("text"), Some("d18"));
}

#[test]
fn random_functions_keep_their_invariants_with_the_system_source() {
    let env = FunctionEnv::system();
    for _ in 0..500 {
        let x = call(&env, "Random", &args(json!({"min": 2.5, "max": 7.5}))).unwrap().unwrap().as_f64().unwrap();
        assert!((2.5..7.5).contains(&x), "{x}");
        let k = call(&env, "Random", &args(json!({"min": 3, "max": 6, "integer": true})))
            .unwrap()
            .unwrap()
            .as_f64()
            .unwrap();
        assert!((3.0..=6.0).contains(&k) && k.fract() == 0.0, "{k}");
        let swapped = call(&env, "Random", &args(json!({"min": 9, "max": 1}))).unwrap().unwrap().as_f64().unwrap();
        assert!((1.0..9.0).contains(&swapped), "{swapped}");
    }
    let list = json!([1, 2, 3, 4, 5, 6, 7, 8]);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..300 {
        let picked = call(&env, "Pick", &args(json!({"list": list}))).unwrap().unwrap();
        assert!(list.as_array().unwrap().contains(&picked));
        seen.insert(picked.to_string());
        let shuffled = call(&env, "Shuffle", &args(json!({"list": list}))).unwrap().unwrap();
        let mut sorted: Vec<i64> = shuffled.as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        sorted.sort_unstable();
        assert_eq!(sorted, [1, 2, 3, 4, 5, 6, 7, 8], "a shuffle is a permutation");
    }
    assert!(seen.len() >= 6, "Pick should reach most items, saw {seen:?}");
    assert_eq!(call(&env, "Pick", &args(json!({"list": []}))).unwrap().unwrap(), Json::Null);
    assert!(call(&env, "Random", &args(json!({"min": 1.2, "max": 1.8, "integer": true}))).unwrap().is_err());
}

#[test]
fn the_system_clock_and_zone_are_sane() {
    let env = FunctionEnv::system();
    let now = call(&env, "Now", &args(json!({}))).unwrap().unwrap();
    let today = call(&env, "Today", &args(json!({}))).unwrap().unwrap();
    let (now, today) = (now.as_str().unwrap().to_string(), today.as_str().unwrap().to_string());
    assert_eq!(now.len(), 24, "{now}");
    assert!(now.ends_with('Z') && now.as_bytes()[10] == b'T', "{now}");
    assert_eq!(today.len(), 10, "{today}");
    // today in the local zone is within one day of the UTC date of now
    let between = call(&env, "DaysBetween", &args(json!({"from": &now[..10], "to": today}))).unwrap().unwrap();
    assert!((-1.0..=1.0).contains(&between.as_f64().unwrap()), "{between}");
    let offset = env.utc_offset_secs(0);
    assert!((-14 * 3600..=14 * 3600).contains(&offset), "{offset}");
}

#[test]
fn errors_and_limits_of_the_function_layer() {
    let env = fixed_env();
    let err = |name: &str, a: Json| call(&env, name, &args(a)).unwrap().unwrap_err();
    assert_eq!(err("Pow", json!({"base": 10, "exponent": 400})), "result is not a finite number");
    assert_eq!(err("Chunk", json!({"list": [1], "size": 0})), "size must be 1 or more");
    assert_eq!(err("Range", json!({"start": 0, "end": 10, "step": 0})), "step must be a non-zero number");
    assert_eq!(err("Range", json!({"start": 0, "end": 20000})), "more than 10000 items");
    assert_eq!(err("Histogram", json!({"values": [1], "bins": 0})), "bins must be from 1 to 500");
    assert_eq!(err("MovingAvg", json!({"rows": [1], "field": "", "window": 0})), "window must be at least 1");
    assert_eq!(err("MixColor", json!({"from": "red", "to": "#fff", "t": 0.5})), "not a hex color: red");
    assert_eq!(err("Payment", json!({"principal": 1, "rate": 1, "periods": 0})), "periods must be positive");
    assert_eq!(err("AddDays", json!({"date": "2026-02-30", "days": 1})), "invalid date \"2026-02-30\"");
    assert_eq!(err("AddDays", json!({"date": "9999-12-31", "days": 365_243_000_000_i64})), "Invalid time value");
    let big: Vec<i64> = (0..10_000).collect();
    assert_eq!(err("Append", json!({"list": big, "item": 1})), "more than 10000 items");
    assert_eq!(call(&env, "NoSuchFunction", &args(json!({}))).map(|_| ()), None);
    // null results that are values, not errors
    assert_eq!(call(&env, "Sqrt", &args(json!({"number": -4}))).unwrap().unwrap(), Json::Null);
    assert_eq!(call(&env, "Change", &args(json!({"current": 5, "previous": 0}))).unwrap().unwrap(), Json::Null);
}

#[test]
fn text_functions_handle_unicode() {
    let env = fixed_env();
    let run = |name: &str, a: Json| call(&env, name, &args(a)).unwrap().unwrap();
    assert_eq!(run("Upper", json!({"text": "straße ǆ"})), json!("STRASSE Ǆ"));
    assert_eq!(run("Lower", json!({"text": "ΑΣ İ"})), json!("ας i\u{307}"));
    assert_eq!(run("Capitalize", json!({"text": "élan vital-ǆungla"})), json!("Élan Vital-Ǆungla"));
    assert_eq!(run("Slice", json!({"list": "😀a", "start": 2})), json!("a"));
    assert_eq!(run("Pad", json!({"value": "é", "length": 3, "char": "-"})), json!("--é"));
    assert_eq!(run("Trim", json!({"text": "\u{a0}\u{feff} x \u{2003}"})), json!("x"));
    assert_eq!(run("Split", json!({"text": "é;😀;", "sep": ";"})), json!(["é", "😀"]));
}

#[test]
fn non_finite_numbers_cross_the_json_boundary_and_cannot_be_forged() {
    let env = fixed_env();
    // @Stats of two huge numbers: the mean overflows to Infinity, as in JavaScript.
    let stats = super::call_value(&env, "Stats", &args(json!({"values": [1e308, 1e308]}))).unwrap().unwrap();
    let openui_lang::Value::Map(fields) = &stats else { panic!("{stats:?}") };
    assert_eq!(fields.get("mean"), Some(&openui_lang::Value::Num(f64::INFINITY)));
    // The plain JSON API has no Infinity: null there, as JSON.stringify writes it.
    assert_eq!(call(&env, "Stats", &args(json!({"values": [1e308, 1e308]}))).unwrap().unwrap()["mean"], Json::Null);
    // An Infinity argument reaches a function as a number (JS: Plural prints "∞").
    let inf = super::value_to_json(&openui_lang::Value::Num(f64::INFINITY));
    assert_eq!(super::number_of(&inf), Some(f64::INFINITY));
    let plural = call(&env, "Plural", &args(json!({"n": inf, "word": "cat"}))).unwrap().unwrap();
    assert_eq!(plural, json!("∞ cats"));
    // Text that looks like the marker but lacks the per-process token stays text.
    for fake in ["\u{0}openui-non-finite-0000000000000000:+Infinity", "+Infinity", "NaN"] {
        assert_eq!(super::json_to_value(&json!(fake)), openui_lang::Value::Str(fake.into()));
        assert_eq!(super::number_of(&json!(fake)), None);
    }
}

#[test]
fn date_text_is_read_by_the_v8_parser() {
    let env = fixed_env();
    let run = |a: Json| call(&env, "FormatDate", &args(a)).unwrap().unwrap();
    // A lone number is January of 2001; "1,2,3" is month, day, year.
    assert_eq!(run(json!({"date": "1", "style": "iso"})), json!("2001-01-01"));
    assert_eq!(run(json!({"date": "1,2,3", "style": "iso"})), json!("2003-01-02"));
    assert_eq!(
        run(json!({"date": "Fri Oct 09 2026 21:30:00 GMT-0400 (Eastern Daylight Time)", "style": "iso"})),
        json!("2026-10-09")
    );
}
