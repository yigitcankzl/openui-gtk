# Limitations

Known limits of openui-gtk as of 0.2.0 (prepared, not published), in one place. Security limits are in SECURITY.md,
accessibility gaps in ACCESSIBILITY.md; this page lists them briefly and adds the rest.

## Platform

- GTK 4.14 / libadwaita 1.5 are the newest feature levels used (Ubuntu 24.04). Newer GTK
  features (accessible column headers, `GtkAccessibleText`) are not used.
- Tested on Linux/X11 (Xvfb) with the Cairo renderer. Wayland and the GL/Vulkan renderers
  were not tested.
- macOS: a CI job (macOS 14, Homebrew `gtk4` + `libadwaita`) builds and runs the headless
  suites, but it has **not run yet** (no push). Nothing was tried on a Mac.
- Windows: **not supported**. GTK 4 through MSYS2 might build; it was never tried.
- Hosts should put the view in a `gtk::ScrolledWindow`. A view taller than 32767 px in a plain
  X11 window makes the X server fail (`BadAlloc`); the security suite hit this with 7600
  widgets.

## Packaging

- Both crates (`openui-gtk-lang` 0.2.0, then `openui-gtk` 0.2.0) pass
  `cargo publish --workspace --dry-run --locked` (package and verify build) but are **not
  published**: that needs the owner's crates.io token. Until then the git dependency is the
  install route.
- `openui-gtk-lang` is a fork of `openui-lang` 0.1.1 with four patches
  (`crates/openui-gtk-lang/PATCHES.md`); it follows upstream by hand.
- The AppImage bundles GTK 4.14 / libadwaita 1.5 from Ubuntu 24.04 and needs glibc 2.39 or
  newer. It was started on this machine under Xvfb with a clean environment only
  (`scripts/appimage-smoke.sh`), not on another distribution. It runs GTK on X11 (XWayland
  on a Wayland desktop), as the linuxdeploy GTK plugin sets.

## CI

- `.github/workflows/ci.yml` has **not run remotely** for 0.2.0 (nothing pushed yet). Its
  commands were run locally (STATUS.md has the results), except `cargo-deny` (not installed)
  and the MSRV 1.92 toolchain. The release build ran locally in 0.1.0 through
  `scripts/package.sh`.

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

## Evaluation and demo (0.1.0)

- The live run is small: 4 answers from one real model (`qwen3-next-80b-instruct`), 2 per
  library, in `recordings/live/` (EVALS.md section 4). The SSE transport's edge cases are
  tested against local mock servers. A multi-model evaluation (T6.9) is still to do.
- Every replay, the README GIF and the demo video show **authored fixtures** (hand-written
  programs with synthetic timing), labelled "not model output". They show how the renderer
  streams, not how well a model writes OpenUI Lang.
- The demo video was recorded on Xvfb with the Cairo renderer; a desktop compositor, GL and
  real vsync were not used.

## Coverage gaps (M8)

- `Math` is a native TeX layout, not KaTeX: 754 of KaTeX's 925 commands are typeset; the rest
  (size switches, `\colorbox`, `\llap`/`\rlap`, harpoon and hook extensible arrows, some wide
  accents, macro definitions) are drawn as red source and named. Glyphs come from the system
  serif font.
- `Image` loads web URLs only through a host fetcher (a security choice; upstream loads them
  directly). `YouTube` and `HtmlView` are not rendered (they need a web view).
- `@Slice`, `@Pad`, `@Split` cannot return a lone UTF-16 surrogate (3 goldens skipped).
- Far-future dates (after about year 3000) in the system time zone: GLib stops applying DST
  there while JavaScript's ICU does not, so local times may differ by an hour.
- Only the Intelligent UI library (52 components) is targeted; the larger default OpenUI
  library is not.

## Release (0.1.0)

- Packaged for Linux x86_64 only, built and run on Ubuntu 24.04. The binary tarball links the
  system GTK 4.14 / libadwaita 1.5; older systems cannot run it.
- The Flatpak manifest (`packaging/flatpak/`) was not built (no flatpak-builder; the build
  needs network).
- The repository has no remote yet: no tag, no GitHub release, no CI run.
