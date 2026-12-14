#!/usr/bin/env bash
# Builds dist/openui-gtk-<v>-x86_64.AppImage: the Workbench with GTK 4, libadwaita and their
# data bundled, made with linuxdeploy and its GTK plugin from the packaged release binary.
#
#   ./scripts/package.sh && ./scripts/appimage.sh
#   LINUXDEPLOY_DIR=~/.local/tools/linuxdeploy ./scripts/appimage.sh
#
# Tools (user-local, no sudo): linuxdeploy-x86_64.AppImage (continuous) and
# linuxdeploy-plugin-gtk.sh from https://github.com/linuxdeploy in $LINUXDEPLOY_DIR. They run
# with --appimage-extract-and-run, so FUSE is not needed. The AppImage carries the libraries of
# the build machine (Ubuntu 24.04: GTK 4.14, libadwaita 1.5) and needs glibc >= 2.39 on the
# target. Afterwards dist/SHA256SUMS is rewritten to include it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cd "$root"
# shellcheck source=/dev/null
source "$here/env.sh"
tools="${LINUXDEPLOY_DIR:-$HOME/.local/tools/linuxdeploy}"
[ -x "$tools/linuxdeploy-x86_64.AppImage" ] && [ -x "$tools/linuxdeploy-plugin-gtk.sh" ] \
  || { echo "linuxdeploy and its gtk plugin are not in $tools (see the header)" >&2; exit 1; }
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
name="openui-gtk-$version"
dist="$root/dist"
pkg="$dist/$name-linux-x86_64"
[ -x "$pkg/bin/openui-gtk-demo" ] || { echo "run ./scripts/package.sh first ($pkg)" >&2; exit 1; }

work="$(mktemp -d /tmp/openui-appimage.XXXXXX)"
trap 'rm -rf "$work"' EXIT
appdir="$work/AppDir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/openui-gtk" "$appdir/apprun-hooks"
install -m 755 "$pkg/bin/openui-gtk-demo" "$appdir/usr/bin/openui-gtk-demo"
cp -r "$pkg/share/openui-gtk/recordings" "$appdir/usr/share/openui-gtk/recordings"
mkdir -p "$appdir/usr/share/doc/openui-gtk"
cp LICENSE THIRD_PARTY_NOTICES "$appdir/usr/share/doc/openui-gtk/"
install -m 644 packaging/appimage/AppRun.sh "$appdir/apprun-hooks/openui-recordings.sh"

# With the user-level -dev extraction (scripts/env.sh), pkg-config reports its prefix, which has
# headers but not the runtime module and data folders the plugin copies. Give the plugin the
# same .pc files with the system prefix the runtime packages are installed under.
gtkdev="$HOME/.local/gtkdev/usr"
if [ -d "$gtkdev" ] && case ":${PKG_CONFIG_PATH:-}:" in *"$gtkdev"*) true;; *) false;; esac; then
  mkdir -p "$work/pkgconfig"
  for pc in "$gtkdev"/lib/x86_64-linux-gnu/pkgconfig/*.pc "$gtkdev"/share/pkgconfig/*.pc; do
    [ -f "$pc" ] && sed "s#$gtkdev#/usr#g" "$pc" >"$work/pkgconfig/$(basename "$pc")"
  done
  export PKG_CONFIG_PATH="$work/pkgconfig:$PKG_CONFIG_PATH"
fi

# The GTK plugin is found on PATH as linuxdeploy-plugin-gtk; it bundles GTK 4 (DEPLOY_GTK_VERSION),
# its modules, schemas and the Adwaita icon theme, and adds its own AppRun hook.
mkdir -p "$work/bin"
ln -s "$tools/linuxdeploy-plugin-gtk.sh" "$work/bin/linuxdeploy-plugin-gtk"
export PATH="$work/bin:$PATH" DEPLOY_GTK_VERSION=4 APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1
export ARCH=x86_64 LINUXDEPLOY_OUTPUT_VERSION="$version"
out="$dist/$name-x86_64.AppImage"
rm -f "$out"
(
  cd "$work"
  nice -n 10 "$tools/linuxdeploy-x86_64.AppImage" --appimage-extract-and-run \
    --appdir "$appdir" \
    --executable "$appdir/usr/bin/openui-gtk-demo" \
    --desktop-file "$root/packaging/appimage/dev.openui.gtk.Workbench.desktop" \
    --icon-file "$root/packaging/appimage/dev.openui.gtk.Workbench.svg" \
    --plugin gtk \
    --output appimage
  mv "$work"/*.AppImage "$out"
)
chmod 755 "$out"
echo "==> $out ($(du -h "$out" | cut -f1))"
( cd "$dist" && sha256sum "$name-src.tar.gz" "$name-linux-x86_64.tar.gz" "$name-x86_64.AppImage" INSTALL.md BUILD-INFO.json \
    $(find "$name-linux-x86_64" -type f | sort) >SHA256SUMS )
( cd "$dist" && sha256sum -c --quiet SHA256SUMS ) && echo "==> SHA256SUMS verified"
