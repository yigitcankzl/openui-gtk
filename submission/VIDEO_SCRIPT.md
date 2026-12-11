# Demo video script

File: `artifacts/demo/openui-gtk-demo.mp4`, 79 s, 1920x1080, 30 fps, H.264, **no audio track**
(captions carry the story). Recorded by `./scripts/capture-demo.sh` from the packaged release
build of the Workbench on a private Xvfb display; the tour (`openui-gtk-demo --tour`) drives
the real app, with keyboard and mouse input sent as real X11 events through xdotool. A
permanent band under the window reads "OFFLINE REPLAY · authored fixture, not model output ·
real GTK4 widgets, real SQLite". Times below are from `artifacts/demo/markers.tsv`.

| Time | On screen | Caption |
| --- | --- | --- |
| 0:00-0:04 | Title card | openui-gtk · Stream AI-generated interfaces directly into native GTK4 applications · No browser, no WebView, just GTK |
| 0:05 | Recordings tab, *Inventory: Restock board* starts at 0.5× | Replay of an authored OpenUI Lang fixture (not model output) through the live push path |
| 0:09 | Source pane fills, widgets appear, inspector marks created/reused | Left the source as it streams · Centre native GTK4 widgets · Right live inspector |
| 0:12 | Pointer clicks Search, "hard hat" is typed key by key while rows, the restock form and the summary stream in | Typing into a native GtkEntry while new controls stream in, focus and caret stay put |
| 0:28 | Stream complete, the query shows the one matching item | Stream finished, the same GtkEntry still holds the text, queries ran on the local SQLite file |
| 0:31 | Item chosen, Quantity slider dragged to 100 with the pointer, Restock clicked | Drag, click: Restock runs a Mutation → host tool → SQLite write → queries re-run |
| 0:35 | Result line, stock row 0 → 100, Effects page with timed tool calls | Restocked Hard hat yellow 0 → 100 units, one SQLite transaction, then the Query re-ran |
| 0:39 | *Stock dashboard* streams at 2×: Table + Chart | A second fixture streams a native GtkColumnView table and a Cairo bar chart |
| 0:44 | Safety segment clicked, table filters in place, Hard hat yellow at 100 | Same SQLite file, the table and chart already read Hard hat yellow at 100 units |
| 0:48 | Dark, high contrast, light | Theme switch keeps every widget instance and its state |
| 0:53 | Window narrowed to two thirds, then restored | Resize, the same native widgets reflow to the new width |
| 0:57 | Tab pressed seven times, focus ring walks the controls | Keyboard, Tab walks the native focus chain of the generated UI |
| 1:00 | Inspector: chart, table, filters selected, widget outlined, statement highlighted | Inspector: native GType, stable key and source statement per node |
| 1:06 | Metrics page | Metrics: created, updated and reused widgets, chunk to widgets latency from RenderStats |
| 1:10-1:19 | Closing card | Conformance 59/59 L1 · 12/12 L2 through real GTK widgets · 46 of 52 components full · 199 of 214 props full · 10,153 fuzz runs, 0 failures · p95 apply 1.47 vs 8.21 ms · 0 vs 1,207 missed frames · offline replay, no live model call · repository URL |

(Captions in the video avoid the colon character; the table above paraphrases punctuation.)

The closing card reads its numbers from `scripts/evidence-manifest.py --card`; the repository
line defaults to `github.com/yigitcankzl/openui-gtk`. If the repository is published under
another name, re-record: `REPO_URL=github.com/<user>/<name> ./scripts/capture-demo.sh`
(about 3 minutes; the packaged release binary in `dist/` is used when present).

## Upload

- **Title:** openui-gtk: streaming OpenUI Lang into native GTK4 widgets (Burn The Chat, Renderer)
- **Description:**

  ```text
  openui-gtk is a Rust SDK that renders OpenUI Lang inside GTK4 apps as real native widgets. No browser, no WebView, just GTK.

  Everything in this video is the real Workbench app replaying hand written OpenUI Lang fixtures (not model output) through the same streaming path a live model uses. Typing and clicks are real X11 input. The inventory data is a local SQLite file.

  Code and install steps TODO-repo-link
  Built for the Burn The Chat buildathon by Thesys, Renderer track.
  ```
- Visibility: public or unlisted (the form needs a link anyone can open).
