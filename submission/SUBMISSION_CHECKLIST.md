# Submission checklist

Burn The Chat (burnthechat.com). Submissions and edits close **Dec 20, 11:59 PM PT
(Dec 21, 10:59 Turkey time)**. Required by the rules: name, one-liner, track, repository or
package link, a demo video of about one minute (YouTube or Loom), and a public X or LinkedIn
post tagging @openuidev, verified by the organizers. Renderer entries also need install steps
and a working example someone else can run. Each entry needs its own post; changing the track,
repository link or demo later needs a new post and a new review.

## Already done locally (this repository)

- [x] README with GIF, three-command quickstart, minimal example, coverage, benchmarks, limits
- [x] docs set (QUICKSTART, ARCHITECTURE, API, COVERAGE, BENCH, EVALS, SECURITY, ACCESSIBILITY,
      LIMITATIONS, DECISIONS, CHANGELOG, CONTRIBUTING, RELEASING)
- [x] `dist/` package: source tarball, Linux x86_64 binaries, INSTALL.md, SHA256SUMS
      (`./scripts/package.sh`; dist/ is not committed)
- [x] demo video `artifacts/demo/openui-gtk-demo.mp4` (79 s, captions, no audio) and GIF
- [x] `artifacts/evidence-manifest.json` (every published number with its source)
- [x] submission texts in this folder

## User steps (need your accounts)

1. **Make the repository public.** Create `github.com/yigitcankzl/openui-gtk` (the name the
   video's closing card shows), add it as the remote of the local `main`, push `main`. If you
   choose another name, re-record the closing card: `REPO_URL=github.com/<user>/<name>
   ./scripts/capture-demo.sh`, then commit `artifacts/demo/`.
2. **Replace the TODO links** with the real URLs: `README.md` (YouTube link under the GIF),
   `docs/QUICKSTART.md` (git dependency), `CHANGELOG.md` (release link), `submission/TITLE.md`,
   `submission/SOCIAL_POST.md`, `submission/VIDEO_SCRIPT.md`. `grep -rn TODO README.md docs
   CHANGELOG.md submission` lists them.
3. **Optional GitHub release:** tag `v0.1.0`, attach `dist/openui-gtk-0.1.0-src.tar.gz`,
   `dist/openui-gtk-0.1.0-linux-x86_64.tar.gz`, `dist/INSTALL.md`, `dist/SHA256SUMS`
   (RELEASING.md).
4. **Upload the video** `artifacts/demo/openui-gtk-demo.mp4` to YouTube (public or unlisted)
   with the title and description in VIDEO_SCRIPT.md.
5. **Post** the X or LinkedIn text from SOCIAL_POST.md with the video, tagging @openuidev.
6. **Submit** on burnthechat.com: name, one-liner and track from TITLE.md, the repository link,
   the video link, the post link; description from DESCRIPTION.md if the form asks.
7. **Check while logged out** (private window): the repository opens, the README GIF plays,
   the video plays, the post is public.

## Facts to keep straight when answering questions

- Every demo is an offline replay of authored fixtures; no live model was called.
- The parser/runtime is the vendored MIT `openui-lang` Rust port with two additive patches.
- Tested on Ubuntu 24.04, GTK 4.14.5, libadwaita 1.5.0, Rust 1.100.1 only.
