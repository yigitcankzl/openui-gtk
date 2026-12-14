# Notes

Decisions (what and why) per branch, and steps left for a maintainer. Newest: renderer-v2 (0.2.0).

## Decisions

- **The default library is a second preset, not a fork of the renderer.**
  `Library::openui_default()` loads the vendored `react-ui` 0.20.3 spec. A view on it normalizes
  the evaluated tree before rendering (`widgets/openui_default/mod.rs`). The reconciler, the
  session and the Intelligent UI path are unchanged.
  - Why: the two libraries share most native widgets (Cairo charts, `GtkColumnView`, inputs,
    images, Markdown). Normalizing the props reuses widgets that are already tested instead
    of building near-copies.
- **Data children are folded into their parent**, so they do not become child widgets.
  - Covers `Series`, `Slice`, `Point`, `SelectItem`, `RadioItem`, `ChipItem`, `Col`, `StepsItem`
    and similar.
  - Why: upstream treats them as data. Folding means a streamed series changes the chart's
    props, and the chart updates in place through `update`. A data child written on its own
    renders a one-line summary instead of an error.
- **Synthetic child nodes use keys derived from the parent's key.**
  - Covers Markdown bodies of `Callout`, `TextCallout` and `StepsItem`, and image URLs.
  - Why: identity must survive re-parses, or focus and scroll would reset.
- **Library detection is by exact component set.** `Library::from_json_str` on a spec with
  exactly the default library's 82 names gets the default preset. Any other spec stays generic.
  - Why: a host that loads the vendored JSON itself should get the same rendering, and a
    custom spec that happens to reuse some names must not.
- **Placeholders are opt-in** (`ViewOptions::with_placeholders`, on in the Workbench).
  - Why: they add nodes to intermediate render trees. Hosts and tests that compare those
    trees must not see a change they did not ask for.
  - Vendor patch 0004 handles the runtime part: it turns an unresolved list reference into an
    `OpenUiPending` element. It is active only on the streaming library clone, and `finish()`
    reparses when references are still unresolved, so the final tree has no placeholder.
- **Honest full/partial.** 14 of the 82 components are marked partial (`docs/DEFAULT-LIBRARY.md`).
  Each partial names the prop or behaviour that differs.
  - `Image` and `ImageBlock` are partial for the same by-design reason as in the Intelligent UI
    ledger: web images need a host fetcher.
  - The coverage test reads its full/partial counts from that table, so the two cannot drift.
- **Exports stay Intelligent UI only.** `openui-gtk-run` and exported apps use
  `Library::intelligent_ui()`. While the visible studio is on the default library, the
  Workbench's Export menu is disabled rather than producing a file that renders wrongly.
  - A `library:` header in `.oui` files would remove this limit.
- **`OpenUiView::set_library`** was added so one Studio (inspector, tools, listeners) can switch
  libraries without being rebuilt. It resets the view and drops custom components (documented).
- **Live recordings come from the model in `application/.env`**, used through
  `scripts/record-live.sh`.
  - The script sources the file and maps `OPENUI_LLM_*` to `OPENAI_BASE_URL`,
    `OPENAI_API_KEY` and `OPENUI_MODEL`.
  - It runs `crates/openui-gtk-demo/examples/record_live.rs`, which uses the same system
    prompt, client and recording format as the Live tab.
  - The key and the endpoint are never printed or stored. Recordings keep the model id and
    the prompt.
- **Version stays 0.1.0.** The new tarball has the same file name as the deployed one, but a
  different sha256 (see `STATUS.md`).
  - Why: a version bump touches every manifest and the lockfile for no user-visible gain
    before judging.

- **`submission/` is left as submitted.** Its "no live model" lines describe the entry as it was
  sent. README, EVALS, LIMITATIONS and API now have the live result.
- **Live recordings live in `recordings/live/`**, not in `recordings/`. The export round trip,
  the runner's tool discovery and the authored-fixture checks iterate `recordings/*.json` and
  expect authored programs that call host tools. Model output belongs in its own folder. The
  Workbench lists both folders.
- **The four live answers were kept as the model wrote them.** That includes the Intelligent UI
  answer that uses the default library's `FormControl`. Re-rolling until the diagnostics came
  out clean would make the result less honest.

## renderer-v2 (0.2.0) decisions

- **Placeholders on by default** (`ViewOptions::default()`, the runtime adapter). The earlier
  reason for opt-in (tests comparing intermediate trees) is handled by the tests asking for
  `with_placeholders(false)` where they compare against upstream. `finish()` still reparses, so
  final trees never hold a placeholder.
- **The fork is a crate, renamed by dependency, not by lib name.** The workspace dependency
  `openui-lang = { package = "openui-gtk-lang", ... }` keeps the `openui_lang::` paths, so no
  source file changed its imports; users of the published crate never name it.
  wenod's MIT licence, authorship and README stay in the crate (`LICENSE-openui`,
  `README-upstream.md`).
- **Specs moved into `crates/openui-gtk/specs/`** so `cargo package` includes them;
  `specs/` at the root keeps symlinks, so paths in docs, scripts and `SHA256SUMS` still work.
- **The every-prefix reference is hashed.** Full summaries for ~100k states would be hundreds
  of MB; `upstream-prefixes.json` stores the first 12 hex digits of sha256 of the normalized
  tree and state JSON, run-length encoded. A mismatch names the case, phase and index; rerun
  `scripts/diff-upstream.cjs` on that case for the full text.
- **Two state families per program:** the stream fed one character at a time (every
  intermediate state) and a fresh batch parse of every prefix. Both are counted.
- **Builds ran with debug info off** (`CARGO_PROFILE_DEV_DEBUG=0`) and through the shared
  heavy-job slots, to keep `target/` small on a shared disk.
- **Live model on the demo goes through a gate**, not a key in the slots. The gate tells
  slots from Caddy by Docker DNS addresses, not headers; the visitor IP comes from Caddy
  (`X-Real-IP`) via `/api/claim`. A spoofed claim can only move answers between visitors'
  counters; the global daily cap still bounds the cost. Off unless `GATE_ENABLED=1`.
- **The demo overlay lives in this repo** (`packaging/demo-live/`) because `openui-gtk-demo/`
  is not a git repository.
- **Frame cost measures the update, not the paint.** Xvfb has no vsync; the table reports the
  time from `push` to the reconciled tree (p50/p95) and the GTK apply part separately.

## crates.io (prepared; publish needs the owner's token)

```bash
cargo publish --workspace --dry-run --locked     # passes: packages and verify-builds both
cargo login                                      # owner's crates.io token
cargo publish -p openui-gtk-lang --locked        # first: openui-gtk depends on it
cargo publish -p openui-gtk --locked
```

After that the README's `cargo add openui-gtk` works as written; the git route stays as a
fallback.

## Left for the parent session

- Deploy the new tarball to the demo server (see `STATUS.md`, "judge-fixes" for the path and
  sha256), following `openui-gtk-demo/README.md` ("New package version"). Nothing here touched
  the server.
