# openui-gtk patches to openui-lang 0.1.1

Base: `openui-lang` 0.1.1 from crates.io, identical to https://github.com/wenod/openui-lang at
commit `ae21983c2754a44d7ef02f576227cadeedf58559` (2026-12-03). MIT; the ported Thesys code is
under `LICENSE-openui`. Vendored files: `src/`, `LICENSE`, `LICENSE-openui`, `README.md`,
`rustfmt.toml`, and `Cargo.toml` (the crate's original `Cargo.toml.orig`, with `publish = false`
and the version suffix `+openui-gtk.1`). The crate's tests and its fixture copy are not vendored.

Reproduce: `diff -ru <crates.io openui-lang-0.1.1>/src vendor/openui-lang/src` gives exactly the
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

## Considered in M4, not applied: incremental streaming parse

Measured with `benches/src/bin/bench-parser.rs` (numbers in `docs/BENCH.md`,
`artifacts/benchmarks/parser.json`): `Stream::push` keeps completed statements but re-runs
`prepare` and `build` over the whole program on every call, and `build` is most of the cost
(65-100%). A patch that only re-scans the new statements would leave `build` in place, so it
was not made. The SDK instead parses once per render (D-014 in `docs/DECISIONS.md`) and skips
the redundant final parse on `finish`. The vendored sources are unchanged; L1 stays 59/59.
