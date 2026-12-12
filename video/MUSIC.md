# Music and voice of the story video

## Music

- **Track:** "Optomistic Day Mastered (Loopable)" by Pro Sensory
- **Source page:** https://opengameart.org/content/optomistic-day-mastered-loopable
- **File:** https://opengameart.org/sites/default/files/optomistic_day_masteredloopable_2.mp3
  (73.9 s, MP3 192 kbps, 44.1 kHz stereo; sha256
  `69d9682e39a9f5f13e7dfccf0c981d292f6430590f6c7d7fac09048b84680939`)
- **License:** CC0 1.0 Universal (public domain dedication). The page lists "License(s): CC0" and
  links https://creativecommons.org/publicdomain/zero/1.0/; the author's profile says all of
  their music is public domain. No attribution is required; it is credited here anyway.
- Downloaded without an account by `scripts/render-story.sh` (step `music`), not committed.
- Use: the first 52.5 s, 1.2 s fade-in, 3.5 s fade-out, levelled to a -28 LUFS bed and ducked
  under the voice with `sidechaincompress` (`video/mix.py`).

## Voice

- Generated locally with **Kokoro-82M** (Apache-2.0) through `kokoro-onnx`, voice `af_heart`,
  from `video/vo/lines.json` by `video/vo/make_vo.py`; the takes are committed as
  `video/vo/*.flac`. The spelling in `lines.json` is phonetic on purpose ("Open U I", "G T K",
  "M C P").
- The planned openai.fm voice (Verse) was not used: openai.fm answered "Download limit reached"
  (a demo limit of 10 downloads per week) on 2026-12-12. To swap in other takes, replace the
  `.flac` files (same keys) and run `STEPS="mix frames" ./scripts/render-story.sh`.
- `video/mix.py` trims each line, speeds it up 6%, levels it to -22 LUFS and places it at its cue
  in `video/src/timeline.json`; the final mix is normalised to -16 LUFS integrated.
