# openui-gtk 0.2.0 (release notes)

Prepared locally; not tagged, published or uploaded. Commands: [RELEASING.md](../RELEASING.md).

## Highlights

- **Placeholders on by default.** `ViewOptions::default()` draws a sized shimmer placeholder
  for every statement a list names before it arrives and replaces it in place.
  `with_placeholders(false)` restores the old behaviour.
- **Ready for crates.io.** The patched parser is now our own crate, `openui-gtk-lang` 0.2.0, a
  fork of wenod's MIT `openui-lang` 0.1.1 with its licence, README and patch list inside.
  `cargo publish --workspace --dry-run` packages and verify-builds both crates in order.
  Install line: `cargo add openui-gtk` (git route kept until the crates are published).
- **AppImage.** `openui-gtk-0.2.0-x86_64.AppImage`: the Workbench with GTK 4.14 and
  libadwaita 1.5 bundled (linuxdeploy + its GTK plugin), next to the binary tarball.
- **Every-prefix differential.** The Rust runtime is compared with upstream lang-core at every
  character of every fixture, gallery example, streaming fixture and recording (both libraries),
  streamed one character at a time and as a fresh parse of each prefix.
- **Frame cost at 200 / 900 / 2,000 statements**, AT-SPI names and roles over the default
  library, and real X11 typing that survives a one-character stream (`gtk_proof`).
- **Live model on the hosted demo (off by default)**: a gate with per-visitor, daily and size
  limits; the Workbench shows what is left and offers the recorded answers at the limit
  (`packaging/demo-live/`).
- **CI:** a macOS job (Homebrew GTK 4 and libadwaita) for the headless suites, written but not
  run yet; Windows is not supported.

The numbers of this release are in the README's first screen and in `artifacts/`; each one
names the script or test that produces it.

## Files (dist/)

| File | What |
| --- | --- |
| `openui-gtk-0.2.0-x86_64.AppImage` | Workbench, self-contained (glibc >= 2.39) |
| `openui-gtk-0.2.0-linux-x86_64.tar.gz` | Workbench, runner, example hosts, MCP demo servers (needs the GTK 4 / libadwaita runtime packages) |
| `openui-gtk-0.2.0-src.tar.gz` | `git archive` of the release commit |
| `SHA256SUMS`, `INSTALL.md`, `BUILD-INFO.json` | checksums, install notes, build facts |

## Platforms

| | Status |
| --- | --- |
| Linux x86_64 (Ubuntu 24.04, X11 / Xvfb) | tested: every suite |
| macOS 14 (Homebrew GTK 4) | CI job written, **untested until pushed** |
| Windows | not supported (GTK 4 through MSYS2 might build; never tried) |

## Upgrading from 0.1.0

- Placeholders now appear by default while streaming. Hosts that need upstream's behaviour
  (references dropped until they arrive) pass `ViewOptions::default().with_placeholders(false)`.
- No other API change.
