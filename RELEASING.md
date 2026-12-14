# Releasing

How a release of openui-gtk is cut. 0.1.0 was prepared locally only: no tag was pushed, no
GitHub release was created and nothing was published.

## 1. Verify

```bash
git status --short                       # clean tree
git diff --check $(git rev-list --max-parents=0 HEAD) HEAD
./scripts/secret-scan.sh --history
python3 -I scripts/license-audit.py      # writes artifacts/licenses.json
./scripts/test-all.sh                    # exit 0 required
./scripts/fuzz.sh                        # 0 failures required
./scripts/bench.sh                       # optional; compare with docs/BENCH.md on the same machine
xvfb-run -a ./scripts/clean-host-smoke.sh
```

## 2. Package

```bash
./scripts/package.sh                     # dist/: src + linux-x86_64 tarballs, INSTALL.md, BUILD-INFO.json, SHA256SUMS
(cd dist && sha256sum -c SHA256SUMS)
```

The binary tarball is rebuilt only when Rust sources, manifests or the lockfile changed since
the commit in `dist/BUILD-INFO.json` (`FORCE_BUILD=1` to rebuild anyway); `target/release` is
deleted after a build.

Smoke-test the unpacked binaries on a machine with only the runtime packages
(`libgtk-4-1 libadwaita-1-0 libssl3t64`): `./openui-gtk-workbench`, `./bin/hello`.

AppImage of the Workbench (user-local linuxdeploy + GTK plugin in `~/.local/tools/linuxdeploy`,
see the script header), then its clean-environment start under Xvfb:

```bash
./scripts/appimage.sh          # dist/openui-gtk-<v>-x86_64.AppImage, SHA256SUMS rewritten
./scripts/appimage-smoke.sh    # screenshot run exits 0, plain start stays up
```

## 3. Evidence and media

```bash
./scripts/capture-demo.sh                # artifacts/demo/: video, README GIF, review frames
python3 -I scripts/evidence-manifest.py  # artifacts/evidence-manifest.json
```

Every number in README.md and submission/ must match the manifest's `headline` block. Videos
over 20 MB stay out of git (upload them; link from the README).

## 4. Publish (needs the maintainer's accounts)

1. Update `CHANGELOG.md` (date, version) and the workspace `version` in `Cargo.toml`.
2. `git tag -a v0.2.0 -m "openui-gtk 0.2.0"`; push the branch and the tag.
3. Create a GitHub release from the tag; attach the tarballs, the AppImage, `INSTALL.md` and
   `SHA256SUMS` from `dist/`, with `docs/RELEASE-0.2.0.md` as the notes.
4. crates.io (0.2.0 on): two crates, in this order. The parser crate first, because
   `openui-gtk` depends on it by version:
   ```bash
   source scripts/env.sh
   cargo publish --workspace --dry-run --locked     # packages and verify-builds both, in order
   cargo login                                      # the maintainer's crates.io token
   cargo publish -p openui-gtk-lang --locked
   cargo publish -p openui-gtk --locked             # after the index shows openui-gtk-lang 0.2.0
   ```
   Then switch the README's install line to `cargo add openui-gtk` only (drop the git route).
5. Flatpak: `packaging/flatpak/dev.openui.gtk.Workbench.yml` builds locally with network access
   (untested). A Flathub submission needs vendored crate sources (flatpak-cargo-generator),
   a desktop file, AppStream metainfo and icons.
