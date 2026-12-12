#!/usr/bin/env python3
"""Light/dark contact sheet of the hero screenshots (needs Pillow).

Run after `openui-gtk-demo --hero-screenshots artifacts/screenshots/hero`:
    python3 -I scripts/hero-contact-sheet.py artifacts/screenshots/hero
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROWS = [
    ("sales-dashboard", "Sales dashboard (sales-mcp)"),
    ("ops-board", "Incident board (Acknowledge writes)"),
    ("inventory-dashboard", "Stock dashboard (inventory)"),
]
W, GAP, LABEL_H = 760, 24, 44

d = Path(sys.argv[1] if len(sys.argv) > 1 else "artifacts/screenshots/hero")
tiles = []
for stem, _ in ROWS:
    pair = []
    for theme in ("light", "dark"):
        im = Image.open(d / f"{stem}-{theme}.png").convert("RGB")
        pair.append(im.resize((W, round(im.height * W / im.width)), Image.LANCZOS))
    tiles.append(pair)
try:
    font = ImageFont.truetype("/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf", 26)
except OSError:
    font = ImageFont.load_default()
height = GAP + sum(max(a.height, b.height) + LABEL_H + GAP for a, b in tiles)
sheet = Image.new("RGB", (GAP * 3 + W * 2, height), (236, 236, 240))
draw = ImageDraw.Draw(sheet)
y = GAP
for (_, title), pair in zip(ROWS, tiles):
    draw.text((GAP, y + 6), f"{title}  -  light / dark", fill=(30, 30, 36), font=font)
    y += LABEL_H
    for i, im in enumerate(pair):
        sheet.paste(im, (GAP + i * (W + GAP), y))
    y += max(im.height for im in pair) + GAP
sheet.save(d / "contact-sheet.png", optimize=True)
print(f"wrote {d / 'contact-sheet.png'} {sheet.size[0]}x{sheet.size[1]}")
