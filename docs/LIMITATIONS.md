# Limitations

Known limits of openui-gtk as of M5, in one place. Security limits are in SECURITY.md,
accessibility gaps in ACCESSIBILITY.md; this page lists them briefly and adds the rest.

## Platform

- GTK 4.14 / libadwaita 1.5 are the newest feature levels used (Ubuntu 24.04). Newer GTK
  features (accessible column headers, `GtkAccessibleText`) are not used.
- Tested on Linux/X11 (Xvfb) with the Cairo renderer. Wayland, the GL/Vulkan renderers,
  Windows and macOS were not tested.
- Hosts should put the view in a `gtk::ScrolledWindow`. A view taller than 32767 px in a plain
  X11 window makes the X server fail (`BadAlloc`); the security suite hit this with 7600
  widgets.

## Packaging

- `cargo package -p openui-gtk --list` lists 64 files. Publishing to crates.io is **blocked**:
  - `openui-lang` is vendored and patched (`vendor/openui-lang/PATCHES.md`); the packaged
    manifest points at `openui-lang = "0.1.1"` on crates.io, which lacks the patches, so the
    package verify build fails (`set_functions`, `set_max_steps`, `runtime::Functions` not
    found). The patches would have to be upstreamed or the fork published under another name.
  - The pinned Intelligent UI LibrarySpec is included from `specs/` outside the crate
    directory, so the packaged crate cannot find it. It would need to move into the crate.
- The clean-host check (`scripts/clean-host-smoke.sh`) therefore uses a path dependency.

## CI

- `.github/workflows/ci.yml` has **not run remotely**: the repository has no remote. Its
  commands were run locally (STATUS.md has the results), except the release build and
  `cargo-deny`, which were not run locally (release builds are avoided on this shared machine;
  cargo-deny is not installed).

## Accessibility

- A real Orca session was not run (blocked: headless, no sound); a manual checklist is in
  ACCESSIBILITY.md.
- Table column headers are not exposed as column headers by GTK 4.14.
- `set_theme(Dark)` without the GTK dark preference leaves stock controls light.

## Security

- The fuzz pass is seeded and bounded, not coverage-guided.
- cargo-deny/advisories were not checked locally.
- Redaction is pattern-based plus host-registered values; a secret with an unknown shape that
  the host did not register is not masked.

## Development

- Two checkouts sharing one `CARGO_TARGET_DIR` produce the same artifact names for path crates,
  so the last build wins: a test binary can end up linked against the other checkout's library
  (and its compile-time paths). `OPENUI_REPO_ROOT` makes the test helpers write results into the
  right checkout; when switching checkouts, touch the sources or run `cargo clean -p openui-gtk
  -p openui-gtk-tests`.
