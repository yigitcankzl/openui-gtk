#!/usr/bin/env bash
# Checks the developer environment for openui-gtk and records it.
#
#   ./scripts/check-env.sh            print a report; exit 1 if a required tool is missing
#   ./scripts/check-env.sh --record   also write artifacts/environment.json
#
# Required: rustc/cargo (stable, >= MSRV 1.92), pkg-config, GTK >= 4.14 development files.
# Optional: libadwaita >= 1.5 (the `adwaita` feature and the demo), Xvfb + xvfb-run (headless
# GTK tests), dbus-run-session, xdotool and xmodmap (real X11 key events in tests),
# ffmpeg (captures).
#
# No root access? The GTK/libadwaita -dev packages can be extracted at user level:
#   mkdir -p ~/.local/gtkdev && cd /tmp && apt-get download libgtk-4-dev libadwaita-1-dev <deps...>
#   for d in *.deb; do dpkg-deb -x "$d" ~/.local/gtkdev; done
#   # then fix `prefix=` in ~/.local/gtkdev/usr/lib/x86_64-linux-gnu/pkgconfig/*.pc
# scripts/env.sh puts ~/.cargo/bin on PATH and points PKG_CONFIG_PATH at ~/.local/gtkdev only
# when the system has no gtk4.pc. Runtime libraries always come from the system packages.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
# shellcheck source=/dev/null
source "$here/env.sh"

record=0
[ "${1:-}" = "--record" ] && record=1
missing=0

ver() { "$@" 2>/dev/null | head -n1; }
req() { # name, value
  if [ -z "$2" ]; then echo "MISSING  $1"; missing=1; else echo "ok       $1: $2"; fi
}
opt() {
  if [ -z "$2" ]; then echo "absent   $1 (optional)"; else echo "ok       $1: $2"; fi
}

rustc_v="$(ver rustc --version)"
cargo_v="$(ver cargo --version)"
pkgconf_v="$(ver pkg-config --version)"
gtk_v="$(pkg-config --modversion gtk4 2>/dev/null || true)"
adw_v="$(pkg-config --modversion libadwaita-1 2>/dev/null || true)"
rsvg_v="$(pkg-config --modversion librsvg-2.0 2>/dev/null || true)"
gtk_pc="$(pkg-config --variable=pcfiledir gtk4 2>/dev/null || true)"
gtk_pc="${gtk_pc/#$HOME/\~}"
xvfb_v="$(command -v Xvfb >/dev/null && command -v xvfb-run >/dev/null && echo "$(command -v xvfb-run)" || true)"
dbus_v="$(command -v dbus-run-session || true)"
xdotool_v="$(ver xdotool version)"
xmodmap_v="$(ver xmodmap -version)"
ffmpeg_v="$(ver ffmpeg -version | cut -d' ' -f1-3)"
mem_total="$(awk '/MemTotal/ {printf "%.1f GiB", $2/1048576}' /proc/meminfo)"
mem_avail="$(awk '/MemAvailable/ {printf "%.1f GiB", $2/1048576}' /proc/meminfo)"
disk_free="$(df -h "$root" | awk 'NR==2 {print $4 " free of " $2}')"
cpus="$(nproc)"
os="$(. /etc/os-release 2>/dev/null && echo "$PRETTY_NAME")"

req "rustc" "$rustc_v"
req "cargo" "$cargo_v"
req "pkg-config" "$pkgconf_v"
req "gtk4 (pkg-config)" "${gtk_v:+$gtk_v ($gtk_pc)}"
opt "libadwaita-1 (pkg-config)" "$adw_v"
opt "librsvg-2.0 (pkg-config)" "$rsvg_v"
opt "Xvfb + xvfb-run" "$xvfb_v"
opt "dbus-run-session" "$dbus_v"
opt "xdotool" "$xdotool_v"
opt "xmodmap" "$xmodmap_v"
opt "ffmpeg" "$ffmpeg_v"
echo "info     OS: $os, CPUs: $cpus, RAM: $mem_total (available $mem_avail), disk: $disk_free"
if [ -n "$gtk_v" ] && [ "$(printf '%s\n4.14\n' "$gtk_v" | sort -V | head -n1)" != "4.14" ]; then
  echo "MISSING  gtk4 >= 4.14 (found $gtk_v)"; missing=1
fi
case "$gtk_pc" in "~/.local/gtkdev"*) echo "info     using the user-level -dev extraction in ~/.local/gtkdev";; esac

if [ $record -eq 1 ]; then
  mkdir -p "$root/artifacts"
  python3 - "$root/artifacts/environment.json" <<PY
import json, sys
json.dump({
  "rustc": "$rustc_v", "cargo": "$cargo_v", "pkg_config": "$pkgconf_v",
  "gtk4": "$gtk_v", "gtk4_pc_dir": "$gtk_pc", "libadwaita": "$adw_v", "librsvg": "$rsvg_v",
  "xvfb_run": "$xvfb_v", "dbus_run_session": "$dbus_v", "xdotool": "$xdotool_v", "ffmpeg": "$ffmpeg_v",
  "os": "$os", "cpus": "$cpus", "ram_total": "$mem_total", "ram_available": "$mem_avail", "disk": "$disk_free",
}, open(sys.argv[1], "w"), indent=2)
open(sys.argv[1], "a").write("\n")
PY
  echo "wrote artifacts/environment.json"
fi
exit $missing
