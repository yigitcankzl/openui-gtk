#!/usr/bin/env bash
# Builds the local release package in dist/ (nothing is published or uploaded).
#
#   ./scripts/package.sh                 # source tarball + Linux x86_64 binaries + SHA256SUMS
#   FORCE_BUILD=1 ./scripts/package.sh   # rebuild the binaries even if the code is unchanged
#
# Output (dist/ is not committed):
#   openui-gtk-<v>-src.tar.gz             git archive of HEAD (the exact committed sources)
#   openui-gtk-<v>-linux-x86_64.tar.gz    release binaries: Workbench, the openui-gtk-run runner,
#                                          the six example hosts, the inventory-mcp and sales-mcp
#                                          demo MCP servers, the authored recordings, sample .oui programs,
#                                          launchers, licenses, INSTALL.md
#   openui-gtk-<v>-linux-x86_64/          the same tree, unpacked
#   INSTALL.md, SHA256SUMS, BUILD-INFO.json
#
# The binaries are rebuilt only when Rust sources, manifests or the lockfile changed since the
# commit recorded in dist/BUILD-INFO.json; target/release is deleted after a build (disk).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cd "$root"
# shellcheck source=/dev/null
source "$here/env.sh"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
name="openui-gtk-$version"
arch="$(uname -m)"
[ "$arch" = x86_64 ] || { echo "only x86_64 is packaged (this is $arch)" >&2; exit 1; }
dist="$root/dist"
pkg="$dist/$name-linux-x86_64"
head="$(git rev-parse HEAD)"
code_paths=(Cargo.toml Cargo.lock rust-toolchain.toml crates examples vendor benches specs recordings)
mkdir -p "$dist"

if [ -n "$(git status --porcelain -- "${code_paths[@]}")" ]; then
  echo "uncommitted changes under ${code_paths[*]}: commit first (the package must match a commit)" >&2
  exit 1
fi

# 1. Source tarball: exactly the committed tree.
rm -f "$dist/$name-src.tar.gz"
git archive --format=tar.gz --prefix="$name/" -o "$dist/$name-src.tar.gz" HEAD
echo "==> $dist/$name-src.tar.gz ($(git rev-parse --short HEAD))"

# 2. Release binaries (reused when no code changed since the recorded build commit).
built_from=""
if [ -f "$dist/BUILD-INFO.json" ]; then
  built_from="$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["commit"])' "$dist/BUILD-INFO.json")"
fi
bins=(openui-gtk-demo openui-gtk-run hello inventory inventory-mcp system custom-component triage sales sales-mcp)
reuse=""
if [ -z "${FORCE_BUILD:-}" ] && [ -n "$built_from" ] && [ -x "$pkg/bin/openui-gtk-demo" ] && [ -x "$pkg/bin/sales-mcp" ] \
  && git cat-file -e "$built_from^{commit}" 2>/dev/null \
  && git diff --quiet "$built_from" HEAD -- "${code_paths[@]}"; then
  reuse=1
  echo "==> binaries from $built_from reused: no code change since (${code_paths[*]})"
fi
if [ -z "$reuse" ]; then
  echo "==> cargo build --release (jobs $CARGO_BUILD_JOBS)"
  start=$(date +%s)
  nice -n 10 cargo build --release --locked -p openui-gtk-demo -p openui-gtk-run -p hello -p inventory -p system -p custom-component -p triage -p sales --bins
  build_s=$(( $(date +%s) - start ))
  rm -rf "$pkg"
  mkdir -p "$pkg/bin" "$pkg/share/openui-gtk"
  for b in "${bins[@]}"; do
    install -m 755 "target/release/$b" "$pkg/bin/$b"
    strip "$pkg/bin/$b" 2>/dev/null || true
  done
  rustc_v="$(rustc --version)"
  gtk_v="$(pkg-config --modversion gtk4)"; adw_v="$(pkg-config --modversion libadwaita-1)"
  needed="$(for b in "${bins[@]}"; do objdump -p "$pkg/bin/$b" | awk '/NEEDED/ {print $2}'; done | sort -u | tr '\n' ' ')"
  python3 -I - "$dist/BUILD-INFO.json" "$head" "$rustc_v" "$gtk_v" "$adw_v" "$build_s" "$needed" <<'PY'
import json, sys, datetime
out, commit, rustc, gtk, adw, secs, needed = sys.argv[1:]
json.dump({
    "commit": commit,
    "built_at": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
    "profile": "release (stripped)",
    "target": "x86_64-unknown-linux-gnu",
    "rustc": rustc,
    "built_against": {"gtk4": gtk, "libadwaita-1": adw},
    "build_seconds": int(secs),
    "binaries": ["openui-gtk-demo", "openui-gtk-run", "hello", "inventory", "inventory-mcp", "system", "custom-component", "triage", "sales", "sales-mcp"],
    "dynamic_libraries_needed": needed.split(),
}, open(out, "w"), indent=2)
open(out, "a").write("\n")
PY
  # Disk: the release target is large and only needed for this copy.
  cargo clean --release
fi

# 3. Package tree: data, launchers, licenses, install notes (refreshed every run).
rm -rf "$pkg/share/openui-gtk/recordings"
mkdir -p "$pkg/share/openui-gtk"
cp -r recordings "$pkg/share/openui-gtk/recordings"
# Sample program files for the runner: the restock board's, the item editor's and the stock
# dashboard's final programs (try them with --mcp and bin/inventory-mcp), and the sales dashboard
# and incident board (--mcp and bin/sales-mcp), plain OpenUI Lang; see INSTALL.md.
rm -rf "$pkg/share/openui-gtk/examples"
mkdir -p "$pkg/share/openui-gtk/examples"
for id in inventory-restock inventory-editor inventory-dashboard sales-dashboard ops-board; do
  python3 -I - "recordings/$id.json" "$pkg/share/openui-gtk/examples/$id.oui" <<'PY'
import json, sys
rec = json.load(open(sys.argv[1], encoding="utf-8"))
body = "".join(c["text"] for c in rec["chunks"])
head = ["# openui-gtk program v1", "# title: " + rec["title"], "# generated-by: scripts/package.sh",
        "# source: recording %s (authored fixture, not model output)" % rec["id"]]
open(sys.argv[2], "w", encoding="utf-8").write("\n".join(head) + "\n\n" + body)
PY
done
cp LICENSE THIRD_PARTY_NOTICES "$pkg/"
cat >"$pkg/openui-gtk-workbench" <<'EOF'
#!/bin/sh
# Starts the OpenUI GTK Workbench with the packaged authored recordings.
here="$(cd "$(dirname "$0")" && pwd)"
OPENUI_RECORDINGS_DIR="${OPENUI_RECORDINGS_DIR:-$here/share/openui-gtk/recordings}" exec "$here/bin/openui-gtk-demo" "$@"
EOF
chmod 755 "$pkg/openui-gtk-workbench"
cp "$root/packaging/INSTALL.md" "$pkg/INSTALL.md"
cp "$root/packaging/INSTALL.md" "$dist/INSTALL.md"
rm -f "$dist/$name-linux-x86_64.tar.gz"
tar -C "$dist" --sort=name --owner=0 --group=0 --numeric-owner -czf "$dist/$name-linux-x86_64.tar.gz" "$name-linux-x86_64"

# 4. Checksums.
( cd "$dist" && sha256sum "$name-src.tar.gz" "$name-linux-x86_64.tar.gz" INSTALL.md BUILD-INFO.json \
    $(cd "$dist" && find "$name-linux-x86_64" -type f | sort) >SHA256SUMS )
( cd "$dist" && sha256sum -c --quiet SHA256SUMS ) && echo "==> SHA256SUMS verified"
ls -la "$dist"
