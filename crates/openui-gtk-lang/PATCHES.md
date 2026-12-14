# openui-gtk-lang: patches to openui-lang 0.1.1

Base: `openui-lang` 0.1.1 from crates.io, identical to https://github.com/wenod/openui-lang at
commit `ae21983c2754a44d7ef02f576227cadeedf58559` (2026-12-03). MIT; the ported Thesys code is
under `LICENSE-openui`. Files taken over: `src/`, `LICENSE`, `LICENSE-openui`, `README.md` (now
`README-upstream.md`), `rustfmt.toml`, and `Cargo.toml` (the crate's original `Cargo.toml.orig`;
since 0.2.0 renamed to `openui-gtk-lang` with its own version and metadata). The crate's tests
and its fixture copy are not included.

Reproduce: `diff -ru <crates.io openui-lang-0.1.1>/src crates/openui-gtk-lang/src` gives exactly the
patches below.

## 0001-runtime-library-functions.patch

`Runtime` (the running page: state, queries, actions) evaluates through a private `Host`
implementation whose `function` method is the trait default, so a library's custom functions
(`@Upper` in the conformance library, all 59 Intelligent UI functions) always failed with
"no implementation" inside a running page. Only the standalone `Eval` API accepted a host with
functions. The patch adds `runtime::Functions`, `Runtime::set_functions` and forwards
`Host::function` to it. Behaviour without `set_functions` is unchanged.

Evidence: this repository's conformance runner, run against unpatched crates.io 0.1.1, passes
57/59 level-1 cases; the two failures (`evaluation/010-function-registered`,
`errors/014-function-literal-args`) are exactly custom-function evaluation
(`artifacts/evaluation/openui-lang-0.1.1-unpatched-conformance-l1.json`). With the patch: 59/59.

Upstreamable: yes; a PR to wenod/openui-lang can be drafted later (not sent).

## 0002-runtime-step-budget.patch (M5, `feat/hardening`)

The evaluator stops after `eval::MAX_STEPS` (1,000,000) steps per evaluation and reports a
`too-large` problem; the budget was a constant. The patch adds `Eval::with_max_steps` and
`Runtime::set_max_steps`, and every evaluation the `Runtime` starts (page tree, query
arguments and defaults, refresh intervals, action plans) uses the runtime's budget. The default
is unchanged (`MAX_STEPS`), so behaviour without `set_max_steps` is identical. Evaluations
outside `Runtime` (`parse.rs` constant folding, `check.rs`) keep `MAX_STEPS`.

Used by `openui-gtk`'s `Limits::max_eval_steps` (configurable per view). The patch file applies on top
of 0001 (`patch -p1` in `crates/openui-gtk-lang`). Upstreamable: yes.

## 0003-builtins-match-upstream.patch (M8, `feat/m8`)

The 14 built-in functions (`src/builtins.rs`, `@Each` in `src/eval.rs`) were checked against
1,172 goldens generated from the pinned upstream evaluator (`@openuidev/lang-core` 1.3.0 at
`1d57534`, `scripts/gen-builtin-goldens.cjs`, `tests/fixtures/local/builtins/goldens.json`);
58 differed before this patch, 0 after. Fixes, each matching upstream's `builtins.ts` /
`evaluator.ts`:

- `@Sort` runs V8's `Array.prototype.sort` (TimSort with binary insertion sort, run merging and
  galloping, ported from V8's `array-sort.tq`) instead of a plain merge sort. Upstream's
  comparator is not a consistent order when numbers and text mix, so the result depends on the
  exact comparisons; with V8's algorithm the order is the same (checked on 257 sort goldens,
  including 144 seeded arrays of 40 to 1,567 elements). Sort keys are computed once per
  element.
- Field paths (`@Sort`, `@Filter`) read like `resolveField`: `length` of lists and strings,
  canonical list indices only (`"01"` and `"+1"` are no index), string indices (one UTF-16
  unit), and null along the path is `undefined`.
- `@Sum` and `@Avg` start from +0 like `reduce(..., 0)` (Rust's float `sum()` starts from -0,
  so `@Sum([])` was -0, visible as "-0" through `@Format`).
- `@Min` and `@Max` order -0 below +0 like `Math.min` / `Math.max`; `js::round` (`@Round`)
  returns -0 for a negative input that rounds to zero, like `Math.round`.
- `@Each` with an empty loop variable name returns `[]` (upstream `if (!varName) return []`).
- `Value::to_json` writes every whole number below 2^64 in magnitude as a JSON integer, as
  `JSON.stringify` does (it stopped at 2^53, so 2^53 came out as `9007199254740992.0`).

Upstreamable: yes (each item is a behaviour difference from the TypeScript reference).

## 0004-pending-reference-elements.patch (`judge-fixes`)

While a reply streams, a list item that names a statement which has not arrived yet
(`root = Stack([title, chart])` before `chart = ...`) is dropped, so a renderer cannot hold its
place. The patch adds `Library::pending: Option<String>`. When it is set, such a reference
becomes an element of that component with one `name` prop (and the statement name as its
identity) instead of disappearing; it is still listed in `unresolved`. `None` is the default and
keeps upstream behaviour byte for byte, so conformance and the differential test are unchanged.
openui-gtk sets it only for parses of a stream that has not ended, and only when the view opts in
(`ViewOptions::with_placeholders`); the final parse always uses the unmodified library.

Upstreamable: maybe (it is a renderer convenience, not a spec behaviour).

## Considered in M4, not applied: incremental streaming parse

Measured with `benches/src/bin/bench-parser.rs` (numbers in `docs/BENCH.md`,
`artifacts/benchmarks/parser.json`): `Stream::push` keeps completed statements but re-runs
`prepare` and `build` over the whole program on every call, and `build` is most of the cost
(65-100%). A patch that only re-scans the new statements would leave `build` in place, so it
was not made. The SDK instead parses once per render (D-014 in `docs/DECISIONS.md`) and skips
the redundant final parse on `finish`. M4 left the vendored sources unchanged; L1 stays 59/59.
