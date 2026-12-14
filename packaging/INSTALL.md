# Installing openui-gtk 0.2.0 (Linux x86_64)

Two ways: the prebuilt binary package or the source tarball. Both are local files from
`./scripts/package.sh`; checksums are in `SHA256SUMS` (`sha256sum -c SHA256SUMS`).

## Tested platform

| | Version |
| --- | --- |
| OS | Ubuntu 24.04 (x86_64), X11 and headless Xvfb |
| GTK | 4.14.5 (minimum 4.14: the build enables `gtk4` feature `v4_14`) |
| libadwaita | 1.5.0 (minimum 1.5: feature `v1_5`; only the Workbench and the `adwaita` feature need it) |
| Rust | 1.100.1 (declared MSRV 1.92, set by gtk4-rs 0.11; 1.92 itself was not tried) |

Wayland sessions, other distributions, Windows and macOS were not tested.

## AppImage (the Workbench, one file)

`openui-gtk-0.2.0-x86_64.AppImage` bundles GTK 4.14, libadwaita 1.5 and their data (built with
linuxdeploy and its GTK plugin on Ubuntu 24.04). It needs glibc 2.39 or newer and nothing else:

```bash
chmod +x openui-gtk-0.2.0-x86_64.AppImage
./openui-gtk-0.2.0-x86_64.AppImage                  # needs FUSE 2 (libfuse2), or:
./openui-gtk-0.2.0-x86_64.AppImage --appimage-extract-and-run
```

Gallery, Recordings and the live recordings work offline. Live mode reads the same
`OPENUI_MODEL`, `OPENAI_BASE_URL` and `OPENAI_API_KEY` as the package.

## Prebuilt binaries

Runtime libraries (Ubuntu 24.04 package names), the exact `NEEDED` list is in `BUILD-INFO.json`:

```bash
sudo apt install libgtk-4-1 libadwaita-1-0 libssl3t64
```

(`libgtk-4-1` pulls in GLib, Pango, Cairo, gdk-pixbuf and graphene. SQLite is compiled into
the binaries.)

```bash
tar xzf openui-gtk-0.2.0-linux-x86_64.tar.gz
cd openui-gtk-0.2.0-linux-x86_64
./openui-gtk-workbench          # the Workbench: Gallery / Live / Recordings, works offline
./bin/hello                     # the 34-line minimum host
./bin/inventory                 # standalone SQLite inventory host
./bin/system                    # read-only /proc system inspector
./bin/custom-component          # host-defined components and a host callback
./bin/triage                    # SQLite issue tracker host (destructive close needs confirmation)
./bin/sales                     # sales dashboard and incident board (Acknowledge writes SQLite)
./bin/openui-gtk-run share/openui-gtk/examples/inventory-restock.oui   # an exported program in its own window
./bin/inventory-mcp --help                                            # the inventory database as an MCP server
```

`openui-gtk-run FILE.oui` opens any program saved with the Workbench's **Export → Save
program (.oui)…**; `--export-app DIR` turns it into a Cargo project, `--desktop` adds a launcher
to `~/.local/share/applications` (only when asked). Generated projects depend on openui-gtk by
path (`$OPENUI_GTK_SDK_PATH`, else the checkout the binary was built from); see
docs/QUICKSTART.md, "Export and use".

**Real data through MCP.** `bin/inventory-mcp` is the inventory demo database as a stdio MCP
server; the runner serves the screen's tools from it (from the unpacked package folder):

```bash
./bin/openui-gtk-run share/openui-gtk/examples/inventory-restock.oui \
    --mcp "./bin/inventory-mcp --db /tmp/openui-inventory-mcp.sqlite"
./bin/openui-gtk-run share/openui-gtk/examples/inventory-editor.oui \
    --mcp "./bin/inventory-mcp --db /tmp/openui-inventory-mcp.sqlite"   # Discontinue asks first
./bin/openui-gtk-run share/openui-gtk/examples/ops-board.oui \
    --mcp "./bin/sales-mcp --db /tmp/openui-sales-mcp.sqlite"           # Acknowledge writes
```

The database file is created and seeded on first use. Any other stdio MCP server works the
same way (`--mcp` repeats; `--mcp-allow a,b`, `--mcp-env KEY`, `--mcp-timeout SECS`; see
docs/QUICKSTART.md, "Export and use").

The inventory, triage and sales demos write synthetic databases to
`$XDG_DATA_HOME/openui-gtk/inventory-demo.sqlite`, `triage-demo.sqlite` and `sales-demo.sqlite` (`--db FILE` for
another file). Live mode in
the Workbench stays off unless `OPENUI_MODEL`, `OPENAI_BASE_URL` and `OPENAI_API_KEY` are set
(any OpenAI-compatible endpoint; see docs/EVALS.md).

## From source

Build dependencies (Ubuntu 24.04):

```bash
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libssl-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # or any Rust >= 1.92
```

```bash
tar xzf openui-gtk-0.2.0-src.tar.gz && cd openui-gtk-0.2.0
./scripts/check-env.sh
cargo run --locked -p openui-gtk-demo
```

Optional, for the test suites and captures: `xvfb xauth dbus xdotool x11-xserver-utils ffmpeg python3
at-spi2-core gir1.2-atspi-2.0 python3-gi`
(`./scripts/test-all.sh`). No root? `scripts/check-env.sh` describes a user-level extraction of
the -dev packages that `scripts/env.sh` picks up.

## Flatpak

`packaging/flatpak/dev.openui.gtk.Workbench.yml` is a local manifest (GNOME 49 runtime). It was
**not built**: this machine has no flatpak-builder, and the build downloads the runtime, the
Rust SDK extension and the crates (network). See docs/RELEASING.md.
