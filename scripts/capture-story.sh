#!/usr/bin/env bash
# Records the real app footage of the story video (video/, scripts/render-story.sh).
#
#   ./scripts/capture-story.sh WORKDIR      # -> WORKDIR/raw.mkv, WORKDIR/events.jsonl, WORKDIR/ffmpeg.log
#
# A private Xvfb display at 2x (GDK_SCALE=2, so text stays crisp when the composition scales a
# crop up) shows the Workbench at 1900x1000 logical pixels with native motion on;
# `openui-gtk-demo --story` drives it through the beats (crates/openui-gtk-demo/src/story.rs):
# the Sales overview replay at 1x with the inspector, the incident board and a real
# Acknowledge click, light to dark, then the real openui-gtk-run window with sales-mcp, narrowed
# by the X server. ffmpeg (x11grab, 30 fps, CRF 14) records the whole screen as a capped,
# low-priority user scope; the story writes one JSON event per scene with crop rectangles.
# Nothing touches the user's desktop and nothing plays sound.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
work="${1:?usage: capture-story.sh WORKDIR}"
mkdir -p "$work"
work="$(cd "$work" && pwd)"
# shellcheck source=/dev/null
source "$here/env.sh"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
W=1900; H=1000; S=2; FPS="${FPS:-30}"
SW=$((W * S)); SH=$(((H + 24) * S))   # a 24 px strip under the window where the pointer rests
for tool in Xvfb xdotool xsetroot ffmpeg dbus-run-session python3; do
  command -v "$tool" >/dev/null || { echo "missing: $tool" >&2; exit 1; }
done
nice -n 10 cargo build -q --locked -p openui-gtk-demo -p openui-gtk-run -p sales
BIN="$root/target/debug/openui-gtk-demo"

unset DISPLAY WAYLAND_DISPLAY
scratch="$(mktemp -d /tmp/openui-story.XXXXXX)"
xvfb_pid=""; ff_pid=""
cleanup() {
  [ -n "$ff_pid" ] && kill "$ff_pid" 2>/dev/null || true
  [ -n "$xvfb_pid" ] && kill "$xvfb_pid" 2>/dev/null || true
  rm -rf "$scratch"
}
trap cleanup EXIT

n=90
while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done
Xvfb ":$n" -screen 0 "${SW}x${SH}x24" -nolisten tcp -noreset >"$scratch/xvfb.log" 2>&1 &
xvfb_pid=$!
for _ in $(seq 50); do [ -e "/tmp/.X11-unix/X$n" ] && break; sleep 0.1; done
export DISPLAY=":$n" GDK_BACKEND=x11 GDK_SCALE=$S GSK_RENDERER="${GSK_RENDERER:-cairo}"
export XCURSOR_THEME=Adwaita XCURSOR_SIZE=$((24 * S))
# The canvas colour behind the windows (the runner beat shows the bare screen around its window).
xsetroot -solid '#f6f5f2' -cursor_name left_ptr

cap=(nice -n 10)
if command -v systemd-run >/dev/null && systemd-run --user --scope -q true 2>/dev/null; then
  cap=(systemd-run --user --scope -q -p CPUQuota=200% -p MemoryMax=3G nice -n 10)
fi
"${cap[@]}" ffmpeg -nostdin -hide_banner -y -f x11grab -draw_mouse 1 -framerate "$FPS" -video_size "${SW}x${SH}" \
  -i ":$n" -c:v libx264 -preset ultrafast -crf 14 -pix_fmt yuv420p "$work/raw.mkv" >"$work/ffmpeg.log" 2>&1 &
ff_pid=$!
for _ in $(seq 100); do grep -q "start:" "$work/ffmpeg.log" 2>/dev/null && break; sleep 0.1; done

mkdir -p "$scratch/demo"
set +e
( cd "$scratch/demo" && ln -s inventory-sales.sqlite demo.db \
  && OPENUI_TOUR_ATSPI="$here/tour-atspi.py" dbus-run-session -- nice -n 5 "$BIN" --story "$work/events.jsonl" \
       --db "$scratch/demo/inventory.sqlite" --size "${W}x${H}" ) 2>&1 | tee "$work/story.log"
status=${PIPESTATUS[0]}
set -e
sleep 0.5
kill -INT "$ff_pid" 2>/dev/null || true
wait "$ff_pid" 2>/dev/null || true
ff_pid=""
[ "$status" = 0 ] || { echo "story failed ($status), see $work/story.log" >&2; exit 1; }
grep -E "frame=|drop" "$work/ffmpeg.log" | tail -1 | tr '\r' '\n' | tail -1
echo "==> $work/raw.mkv, $work/events.jsonl"
