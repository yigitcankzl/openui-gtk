#!/usr/bin/env bash
# Reproducible demo video capture of the real Workbench (no voiceover, no audio track).
#
#   ./scripts/capture-demo.sh            # -> artifacts/demo/openui-gtk-demo.mp4 + .gif + frames
#   BIN=target/debug/openui-gtk-demo ./scripts/capture-demo.sh
#
# What happens:
#   1. a private Xvfb display (1920x1080, black root) starts; nothing touches the user's desktop;
#   2. ffmpeg (x11grab) records that display, as a low-priority, CPU/RAM-capped user scope;
#   3. `openui-gtk-demo --tour` drives the shipped Workbench through the storyboard in
#      submission/VIDEO_SCRIPT.md: authored recordings replayed through the live push path,
#      typing with real X11 key events (xdotool) while controls stream in, a restock Mutation
#      on a scratch copy of the demo SQLite database, the dashboard Table + Chart, theme
#      switches, a resize, Tab navigation, the inspector, and Export and use: the Export menu
#      and file dialog save a .oui file, the openui-gtk-run binary opens it in its own window
#      with the inventory-mcp server on the same database file, and one restock is clicked
#      there (its widgets are found over AT-SPI by scripts/tour-atspi.py). One marker per scene;
#   4. the markers become burned-in English captions in a band under the window (a marker's
#      optional 4th column becomes a centred command card); a title card and a closing card
#      with measured numbers (read by scripts/evidence-manifest.py from artifacts/) are added;
#      the README GIF is cut from the streaming scene;
#   5. review frames are extracted to artifacts/demo/frames/.
#
# Every replayed program is an authored fixture (not model output); the video says so on
# every frame. Needs: Xvfb, xdotool, ffmpeg, dbus-run-session, python3, DejaVu fonts.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cd "$root"
# shellcheck source=/dev/null
source "$here/env.sh"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"

out="$root/artifacts/demo"
mkdir -p "$out/frames"
W=1920; H=1080; APP_H=980; FPS=30
font="/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
bold="/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
mono="/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
for tool in Xvfb xdotool ffmpeg dbus-run-session python3; do
  command -v "$tool" >/dev/null || { echo "missing: $tool" >&2; exit 1; }
done
[ -f "$font" ] && [ -f "$bold" ] && [ -f "$mono" ] || { echo "missing DejaVu fonts" >&2; exit 1; }
python3 -I -c 'import gi; gi.require_version("Atspi", "2.0")' 2>/dev/null \
  || { echo "missing Atspi-2.0 introspection data (gir1.2-atspi-2.0)" >&2; exit 1; }

# The Workbench: BIN, else the packaged release build (scripts/package.sh), else a debug build.
if [ -z "${BIN:-}" ]; then
  if [ -x "$root/dist/openui-gtk-0.1.0-linux-x86_64/openui-gtk-workbench" ]; then
    BIN="$root/dist/openui-gtk-0.1.0-linux-x86_64/openui-gtk-workbench"   # packaged release build
  else
    nice -n 10 cargo build --locked -p openui-gtk-demo
    BIN="$root/target/debug/openui-gtk-demo"
  fi
fi
BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"   # the tour runs in the scratch folder
echo "==> workbench binary: $BIN"

scratch="$(mktemp -d /tmp/openui-capture.XXXXXX)"
xvfb_pid=""; ff_pid=""
cleanup() {
  [ -n "$ff_pid" ] && kill "$ff_pid" 2>/dev/null || true
  [ -n "$xvfb_pid" ] && kill "$xvfb_pid" 2>/dev/null || true
  rm -rf "$scratch"
}
trap cleanup EXIT

# 1. A free display number and our own Xvfb.
n=90
while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X$n-lock" ]; do n=$((n + 1)); done
Xvfb ":$n" -screen 0 "${W}x${H}x24" -br -nolisten tcp -noreset >"$scratch/xvfb.log" 2>&1 &
xvfb_pid=$!
for _ in $(seq 50); do [ -e "/tmp/.X11-unix/X$n" ] && break; sleep 0.1; done
export DISPLAY=":$n" GDK_BACKEND=x11 GSK_RENDERER="${GSK_RENDERER:-cairo}" XCURSOR_THEME=Adwaita XCURSOR_SIZE=24
# An arrow instead of the X server's default "X" cursor where GTK inherits the root cursor.
command -v xsetroot >/dev/null && xsetroot -cursor_name left_ptr || true

# 2. Record the display (lossless-ish intermediate; the final encode happens later).
cap=(nice -n 10)
if command -v systemd-run >/dev/null && systemd-run --user --scope -q true 2>/dev/null; then
  cap=(systemd-run --user --scope -q -p CPUQuota=200% -p MemoryMax=3G nice -n 10)
fi
"${cap[@]}" ffmpeg -nostdin -hide_banner -y -f x11grab -draw_mouse 1 -framerate "$FPS" -video_size "${W}x${H}" \
  -i ":$n" -c:v libx264 -preset ultrafast -crf 16 -pix_fmt yuv444p "$scratch/raw.mkv" >"$scratch/ffmpeg.log" 2>&1 &
ff_pid=$!
for _ in $(seq 100); do grep -q "start:" "$scratch/ffmpeg.log" 2>/dev/null && break; sleep 0.1; done

# 3. The tour, on a scratch copy of the demo database (its folder is where Export saves the
#    .oui file). GTK's own file dialog instead of the desktop portal's, opened on the scratch
#    folder; the runner's widgets are found over AT-SPI.
mkdir -p "$scratch/demo"
set +e
#    A scratch XDG_CONFIG_HOME keeps the user's own file-dialog bookmarks out of the video.
mkdir -p "$scratch/config"
( cd "$scratch/demo" && XDG_CONFIG_HOME="$scratch/config" GDK_DEBUG=no-portals OPENUI_TOUR_ATSPI="$here/tour-atspi.py" \
  dbus-run-session -- "$BIN" --tour "$scratch/markers.tsv" --db "$scratch/demo/demo.db" --size "${W}x${APP_H}" ) \
  2>&1 | tee "$scratch/tour.log"
tour_status=${PIPESTATUS[0]}
set -e
sleep 1
kill -INT "$ff_pid" 2>/dev/null || true
wait "$ff_pid" 2>/dev/null || true
ff_pid=""
kill "$xvfb_pid" 2>/dev/null || true
xvfb_pid=""
sed 's/[[:space:]]*$//' "$scratch/markers.tsv" >"$out/markers.tsv"   # no trailing tab on the "end" line
cp "$scratch/tour.log" "$out/tour.log"
[ "$tour_status" = 0 ] || { echo "tour failed ($tour_status), see artifacts/demo/tour.log" >&2; exit 1; }

# 4. Captions, cards, final encode, GIF.
python3 -I "$here/evidence-manifest.py" --card >"$scratch/card.txt"
python3 -I - "$scratch" "$out" "$font" "$bold" "$mono" "$W" "$H" "$APP_H" "$FPS" <<'PY'
import os, re, subprocess, sys
scratch, out, font, bold, mono, W, H, APP_H, FPS = sys.argv[1:]
W, H, APP_H, FPS = int(W), int(H), int(APP_H), int(FPS)
log = open(os.path.join(scratch, "ffmpeg.log")).read()
start = float(re.search(r"start: ([0-9.]+)", log).group(1))
marks = []
cards = {}
for line in open(os.path.join(scratch, "markers.tsv")):
    ms, mid, cap, card = (line.rstrip("\n").split("\t") + ["", "", ""])[:4]
    if card:
        cards[len(marks)] = card
    marks.append((int(ms) / 1000.0 - start, mid, cap))
t0 = marks[0][0] - 0.6
t1 = marks[-1][0] + 0.4
def clean(s):
    # drawtext must never see ':' (filter syntax); use plain words instead.
    return s.replace(":", " ").replace("\\", "/").strip()
def tf(name, text):
    p = os.path.join(scratch, name)
    open(p, "w").write(text)
    return p
filters = []
band = f"drawbox=x=0:y={APP_H}:w={W}:h={H-APP_H}:color=0x101418:t=fill"
filters.append(band)
tag = tf("tag.txt", "OFFLINE REPLAY  ·  authored fixture, not model output  ·  real GTK4 widgets, real SQLite")
filters.append(f"drawtext=fontfile={font}:textfile={tag}:expansion=none:fontsize=21:fontcolor=0xF5C26B:x=(w-tw)/2:y={APP_H}+64")
for i, (t, mid, cap) in enumerate(marks):
    if not cap:
        continue
    a = max(t - t0, 0.0)
    b = (marks[i + 1][0] - t0) if i + 1 < len(marks) else (t1 - t0)
    p = tf(f"cap{i}.txt", clean(cap))
    filters.append(
        f"drawtext=fontfile={bold}:textfile={p}:expansion=none:fontsize=31:fontcolor=white"
        f":x=(w-tw)/2:y={APP_H}+18:enable='between(t,{a:.2f},{b:.2f})'"
    )
# Command cards: the app area dimmed, the command in a monospace line in the middle.
for i, card in cards.items():
    a = max(marks[i][0] - t0, 0.0)
    b = (marks[i + 1][0] - t0) if i + 1 < len(marks) else (t1 - t0)
    on = f"enable='between(t,{a:.2f},{b:.2f})'"
    p = tf(f"cmd{i}.txt", clean(card))
    filters.append(f"drawbox=x=0:y=0:w={W}:h={APP_H}:color=0x101418@0.86:t=fill:{on}")
    filters.append(f"drawbox=x=140:y={APP_H//2-90}:w={W-280}:h=180:color=0x1d232b:t=fill:{on}")
    filters.append(f"drawbox=x=140:y={APP_H//2-90}:w=8:h=180:color=0xF5C26B:t=fill:{on}")
    filters.append(f"drawtext=fontfile={mono}:textfile={p}:expansion=none:fontsize=36:fontcolor=white"
                   f":x=(w-tw)/2:y={APP_H//2}-th/2:{on}")
main_vf = ",".join(filters)
TITLE_S = 4.0
# Title and closing cards (no ':' anywhere in their text either).
title = [
    (bold, 84, "openui-gtk", 330),
    (font, 40, "Stream AI-generated interfaces directly into native GTK4 applications", 470),
    (font, 34, "No browser  ·  no WebView  ·  just GTK", 545),
    (font, 26, "Rust SDK  ·  gtk4-rs + libadwaita  ·  Burn The Chat Renderer track", 700),
]
card_lines = [clean(l) for l in open(os.path.join(scratch, "card.txt")).read().splitlines() if l.strip()]
closing = [(bold, 58, card_lines[0], 200)]
y = 330
for l in card_lines[1:-1]:
    closing.append((font, 34, l, y))
    y += 66
closing.append((bold, 40, card_lines[-1], y + 50))
def card_vf(lines):
    parts = []
    for i, (f, size, text, yy) in enumerate(lines):
        p = tf(f"card{len(text)}_{yy}_{i}.txt", clean(text))
        parts.append(f"drawtext=fontfile={f}:textfile={p}:expansion=none:fontsize={size}:fontcolor=white:x=(w-tw)/2:y={yy}")
    return ",".join(parts)
fc = (
    f"color=c=0x101418:s={W}x{H}:r={FPS}:d={TITLE_S},{card_vf(title)},format=yuv420p[a];"
    f"[0:v]trim=start={t0:.3f}:end={t1:.3f},setpts=PTS-STARTPTS,fps={FPS},{main_vf},format=yuv420p[b];"
    f"color=c=0x101418:s={W}x{H}:r={FPS}:d=9,{card_vf(closing)},format=yuv420p[c];"
    f"[a][b][c]concat=n=3:v=1:a=0[v]"
)
mp4 = os.path.join(out, "openui-gtk-demo.mp4")
cmd = ["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i", os.path.join(scratch, "raw.mkv"),
       "-filter_complex", fc, "-map", "[v]", "-an", "-c:v", "libx264", "-preset", "medium", "-crf", "22",
       "-pix_fmt", "yuv420p", "-movflags", "+faststart", mp4]
subprocess.run(["nice", "-n", "10"] + cmd, check=True)
# README GIF: the streaming + typing scene, left pane and generated surface (no captions band).
g0 = next(t for t, m, _ in marks if m == "start") - t0 + TITLE_S
g1 = next(t for t, m, _ in marks if m == "done") - t0 + TITLE_S + 1.5
gif = os.path.join(out, "openui-gtk-streaming.gif")
vf = (f"trim=start={g0:.2f}:end={g1:.2f},setpts=PTS-STARTPTS,crop=1500:{APP_H}:0:0,fps=8,"
      "scale=900:-1:flags=lanczos,split[x][y];[x]palettegen=max_colors=96:stats_mode=diff[p];"
      "[y][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle")
subprocess.run(["nice", "-n", "10", "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-i", mp4,
                "-filter_complex", vf, "-loop", "0", gif], check=True)
# Review frames: one per scene (1.2 s into it), plus the cards.
frames = os.path.join(out, "frames")
for f in os.listdir(frames):
    os.remove(os.path.join(frames, f))
shots = [("00-title", 2.0)] + [(f"{i+1:02d}-{m}", t - t0 + TITLE_S + 1.2) for i, (t, m, _) in enumerate(marks) if m != "end"]
dur = float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", mp4],
                           capture_output=True, text=True, check=True).stdout)
shots.append(("99-closing", dur - 2.0))
for name, t in shots:
    subprocess.run(["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-y", "-ss", f"{t:.2f}", "-i", mp4,
                    "-frames:v", "1", "-vf", "scale=1280:-1", os.path.join(frames, name + ".png")], check=True)
print(f"video {mp4} {dur:.1f} s; gif {gif} {os.path.getsize(gif)/1e6:.1f} MB")
PY
echo "==> done: artifacts/demo/"
