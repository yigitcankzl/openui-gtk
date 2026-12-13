# Evaluations

Sections 1 to 3 are offline: pinned upstream fixtures, generated reference goldens, seeded
fuzzing, local mock servers and hand-written (authored) replay fixtures. Section 4 is a small
live run against a real model (4 answers), recorded and replayable.

## 1. Offline evidence (all reproducible, all in `artifacts/test-results/`)

| What | How | Result | File |
| --- | --- | --- | --- |
| Language conformance, L1 (parse + evaluate) | the 59 pinned upstream cases, own runner | **59/59** | `conformance-l1.json` |
| Interactions, L2, runtime API | the 12 pinned interaction cases replayed on the runtime | **12/12** | `conformance-l2-runtime-only.json` |
| Interactions, L2, native | the same 12 cases driven through real GTK widgets (clicked, insert-at-cursor), plus a suite-size check and a negative control | **12/12** (14 checks) | `conformance-l2-native.json` |
| Real input | xdotool keyboard and mouse through the X server into a form | 12 passed | `gtk-walkthrough-xdotool.json` |
| Differential vs upstream | 129 programs × batch + 5 split patterns compared with the pinned `@openuidev/lang-core` 1.3.0 | 7,474 states: 7,445 exact, 19 key order only, 10 known (allowlisted), **0 new** | `differential-upstream.json` |
| Library functions | 4,903 programs generated from the upstream TypeScript at the pin | 4,896 pass, 4 known deviations (documented), 3 skipped (lone UTF-16 surrogates) | `functions-goldens.json` |
| Prompt generator | system prompt vs lang-core 1.3.0 `generateSystemPrompt` | 30/30 byte-exact goldens | `cargo test -p openui-gtk --test prompt_golden` |
| Streaming robustness | 141 programs × 72 seeds, 8 split strategies; every intermediate render vs a one-chunk parse of the same prefix, final tree/state vs batch | **10,153 runs, 0 failures**, 93,212 renders checked | `stream-fuzz.json` |
| Live transport | local mock SSE servers: arbitrary chunk splits, `[DONE]`, content-length bodies, HTTP errors (key not echoed), disconnects, provider errors, idle timeout, wrong content type, cancel, connect refused, key never in a recording | 10 passed | `cargo test -p openui-gtk --features live --test transport_live` |
| Workbench live tab | a mock server streams a program into the Live tab; recording saved and replayed | part of `workbench_gtk` (18 passed) | `workbench-gtk.json` |

Commands:

```bash
./scripts/test-all.sh     # everything above except the full fuzz
./scripts/fuzz.sh         # the 10,153-run fuzz
./scripts/diff-upstream.sh   # regenerate the upstream reference (clones the pin; needs network, node, pnpm)
```

## 2. What the replays are

`recordings/*.json` (format `openui-gtk-recording/1`) are **authored fixtures**: hand-written
OpenUI Lang programs cut into chunks with deterministic synthetic timing by
`openui_gtk::transport::author_fixture`. Each file says `"provenance": "authored-fixture"` and
`"model": null`, and the Workbench labels them "Authored fixture · not model output". They
exercise the same `push` path as live streaming, but they are not evidence of how a model
writes OpenUI Lang.

## 3. Running live evaluations (exact steps)

Requirements: an OpenAI-compatible chat completions endpoint with SSE streaming (a hosted API
or a local server such as llama.cpp's or vLLM's OpenAI-compatible mode) and the Workbench
built with its default features (`live` is on in the demo crate).

```bash
export OPENUI_MODEL=<model id>
export OPENAI_BASE_URL=<https://host/v1>        # default https://api.openai.com/v1
export OPENAI_API_KEY=<key>                     # optional for local servers; never logged or recorded
export OPENUI_TIMEOUT_SECS=120                  # whole-reply limit
cargo run --locked -p openui-gtk-demo
```

Procedure per model (a fuller evaluation than section 4):

1. Live tab → paste each prompt of the six authored recordings (their `"prompt"` fields in
   `recordings/*.json`; the system prompt is generated from the pinned spec plus the host's
   tool descriptors; the tab shows its size).
2. Generate; when the stream ends, **Save recording** (stored under
   `$XDG_DATA_HOME/openui-gtk/recordings`, `"provenance": "live"`, the model id, no key).
3. Record per run: the Problems page (parse errors, unknown components, unregistered tools),
   whether the queries returned rows, Metrics (chunk → widget latency p50/p95, created /
   updated / reused), and whether the UI does what the prompt asked (manual).
4. Replays of saved live recordings show "Live recording · <model>" instead of the fixture
   label and can be committed as evidence.

Nothing in the SDK depends on a specific provider; hosts can feed `OpenUiView::push` from any
transport.

## 4. Live model recordings

Four answers from a real model, `qwen3-next-80b-instruct` (an OpenAI-compatible endpoint with
SSE streaming), 2026-12-14. Recorded with `scripts/record-live.sh`, which sources the key from
an env file only. The script runs `crates/openui-gtk-demo/examples/record_live.rs`, which uses
the Workbench Live tab's system prompt (generated from the pinned spec plus the host's 25 tool
descriptors), its streaming client and its recording format. The files are in
`recordings/live/` with the model id and the prompt; the key and the endpoint are not stored.
They replay in the Workbench (**Recordings**, labelled "Live recording · <model>"), and each
one switches the replay to its library.

| Recording | Library | Chunks, bytes, time | Rendered | Diagnostics (as written by the model) |
| --- | --- | --- | --- | --- |
| `live-default-coffee-kpis` | OpenUI default | 579, 1,840 B, 3.4 s | 15 widgets | none |
| `live-default-laptops` | OpenUI default | 453, 1,394 B, 3.1 s | 11 widgets | 1: `Slider` `defaultValue` given as a number, not a list |
| `live-iui-lisbon-trip` | Intelligent UI | 514, 1,521 B, 4.4 s | 15 widgets | 1: chart `format: "currency"` (not in the spec) |
| `live-iui-cooking-signup` | Intelligent UI | 317, 1,172 B, 2.0 s | 6 widgets | 7: five `FormControl` (a default-library component, not in Intelligent UI) and two button prop mix-ups |

Every stream ended normally and every program rendered. Diagnostics are the runtime's
type-mismatch and unknown-component reports: the renderer keeps going with defaults or a
fallback, and the Workbench shows them on its Problems page. All four answers were produced
in one run, and none was retried or edited. One model and four prompts is not a benchmark; it
shows that the live path works end to end with both libraries.

Re-run (prompts in the recording files):

```bash
scripts/record-live.sh path/to/.env openui-default <id> "<prompt>"   # env: OPENUI_LLM_API_BASE, _API_KEY, _MODEL
```

