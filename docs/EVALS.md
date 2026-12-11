# Evaluations

**No live model call was made for this release.** There was no authorization or budget for
model API calls, so every result below is offline: pinned upstream fixtures, generated
reference goldens, seeded fuzzing, local mock servers and hand-written (authored) replay
fixtures. The live path exists and is tested against mock servers; section 3 gives the exact
commands to evaluate it against real models.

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

## 3. Running live evaluations (not done; exact steps)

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

Procedure per model (T6.9, pending):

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
