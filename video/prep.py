#!/usr/bin/env python3
"""Cuts the story capture into clean per-beat clips for the Remotion composition.

    python3 -I video/prep.py CAPTURE_DIR PUBLIC_DIR LIVE_CLIP

CAPTURE_DIR holds raw.mkv, ffmpeg.log and events.jsonl from scripts/capture-story.sh. Every clip
is cropped from the 2x capture to one region the story logged (the generated surface, the source
panel, the inspector, the status bar, the runner window), re-encoded seek-friendly (H.264,
CRF 12, a keyframe every 15 frames) and described in PUBLIC_DIR/props.json: its size, length,
the story's events in seconds from the clip start and, where the card follows the app, the
crop rectangles over time. LIVE_CLIP (the browser recording of the live site) is re-encoded at
30 fps. Nothing is drawn onto the footage.
"""
import json
import os
import re
import subprocess
import sys

cap, public, live = sys.argv[1:4]
foot = os.path.join(public, "footage")
os.makedirs(foot, exist_ok=True)
start = float(re.search(r"start: ([0-9.]+)", open(os.path.join(cap, "ffmpeg.log")).read()).group(1))
events = [json.loads(line) for line in open(os.path.join(cap, "events.jsonl"))]
S = events[0]["scale"]


def at(eid, nth=0):
    hits = [e for e in events if e["id"] == eid]
    return hits[nth]


def t(eid):
    return at(eid)["t"] / 1000.0 - start


def even(v):
    return int(round(v / 2.0)) * 2


def px(r):
    """Logical [x, y, w, h] -> even capture pixels."""
    return [even(r[0] * S), even(r[1] * S), even(r[2] * S), even(r[3] * S)]


LIMIT = ["nice", "-n", "10"]
if subprocess.run(["systemd-run", "--user", "--scope", "-q", "true"], capture_output=True).returncode == 0:
    LIMIT = ["systemd-run", "--user", "--scope", "-q", "-p", "CPUQuota=200%", "-p", "MemoryMax=3G", "nice", "-n", "10"]


def cut(name, a, b, rect, src=None, fps=None, k=1.0):
    """Crops `rect` (capture pixels) from a..b s, scaled by k (the clips are stored at the size the
    film shows them, with a little headroom for the push-in, so the renderer decodes less)."""
    x, y, w, h = rect
    vf = f"crop={w}:{h}:{x}:{y}" + (f",scale={even(w * k)}:{even(h * k)}:flags=lanczos" if k != 1.0 else "") + (f",fps={fps}" if fps else "")
    w, h = (even(w * k), even(h * k)) if k != 1.0 else (w, h)
    out = os.path.join(foot, name + ".mp4")
    subprocess.run(LIMIT + ["ffmpeg", "-nostdin", "-v", "error", "-y", "-ss", f"{a:.3f}", "-to", f"{b:.3f}",
                            "-i", src or os.path.join(cap, "raw.mkv"), "-vf", vf, "-an", "-c:v", "libx264",
                            "-preset", "medium", "-crf", "12", "-g", "15", "-pix_fmt", "yuv420p", out], check=True)
    return {"src": f"footage/{name}.mp4", "w": w, "h": h, "dur": round(b - a, 3)}


props = {"scale": S}
R = at("sales-start")["rects"]

# Beat 2: the Sales overview replay (1x) with its source stream, inspector and status bar.
a, b = t("sales-start") - 0.5, t("sales-end")
marks = {k: round(t(k) - a, 3) for k in ["sales-start", "sales-done", "sales-settled", "sales-end"]}
left = R["left"]
src_rect = [left[0], R["source"][1] - 40, left[2], R["source"][3] + 40 + 50]  # header + text + progress
insp = R["inspector"]
props["sales"] = {
    "view": cut("sales-view", a, b, px(R["surface"]), k=0.56),
    "source": cut("sales-source", a, b, px(src_rect), k=0.8),
    "inspector": cut("sales-inspector", a, b, px([insp[0], insp[1], insp[2], 600]), k=0.7),
    "status": cut("sales-status", a, b, px(R["statusbar"])),
    "marks": marks,
}

# Beats 3 and 4a: the incident board (scroll, Acknowledge, light -> dark, back to the top, the
# window narrows). One clip of the surface at its full width; the card crops it over time.
a, b = t("ops-scrolled") - 0.9, t("size-end") + 0.3
surf = R["surface"]
ready = at("ops-ready")["rects"]
rel = lambda r: [r[0] - surf[0], r[1] - surf[1], r[2], r[3]]  # noqa: E731
sizes = [
    {"t": round(e["t"] / 1000.0 - start - a, 3), "w": e["rects"]["surface"][2] * S * 0.62}
    for e in events if e["id"] in ("size-start", "size")
]
K = 0.62
props["ops"] = {
    "clip": cut("ops", a, b, px(surf), k=K),
    "marks": {k: round(t(k) - a, 3) for k in ["ops-scrolled", "ops-ready", "ops-glide", "ops-press", "ops-acked",
                                               "ops-end", "theme-light", "theme-dark", "theme-end", "size-start", "size-end"]},
    # rectangles in clip pixels (after the scroll, scaled by K): the alert list, the latency card, the button
    "alerts": [v * S * K for v in rel(ready["alertsCard"])],
    "kpis": [v * S * K for v in rel(ready["kpis"])],
    "ack": [v * S * K for v in rel(ready["ack"])],
    "sizes": sizes,
}

# Beat 4b: the runner window, its own process, live data from sales-mcp.
rr = at("runner-ready")["rects"]["runner"]
a, b = t("runner-ready") - 0.4, t("runner-end")
props["runner"] = {"clip": cut("runner", a, b, px(rr), k=0.56), "marks": {"command": round(t("command") - a, 3)}}

# Beat 5: the live site in a browser (recorded elsewhere, 1920x1080).
probe = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height",
                        "-show_entries", "format=duration", "-of", "json", live], capture_output=True, text=True, check=True)
info = json.loads(probe.stdout)
lw, lh = info["streams"][0]["width"], info["streams"][0]["height"]
props["live"] = cut("live", 0, float(info["format"]["duration"]), [0, 0, lw, lh], src=live, fps=30)

json.dump(props, open(os.path.join(public, "props.json"), "w"), indent=1)
print(json.dumps({k: (v if k == "scale" else list(v)) for k, v in props.items()}))
