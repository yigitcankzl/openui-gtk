#!/usr/bin/env python3
"""Speaks video/vo/lines.json with Kokoro-82M (Apache-2.0, local, no network after the model
download) into video/vo/<key>.flac. The spelling is phonetic on purpose ("Open U I", "G T K").

    python3 video/vo/make_vo.py MODEL_DIR [VOICE]     # MODEL_DIR has kokoro-v1.0.onnx, voices-v1.0.bin

Needs `pip install kokoro-onnx soundfile` (scripts/render-story.sh sets up a venv for it).
Existing files are kept; delete one to re-speak that line.
"""
import json
import os
import sys

import soundfile as sf
from kokoro_onnx import Kokoro

here = os.path.dirname(os.path.abspath(__file__))
model_dir = sys.argv[1]
voice = sys.argv[2] if len(sys.argv) > 2 else "af_heart"
k = Kokoro(os.path.join(model_dir, "kokoro-v1.0.onnx"), os.path.join(model_dir, "voices-v1.0.bin"))
for key, text in json.load(open(os.path.join(here, "lines.json"))).items():
    out = os.path.join(here, f"{key}.flac")
    if os.path.exists(out):
        continue
    samples, rate = k.create(text, voice=voice, speed=1.0, lang="en-us")
    sf.write(out, samples, rate)
    print(f"{key}: {len(samples) / rate:.2f} s")
