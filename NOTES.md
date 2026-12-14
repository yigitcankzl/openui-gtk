# Notes: judge-fixes

Decisions made on the `judge-fixes` branch (what and why), and steps left for a maintainer.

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

## crates.io (not published; steps for later)

The crate is installable today as a git dependency
(`cargo add --git https://github.com/yigitcankzl/openui-gtk openui-gtk`). To publish:

1. `crates/openui-gtk-lang` is a path dependency. Publish it first under a free name (for example
   `openui-lang-gtk-vendored`, MIT, with `PATCHES.md`). Then give `crates/openui-gtk/Cargo.toml`
   a version for it:
   `openui-lang = { package = "openui-lang-gtk-vendored", version = "0.1.1", path = "../../crates/openui-gtk-lang" }`.
2. `specs/` is included with `include_str!("../../../specs/...")`, which is outside the crate
   directory, so `cargo package` would leave it out. Copy `specs/intelligent-ui` and
   `specs/openui-default` into `crates/openui-gtk/specs/` (and point the include paths there),
   or add a `build.rs` that copies them.
3. Check `cargo package -p openui-gtk --list`: the specs, `LICENSE` and the Lucide table must
   be listed. `cargo publish -p openui-gtk --dry-run` must pass.
4. `cargo login` with a crates.io token (owner's account), then `cargo publish -p
   openui-lang-gtk-vendored` and `cargo publish -p openui-gtk`.
5. Update the README install line to `cargo add openui-gtk`.

## Left for the parent session

- Deploy the new tarball to the demo server (see `STATUS.md`, "judge-fixes" for the path and
  sha256), following `openui-gtk-demo/README.md` ("New package version"). Nothing here touched
  the server.
