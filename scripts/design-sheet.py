#!/usr/bin/env python3
"""Builds the design review sheets in artifacts/screenshots/design/.

    python3 -I scripts/design-sheet.py --before DIR [--after artifacts/screenshots]

--before is a copy of artifacts/screenshots/ from before the design change (for example
`git archive <rev> artifacts/screenshots | tar -x -C /tmp/before`). Writes:

- before-after.png: the same screens before (left) and after (right), one row each;
- motion-filmstrip.png: the frames gtk_motion saves in design/motion-frames/, left to right.

Needs Pillow. Development tool only; no test depends on it.
"""

import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

PAIRS = [
    ("hero/sales-dashboard-light.png", "Hero, sales dashboard (light)"),
    ("hero/ops-board-dark.png", "Hero, incident board (dark)"),
    ("workbench/06-inventory-dashboard-light.png", "Workbench, stock dashboard (light)"),
    ("workbench/04-inventory-metrics-dark.png", "Workbench, restock board (dark)"),
    ("workbench/10-triage-board-light.png", "Workbench, triage queue (light)"),
    ("forms/gallery-light.png", "Forms (light)"),
    ("forms/gallery-dark.png", "Forms (dark)"),
    ("gallery/Card-light.png", "Gallery, Card (light)"),
    ("gallery/Title-light.png", "Gallery, Title (light)"),
    ("data/table-light.png", "Data, Table (light)"),
]

BG = (246, 245, 242)
INK = (27, 26, 23)
MUTED = (110, 108, 102)
ACCENT = (91, 63, 214)


def font(size, bold=False):
    names = ["NotoSans-Bold.ttf", "DejaVuSans-Bold.ttf"] if bold else ["NotoSans-Regular.ttf", "DejaVuSans.ttf"]
    for n in names:
        for d in ["/usr/share/fonts/truetype/noto", "/usr/share/fonts/truetype/dejavu"]:
            p = Path(d) / n
            if p.exists():
                return ImageFont.truetype(str(p), size)
    return ImageFont.load_default()


def fit(img, width):
    if img.width == width:
        return img
    h = round(img.height * width / img.width)
    return img.resize((width, h), Image.LANCZOS)


def before_after(before: Path, after: Path, out: Path):
    col = 760
    gap, pad, label_h = 28, 40, 44
    rows = []
    for rel, title in PAIRS:
        a, b = before / rel, after / rel
        if not (a.exists() and b.exists()):
            print(f"skip {rel} (missing)")
            continue
        rows.append((title, fit(Image.open(a).convert("RGB"), col), fit(Image.open(b).convert("RGB"), col)))
    width = pad * 2 + col * 2 + gap
    height = pad + 70 + sum(label_h + max(x.height, y.height) + gap for _, x, y in rows) + pad
    sheet = Image.new("RGB", (width, height), BG)
    d = ImageDraw.Draw(sheet)
    d.text((pad, pad), "openui-gtk design system: before (main 92ec2bd) and after", font=font(30, True), fill=INK)
    d.text((pad, pad + 40), "Before", font=font(18, True), fill=MUTED)
    d.text((pad + col + gap, pad + 40), "After: iris accent, warm stone, soft cards", font=font(18, True), fill=ACCENT)
    y = pad + 70
    for title, x_img, y_img in rows:
        d.text((pad, y + 10), title, font=font(18, True), fill=INK)
        y += label_h
        sheet.paste(x_img, (pad, y))
        sheet.paste(y_img, (pad + col + gap, y))
        y += max(x_img.height, y_img.height) + gap
    out.mkdir(parents=True, exist_ok=True)
    sheet.save(out / "before-after.png", optimize=True)
    print(f"wrote {out / 'before-after.png'} ({width}x{height})")


def filmstrip(frames_dir: Path, out: Path):
    frames = sorted(frames_dir.glob("*.png"))
    if not frames:
        print("no motion frames (run the gtk_motion suite first)")
        return
    imgs = [Image.open(f).convert("RGB") for f in frames]
    w = 360
    imgs = [fit(i, w) for i in imgs]
    gap, pad, label_h = 16, 32, 34
    width = pad * 2 + len(imgs) * w + (len(imgs) - 1) * gap
    height = pad + 56 + label_h + max(i.height for i in imgs) + pad
    sheet = Image.new("RGB", (width, height), BG)
    d = ImageDraw.Draw(sheet)
    d.text((pad, pad), "Motion: count-up, staggered enter and slide (real frames from gtk_motion)", font=font(26, True), fill=INK)
    for n, (f, img) in enumerate(zip(frames, imgs)):
        x = pad + n * (w + gap)
        ms = f"{int(f.stem.split('-')[-1].removesuffix('ms'))} ms"
        d.text((x, pad + 56), f"t = {ms}", font=font(18, True), fill=ACCENT)
        sheet.paste(img, (x, pad + 56 + label_h))
    sheet.save(out / "motion-filmstrip.png", optimize=True)
    print(f"wrote {out / 'motion-filmstrip.png'} ({width}x{height})")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--before", required=True, type=Path)
    ap.add_argument("--after", default=Path("artifacts/screenshots"), type=Path)
    args = ap.parse_args()
    out = args.after / "design"
    before_after(args.before, args.after, out)
    filmstrip(out / "motion-frames", out)


if __name__ == "__main__":
    main()
