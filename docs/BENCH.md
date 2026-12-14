# Benchmarks (M4)

Every number here was measured by `scripts/bench.sh` on one machine and is copied from
`artifacts/benchmarks/{parser,gtk-replay}.{json,csv}` (tables printed by
`python3 -I scripts/bench-tables.py`). Nothing is estimated.

## Setup

| | |
| --- | --- |
| Machine | AMD Ryzen 9 7940HS (16 logical CPUs), 14.8 GiB RAM, Linux 7.0.0-44, Ubuntu 24.04.4 |
| Build | release profile, `openui-gtk-bench` only; commit `89ecdf9` (the GTK run had the first-widget metric fix from the next commit, hence `-dirty` in the JSON) |
| Display | **headless: Xvfb, no compositor, no vsync, GSK Cairo renderer**, GTK 4.14.5. Frame clock timing under Xvfb is not a real display's; treat "missed frames" as relative between modes, not as what a user would see |
| Load | other builds ran on the machine at the same time (load average 4-8 during the parser run, 9-11 during the GTK run), so absolute numbers carry noise |
| Warmup / repeats | parser: one warmup parse, best of 3 for batch; GTK: 1 warmup run + 3 repeats (60 tokens/s: 2 repeats), percentiles over all renders of all repeats |
| Reproduce | `FORCE_XVFB=1 ./scripts/bench.sh` (or `ONLY=parser`, `ONLY=gtk`, `REPEATS=n`); it builds in release and runs `cargo clean --release` afterwards |

Workloads (`benches/src/lib.rs`, seeded): `flat-n` (a root `Col` listing n-1 leaf statements),
`nested-n` (a branching-4 tree of `Card`/`Col`/`Row`), `form-n` (labelled inputs, selects,
checkboxes, sliders with `$state`), `table-like-n` (rows of 5 cells built from `Row`/`Text`/`Badge`
as a stand-in: `Table` is M3), `chart-like-n` (bars as `Row`s whose label is computed with
`@Round(data[i] * 1.5, 1)` from a shared data list; `Chart` is M3). Statement counts are
20/200/2000 (form: 18/198/1998, a multiple of its 9-statement block).

Replays: **burst** = 64-byte chunks every 1 ms (a fast model or a replayed transcript);
**60tps** = 4-byte chunks (about one token) every 16.67 ms. **keyed** is the SDK as shipped;
**rebuild-all** (`ViewOptions::with_rebuild_all`, hidden) disposes and recreates every widget
on every render, the naive baseline. Both go through the same scheduler.

Definitions: *apply* = render tree build + reconcile with all GTK calls for one render;
*flush* = apply + the runtime parse of the text received since the last render (one
main-thread slice); *first widget* = first push to the first render after which the root and
one child are mounted (`flat`/`table-like` list every child in the root statement, which
streams first, so their first child appears only after that long line); *settle* = first push
to the end of the render after `finish()`; *finish runtime / apply* = the final parse +
runtime update, then the final render; *edit* = one statement changed with `apply_patch`
after the stream; *missed frames* = frame clock gaps over 1.5 frames, counted in frames.

## Target vs actual

Target: p95 apply < 8 ms at 200 statements.

| 200 statements, keyed | burst p95 apply | 60tps p95 apply | met? |
| --- | ---: | ---: | --- |
| flat-200 | 1.47 ms | 0.95 ms | yes |
| nested-200 | 1.90 ms | not run | yes |
| table-like-200 | 6.20 ms | not run | yes |
| form-198 | 14.92 ms | 1.58 ms | **missed in burst** (5 renders, each creating ~30 form widgets with their controllers); met at 60 tokens/s |
| chart-like-200 | 14.64 ms | not run | **missed** (apply includes the tree build; chart-like's runtime tree is heavy, see the parser table: 5.7 ms per tree read alone) |

Keyed vs rebuild-all at 200 statements: p95 apply 1.5 vs 8.2 ms (flat), 1.9 vs 7.3 (nested),
14.9 vs 45.6 (form), 6.2 vs 34.2 (table-like); a one-statement edit applies in 0.4-2.4 ms
keyed vs 7.5-41 ms rebuilt (flat, nested, form, table-like). At 60 tokens/s the keyed SDK missed no frames in any workload;
rebuild-all missed 1,207 frames on flat-200 and 798 on form-198.

At 2,000 statements the target is far out of reach in burst mode: keyed p95 apply 10.5-47 ms,
flush p95 26-97 ms (the parse of the whole program per render dominates, see below), against
56-360 ms for rebuild-all.

### Vendored parser, headless (no GTK)

| workload | bytes | tokens | batch parse+eval+tree ms | build share of one parse ms | one more token at the end ms (parse / runtime / tree) | whole stream, 1 parse per token ms | 1 parse per 16 tokens ms | 1 parse per line ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| flat-20 | 951 | 238 | 0.10 | 0.06 | 0.064 / 0.003 / 0.016 | 10 | 1 | 1 |
| nested-20 | 676 | 169 | 0.10 | 0.07 | 0.084 / 0.004 / 0.005 | 8 | 1 | 1 |
| form-18 | 542 | 136 | 0.11 | 0.06 | 0.077 / 0.005 / 0.014 | 6 | 1 | 1 |
| table-like-20 | 1920 | 480 | 0.34 | 0.22 | 0.251 / 0.011 / 0.044 | 74 | 5 | 3 |
| chart-like-20 | 1917 | 480 | 0.56 | 0.32 | 0.364 / 0.020 / 0.158 | 123 | 9 | 6 |
| flat-200 | 10257 | 2565 | 0.83 | 0.48 | 0.586 / 0.022 / 0.106 | 884 | 58 | 77 |
| nested-200 | 7292 | 1823 | 1.06 | 0.82 | 0.980 / 0.026 / 0.049 | 894 | 61 | 96 |
| form-198 | 6163 | 1541 | 1.16 | 0.65 | 0.758 / 0.033 / 0.243 | 759 | 49 | 108 |
| table-like-200 | 20562 | 5141 | 3.18 | 2.85 | 2.539 / 0.171 / 0.356 | 8175 | 515 | 332 |
| chart-like-200 | 21375 | 5344 | 18.54 | 13.90 | 10.960 / 0.952 / 5.691 | - | - | 1664 |
| flat-2000 | 108113 | 27029 | 13.61 | 11.91 | 11.916 / 0.544 / 0.625 | - | - | 11795 |
| nested-2000 | 78315 | 19579 | 18.83 | 17.04 | 17.216 / 0.830 / 0.548 | - | - | 17303 |
| form-1998 | 67064 | 16766 | 14.43 | 11.14 | 11.141 / 1.034 / 2.259 | - | - | 16333 |
| table-like-2000 | 210448 | 52612 | 56.36 | 45.53 | 50.520 / 3.529 / 6.131 | - | - | - |
| chart-like-2000 | 223278 | 55820 | 70.37 | 65.66 | 35.348 / 3.391 / 19.493 | - | - | - |

### GTK replay (headless: Xvfb (no compositor, no vsync), GSK cairo)

Replay `burst`: 64-byte chunks every 1 ms.

| workload | mode | renders | apply p50 / p95 / p99 / max ms | flush p95 / max ms | flushes > 16.7 ms | missed frames | first widget ms | settle ms | finish runtime / apply ms | one edit apply ms | created / updated / destroyed | CPU ms | RSS MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| flat-20 | keyed | 2.0 | 0.12 / 0.91 / 0.91 / 0.91 | 1.18 / 1.18 | 0 | 0 | 16.1 | 22 | 0.26 / 0.83 | 0.14 | 20 / 1 / 0 | 10 | 151 |
| flat-20 | rebuild-all | 2.0 | 0.10 / 0.90 / 0.90 / 0.90 | 1.25 / 1.25 | 0 | 0 | 16.1 | 26 | 0.28 / 0.63 | 0.87 | 21 / 0 / 1 | 13 | 151 |
| nested-20 | keyed | 2.0 | 0.06 / 0.60 / 0.60 / 0.60 | 0.87 / 0.87 | 0 | 0 | 0.1 | 17 | 0.31 / 0.55 | 0.06 | 20 / 2 / 0 | 7 | 151 |
| nested-20 | rebuild-all | 2.0 | 0.07 / 0.55 / 0.55 / 0.55 | 0.86 / 0.86 | 0 | 0 | 0.2 | 15 | 0.27 / 0.50 | 0.58 | 22 / 0 / 2 | 10 | 151 |
| flat-200 | keyed | 7.7 | 1.01 / 1.47 / 1.82 / 1.82 | 2.92 / 2.96 | 0 | 0 | 28.2 | 183 | 1.02 / 1.09 | 0.50 | 200 / 172 / 0 | 97 | 151 |
| flat-200 | rebuild-all | 7.0 | 2.41 / 8.21 / 13.45 / 13.45 | 9.79 / 14.96 | 0 | 28 | 22.1 | 271 | 1.19 / 6.69 | 7.49 | 673 / 0 / 473 | 207 | 151 |
| nested-200 | keyed | 6.0 | 1.14 / 1.90 / 1.90 / 1.90 | 3.52 / 3.52 | 0 | 3 | 0.2 | 140 | 1.82 / 1.14 | 0.42 | 200 / 196 / 0 | 80 | 154 |
| nested-200 | rebuild-all | 5.0 | 2.15 / 7.29 / 7.29 / 7.29 | 9.16 / 9.16 | 0 | 13 | 0.2 | 179 | 1.85 / 4.89 | 7.84 | 502 / 0 / 302 | 123 | 154 |
| flat-2000 | keyed | 47.7 | 2.99 / 10.50 / 14.23 / 14.26 | 25.95 / 34.74 | 30 | 109 | 234.0 | 1790 | 17.20 / 11.02 | 10.23 | 2000 / 17819 / 0 | 1363 | 183 |
| flat-2000 | rebuild-all | 20.3 | 4.46 / 66.92 / 96.80 / 96.80 | 80.66 / 111.95 | 18 | 451 | 230.8 | 2457 | 13.74 / 68.42 | 83.88 | 8777 / 0 / 6777 | 2207 | 183 |
| nested-2000 | keyed | 27.0 | 3.66 / 11.55 / 17.64 / 17.64 | 31.72 / 42.41 | 25 | 109 | 0.2 | 1326 | 25.09 / 9.91 | 7.78 | 2056 / 8268 / 56 | 1033 | 186 |
| nested-2000 | rebuild-all | 18.7 | 8.22 / 72.92 / 86.24 / 86.24 | 94.43 / 108.25 | 22 | 352 | 0.3 | 1969 | 22.01 / 73.89 | 81.11 | 12063 / 0 / 10063 | 1780 | 185 |
| form-198 | keyed | 5.0 | 4.31 / 14.92 / 14.92 / 14.92 | 16.28 / 16.28 | 0 | 4 | 34.1 | 126 | 1.71 / 3.52 | 0.73 | 133 / 95 / 0 | 67 | 191 |
| form-198 | rebuild-all | 4.7 | 12.07 / 45.58 / 45.58 / 45.58 | 46.69 / 46.69 | 5 | 21 | 28.3 | 196 | 1.12 / 37.91 | 38.35 | 353 / 0 / 220 | 143 | 191 |
| table-like-200 | keyed | 12.3 | 2.31 / 6.20 / 6.36 / 6.36 | 9.39 / 10.18 | 0 | 4 | 31.6 | 346 | 3.62 / 4.74 | 2.35 | 996 / 1110 / 0 | 207 | 191 |
| table-like-200 | rebuild-all | 9.0 | 8.02 / 34.18 / 37.29 / 37.29 | 38.70 / 41.60 | 8 | 71 | 29.0 | 496 | 4.32 / 34.18 | 41.41 | 3751 / 0 / 2755 | 430 | 191 |
| chart-like-200 | keyed | 11.0 | 6.46 / 14.64 / 18.81 / 18.81 | 28.13 / 30.01 | 12 | 15 | 0.3 | 400 | 11.46 / 14.49 | 12.49 | 794 / 873 / 0 | 230 | 191 |
| chart-like-200 | rebuild-all | 10.0 | 8.17 / 28.18 / 28.86 / 28.86 | 40.12 / 40.18 | 12 | 39 | 0.3 | 426 | 11.36 / 28.18 | 29.81 | 3263 / 0 / 2469 | 303 | 191 |
| form-1998 | keyed | 21.3 | 13.81 / 40.70 / 50.57 / 50.57 | 54.23 / 64.14 | 32 | 92 | 36.7 | 1178 | 12.71 / 23.06 | 11.80 | 1333 / 4671 / 0 | 817 | 236 |
| form-1998 | rebuild-all | 13.3 | 7.95 / 360.07 / 392.94 / 392.94 | 376.29 / 406.92 | 15 | 364 | 29.7 | 1721 | 13.98 / 365.99 | 480.96 | 5749 / 0 / 4416 | 1530 | 236 |
| table-like-2000 | keyed | 47.7 | 6.99 / 46.92 / 68.19 / 74.98 | 97.15 / 143.49 | 71 | 411 | 228.6 | 3566 | 59.73 / 68.19 | 50.88 | 9996 / 28574 / 0 | 2950 | 289 |
| table-like-2000 | rebuild-all | 22.7 | 12.92 / 333.02 / 427.99 / 427.99 | 382.53 / 480.26 | 34 | 1086 | 228.9 | 5209 | 57.56 / 414.76 | 457.49 | 45095 / 0 / 35099 | 4957 | 289 |
| chart-like-2000 | keyed | 32.3 | 39.85 / 46.55 / 48.10 / 48.10 | 88.33 / 93.31 | 62 | 247 | 0.2 | 3576 | 45.18 / 41.90 | 41.71 | 398 / 1465 / 0 | 1770 | 298 |
| chart-like-2000 | rebuild-all | 31.0 | 47.35 / 55.77 / 61.59 / 61.59 | 96.02 / 103.20 | 60 | 296 | 0.3 | 3608 | 41.58 / 54.44 | 54.06 | 7519 / 0 / 7121 | 2010 | 297 |

Replay `60tps`: 4-byte chunks (about one token) every 16.67 ms; at most 2 repeats.

| workload | mode | renders | apply p50 / p95 / p99 / max ms | flush p95 / max ms | flushes > 16.7 ms | missed frames | first widget ms | settle ms | finish runtime / apply ms | one edit apply ms | created / updated / destroyed | CPU ms | RSS MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| flat-20 | keyed | 125.0 | 0.11 / 0.32 / 0.39 / 0.45 | 0.54 / 0.67 | 0 | 0 | 460.2 | 3971 | 0.00 / 0.13 | 0.11 | 20 / 458 / 0 | 380 | 281 |
| flat-20 | rebuild-all | 121.0 | 0.69 / 1.23 / 1.44 / 1.50 | 1.51 / 1.78 | 0 | 0 | 470.4 | 3977 | 0.24 / 0.83 | 0.65 | 1184 / 0 / 1164 | 700 | 281 |
| nested-20 | keyed | 88.0 | 0.14 / 0.33 / 0.38 / 0.39 | 0.62 / 0.78 | 0 | 0 | 166.2 | 2821 | 0.00 / 0.14 | 0.06 | 20 / 429 / 0 | 285 | 283 |
| nested-20 | rebuild-all | 87.5 | 0.55 / 1.05 / 1.12 / 1.19 | 1.38 / 1.48 | 0 | 0 | 166.2 | 2826 | 0.00 / 0.82 | 0.57 | 922 / 0 / 902 | 425 | 283 |
| form-18 | keyed | 73.5 | 0.14 / 0.71 / 1.47 / 1.48 | 1.01 / 1.78 | 0 | 0 | 173.5 | 2267 | 0.00 / 0.23 | 0.11 | 13 / 204 / 0 | 230 | 283 |
| form-18 | rebuild-all | 70.5 | 2.49 / 7.96 / 13.41 / 14.57 | 8.30 / 14.84 | 0 | 1 | 185.2 | 2279 | 0.00 / 4.34 | 4.31 | 520 / 0 / 508 | 450 | 283 |
| flat-200 | keyed | 1296.0 | 0.42 / 0.95 / 1.27 / 1.98 | 2.51 / 4.83 | 0 | 0 | 4635.2 | 42757 | 0.01 / 1.04 | 0.71 | 200 / 40604 / 0 | 6115 | 238 |
| flat-200 | rebuild-all | 1261.0 | 2.93 / 6.21 / 8.23 / 14.78 | 7.25 / 17.00 | 1 | 1207 | 4643.1 | 42831 | 0.93 / 6.37 | 5.88 | 106193 / 0 / 105993 | 29700 | 238 |
| form-198 | keyed | 775.5 | 0.64 / 1.58 / 2.04 / 2.59 | 3.12 / 4.91 | 0 | 0 | 563.9 | 25691 | 0.00 / 1.60 | 0.81 | 133 / 17968 / 0 | 4190 | 214 |
| form-198 | rebuild-all | 555.5 | 8.71 / 40.60 / 49.73 / 61.15 | 42.09 / 63.12 | 393 | 798 | 565.3 | 25795 | 1.15 / 39.12 | 40.66 | 33878 / 0 / 33744 | 13235 | 211 |

## Findings

- **The vendored parser is the bottleneck, not GTK.** Each `Stream::push` rebuilds the whole
  program (`build` is most of a full-buffer parse: 65-100% at 200 and 2,000 statements), so one more token at the end of a
  2,000-statement program costs 11-51 ms of parsing, and a token-per-parse stream is
  quadratic (table-like-200: 8.2 s total, vs 3.2 ms for one batch parse). Coalescing to one
  parse per render (what the SDK does) cuts that 16x at 16 tokens per parse. The adaptive
  frame interval keeps the main thread about half free when a flush is slower than a frame.
  No vendor patch: an incremental statement parse would not remove `build` (D-014).
- **Finish**: when the last render already parsed all text, `finish()` only ends the stream
  (finish runtime 0.00-0.01 ms at 60 tokens/s); with text pending it is one parse (burst:
  1-60 ms at 200-2,000 statements). The final render reuses every widget (created 0 in the
  GTK stress test).
- **chart-like-2000 renders 99 of 1,998 bars**: every bar inlines the 1,998-value data list,
  so materialization hits the runtime's size budget (`MAX_SIZE` 200,000 nodes in
  `crates/openui-gtk-lang/src/materialize.rs`). Its numbers measure a truncated tree; it is a
  stress case for the budget, not a realistic chart (`Chart` in M3 takes the list once).
- RSS stays under 300 MiB for the whole GTK run (one process, all workloads in sequence).

## Frame cost (0.2.0)

`./scripts/frame-cost.sh` (release build, `bench-gtk --frame-cost --repeats 3`): each program is
streamed in 64-byte chunks into a real GTK window with the SDK as shipped
(`ViewOptions::default()`, placeholders on, keyed reconciler). An **update** is one render: the
runtime parse of the text so far, the render tree, and the reconcile with every GTK call it
makes. *GTK apply* is the reconcile part alone. Headless Xvfb, GSK Cairo, no compositor or
vsync, inside a 3-CPU cgroup on a shared machine (load 5-8); raw numbers in
[`artifacts/benchmarks/frame-cost.json`](../artifacts/benchmarks/frame-cost.json).

| Workload | Statements | Nodes mounted | Updates per stream | Update p50 | Update p95 | GTK apply p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| flat | 200 | 200 | 6 | 3.38 ms | 25.84 ms | 25.38 ms |
| nested | 200 | 200 | 4 | 4.08 ms | 19.43 ms | 18.95 ms |
| form | 196 | 132 | 5 | 12.48 ms | 22.00 ms | 20.54 ms |
| table-like | 200 | 996 | 6 | 8.95 ms | 28.88 ms | 28.00 ms |
| chart-like | 200 | 794 | 10 | 21.17 ms | 34.76 ms | 22.14 ms |
| flat | 900 | 900 | 13 | 11.32 ms | 74.55 ms | 72.52 ms |
| nested | 900 | 900 | 6 | 20.25 ms | 67.08 ms | 59.91 ms |
| form | 898 | 600 | 8 | 29.37 ms | 63.83 ms | 57.82 ms |
| table-like | 900 | 4496 | 18 | 27.09 ms | 63.69 ms | 61.23 ms |
| chart-like | 900 | 874 | 12 | 80.72 ms | 114.59 ms | 59.00 ms |
| flat | 2000 | 2000 | 18 | 24.93 ms | 99.40 ms | 95.34 ms |
| nested | 2000 | 2000 | 10 | 38.10 ms | 116.36 ms | 109.27 ms |
| form | 1996 | 1332 | 11 | 55.83 ms | 79.36 ms | 70.12 ms |
| table-like | 2000 | 9996 | 10 | 91.08 ms | 167.19 ms | 106.05 ms |
| chart-like | 2000 | 398 | 19 | 96.88 ms | 134.07 ms | 114.64 ms |

Reading it:

- **At 900 statements the median update is 11-29 ms** for flat, nested, form and table-like
  programs (table-like mounts 4,496 widgets), and p95 is 64-75 ms. Chart-like is the slowest
  (p50 81 ms, p95 115 ms): every chart redraws its Cairo path when its series grows.
- At 200 statements the median is 3-21 ms; at 2,000 it is 25-97 ms. The parse of the whole
  text per render grows with the program (see "Findings"); the frame scheduler runs at most
  one render per frame, but a 100 ms render still delays input by that much at 2,000.
- For comparison, the Qt renderer's README reports about 100 ms per update at 900 nodes; the
  machines differ, so this is context, not a benchmark against it.

## Release candidate re-run (0.1.0)

Same benches, same method, re-run on the release candidate (commit `651913d`, after the merge of
the triage host; `FORCE_XVFB=1 BENCH_OUT=artifacts/benchmarks/rc-0.1.0 ./scripts/bench.sh`,
3 repeats, shared machine, load average about 2.2 at the time). Raw data:
`artifacts/benchmarks/rc-0.1.0/`; regenerate all tables with
`python3 -I scripts/bench-tables.py artifacts/benchmarks/rc-0.1.0`.

| 200 statements | keyed burst p95 apply | rebuild-all burst p95 apply | missed frames at 60 tokens/s (keyed / rebuild-all) | target < 8 ms (keyed, burst) |
| --- | ---: | ---: | ---: | --- |
| flat-200 | 1.27 ms | 4.93 ms | 0 / 877 | met |
| nested-200 | 1.68 ms | 4.46 ms | not run | met |
| table-like-200 | 4.48 ms | 22.47 ms | not run | met |
| form-198 | 11.30 ms | 36.11 ms | 0 / 537 | missed in burst (met at 60 tokens/s: 1.24 ms) |
| chart-like-200 | 11.46 ms | 22.46 ms | not run | missed |

The conclusions of the M4 run hold: keyed apply stays below rebuild-all everywhere, keyed
misses no frames at 60 tokens/s, and form and chart-like still miss the 8 ms target in 64-byte
bursts. Absolute numbers move between runs on this shared machine (the M4 headline was 1.47 vs
8.21 ms and 0 vs 1,207 missed frames on flat-200).
