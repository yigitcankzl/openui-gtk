# Demo video script

## Story video (submission cut)

File: `artifacts/demo/openui-gtk-story.mp4`, 52.5 s, 1920x1080, 30 fps, H.264 + AAC, with
voice-over and music. Made by `./scripts/render-story.sh` (capture, cut, Remotion composition in
`video/`, mix). Every app shot is the real GTK app captured under a private Xvfb at 2x
(`openui-gtk-demo --story`, `scripts/capture-story.sh`) or the live site recorded in a browser;
the composition only crops, moves and blurs the footage, it never draws onto it. A small corner
label reads "Replay of an authored OpenUI Lang program" over the Workbench and live-site shots.
No captions. Times from `video/src/timeline.json`.

| Time | Picture | Voice-over |
| --- | --- | --- |
| 0:00-0:04.7 | Sentence card: "Agents answer in text." / "OpenUI lets them answer with an interface." | Agents answer in text. OpenUI lets them answer with an interface. |
| 0:04.5-0:15.0 | The *Sales dashboard* recording replays (shown at 1.25x): the Source stream panel (left card) fills while the surface (right card) builds with native motion, count-up and the chart drawing (complete at 0:11.2); from 0:08.4 the inspector card, whose rows go from created/reused to updated (streaming → complete); from 0:12.9 a zoom on the status bar, "Complete · 67 widgets · … created 70 · updated … · reused …", panning to "No problems" | This is openui-gtk: the same OpenUI Lang stream, built into native GTK4 widgets as it arrives. |
| 0:14.9-0:22.5 | *Incident board* (streamed at 4x before the shot, then scrolled to the alert list by a real eased scroll): the real pointer glides on an eased curve to **Acknowledge** and presses it at 0:19.1 (native press-scale); the alert flips to Acknowledged, "5 open" becomes "4 open", the result line appears | State, actions, real data. Acknowledge an alert, and the database changes. |
| 0:22.3-0:30.3 | Same card: the Workbench switches light → dark at 0:23.7 (a short blur pulse over the switch), the board scrolls to the top, the window narrows from 1900 to 1400 logical px at 0:26.3 and the KPI and service grids reflow from 4 columns to 2 | Any theme. Any size. |
| 0:30.1-0:33.0 | Command pill: `openui-gtk-run sales-dashboard.oui --mcp "sales-mcp --db demo.db"` | Any MCP server, from one command. |
| 0:32.7-0:37.8 | The `openui-gtk-run` window (its own process; the Workbench is hidden) with "Live data from MCP server sales-mcp: sales_overview, top_products, revenue_by_region" and the Sales overview from the server | |
| 0:37.6-0:45.8 | The live site openui-gtk.yigitcankzl.dev in a browser (address bar visible): wide, then, after a cross-blur over the moment the remote side catches up, the narrow window with the KPI grid in 2 x 2 | Try it live, in your browser, right now. |
| 0:45.6-0:52.5 | Logo card: openui-gtk, "Native GTK4 renderer for OpenUI Lang", github.com/yigitcankzl/openui-gtk, openui-gtk.yigitcankzl.dev | |

**What is sped up, cut or authored.** The Sales overview replay was captured at 1x and is shown
at 1.25x (its recorded chunk timing runs 8.4 s; at 1x the cards sat empty for too long); the
incident board streams at 4x before its shot starts. The Workbench beats are one continuous capture cut
into clips (between the Acknowledge and the theme switch about 0.7 s of the pointer leaving is
cut, joined by a cross-blur). The live-site clip (recorded by a separate session, 60 fps,
`artifacts/demo/live-clip.mp4`) plays its first 2.7 s at 1x and its last 2.8 s, after the
reflow, at 0.55x; the 1.9 s in between (the window narrowing and the remote page catching up) is skipped under a cross-blur. The
programs are authored fixtures, not model output, so nothing is typed as a prompt; the command
pill is drawn by the composition, the runner it names really ran with those arguments (in the
capture's scratch folder, `demo.db` linking to the Workbench's sales store). The narrowest layout
is 2 columns: the boards' header rows set the minimum window width, so one column is not reached.

**Voice and music.** Voice: Kokoro-82M (Apache-2.0, local), voice `af_heart`, phonetic lines in
`video/vo/lines.json`; openai.fm hit its weekly download limit. Music: "Optomistic Day" by Pro
Sensory, CC0 (OpenGameArt). Details and levels in `video/MUSIC.md`.

## Earlier tour video

File: `artifacts/demo/openui-gtk-demo.mp4`, 87 s, 1920x1080, 30 fps, H.264, **no audio track**
(captions carry the story). Recorded by `./scripts/capture-demo.sh` from the packaged release
build of the Workbench on a private Xvfb display; the tour (`openui-gtk-demo --tour`) drives
the real app, with keyboard and mouse input sent as real X11 events through xdotool. A
permanent band under the window reads "OFFLINE REPLAY · authored fixture, not model output ·
real GTK4 widgets, real SQLite". Times below are from `artifacts/demo/markers.tsv` (scene
start in the final video).

| Time | On screen | Caption |
| --- | --- | --- |
| 0:00-0:04 | Title card | openui-gtk · Stream AI-generated interfaces directly into native GTK4 applications · No browser, no WebView, just GTK |
| 0:04.6 | Recordings tab, *Inventory: Restock board* starts at 0.5× | Replay of an authored OpenUI Lang fixture (not model output) through the live push path |
| 0:08.1 | Source pane fills, widgets appear, inspector marks created/reused | Left the source as it streams · Centre native GTK4 widgets · Right live inspector |
| 0:11.1 | Pointer clicks Search, "hard hat" is typed key by key while rows, the restock form and the summary stream in | Typing into a native GtkEntry while new controls stream in, focus and caret stay put |
| 0:26.5 | Stream complete, the query shows the one matching item | Stream finished, the same GtkEntry still holds the text, queries ran on the local SQLite file |
| 0:29.0 | Item chosen, Quantity slider dragged to 100 with the pointer, Restock clicked | Drag, click: Restock runs a Mutation → host tool → SQLite write → queries re-run |
| 0:33.1 | Result line, stock row 0 → 100, Effects page with timed tool calls | Restocked Hard hat yellow 0 → 100 units, one SQLite transaction, then the Query re-ran |
| 0:36.5 | *Stock dashboard* streams at 2×: Table + Chart | A second fixture streams a native GtkColumnView table and a Cairo bar chart |
| 0:41.0 | Safety segment clicked, table filters in place, Hard hat yellow at 100 | Same SQLite file, the table and chart already read Hard hat yellow at 100 units |
| 0:44.1 | Dark, high contrast, light | Theme switch keeps every widget instance and its state |
| 0:48.3 | Window narrowed to two thirds, then restored | Resize, the same native widgets reflow to the new width |
| 0:51.6 | Tab pressed seven times, focus ring walks the controls | Keyboard, Tab walks the native focus chain of the generated UI |
| 0:55.1 | Inspector: chart, table, filters selected, widget outlined, statement highlighted | Inspector: native GType, stable key and source statement per node |
| 0:58.7 | Metrics page | Metrics: created, updated and reused widgets, chunk to widgets latency from RenderStats |
| 1:01.5 | Dark theme; the restock board replays at 4× to the end; pointer opens the header-bar **Export** menu and clicks **Save program (.oui)…**; GTK's file dialog (scratch folder) → **Save**; toast "Saved …/inventory-restock.oui · open it with openui-gtk-run" | Export: Save program (.oui) writes the finished screen as a plain OpenUI Lang file |
| 1:09.2 | Command card over the dimmed screen: `openui-gtk-run inventory-restock.oui --mcp "inventory-mcp --db demo.db"`; the runner starts underneath | One command opens the file as its own app, its tools come from a local MCP server |
| 1:11.3 | The `openui-gtk-run` window (its own process) over the Workbench, info line "Live data from MCP server inventory-mcp: list_items, restock_item, stock_summary", 12 rows from the server; pointer clicks the first row's **+** (Utility knife, 0 in stock) | openui-gtk-run, a separate native window, rows live from the inventory-mcp server |
| 1:13.4 | **Restock** clicked: "Restocked Utility knife: 0 → 25 units", the row moves down at 25/45, summary refreshed | Restocked Utility knife 0 → 25 units, restock_item ran in the MCP server, one SQLite write |
| 1:15.3 | Same window held | Exported screen + any MCP server = a native app with real data |
| 1:18-1:27 | Closing card | Measured, not claimed · Conformance 59/59 L1 · 12/12 L2 through real GTK widgets · 48 of 52 components full · 206 of 214 props full · 18 GTK suites under Xvfb, 484 checks, 0 failed · 10,153 fuzz runs, 0 failures · p95 apply 1.47 vs 8.21 ms · 0 vs 1,207 missed frames · offline replay, no live model call · repository URL |

(Captions in the video avoid the colon character; the table above paraphrases punctuation.)

**Export and use scene, what is real:** the Export menu, its menu item and the file dialog's
Save button are clicked with the real pointer; the dialog is GTK's own (the capture sets
`GDK_DEBUG=no-portals` and a scratch `XDG_CONFIG_HOME`, so no desktop portal and no personal
bookmarks appear). The runner is the shipped `openui-gtk-run` binary started as a separate
process with `--mcp` and the shipped `inventory-mcp` server on the tour's scratch copy of the
demo database (the same file the Workbench used, so Hard hat yellow already reads 100 and the
first out-of-stock row is Utility knife). Its widgets live in another process, so the tour
finds the **+** and **Restock** buttons and the result line over AT-SPI
(`scripts/tour-atspi.py`) and clicks them with real X11 events; `tour.log` records the
database before/after (`TOO-101 on hand 0 -> 25`). The capture display has no window manager
or compositor: the tour places the runner window itself (flush right, 1320x920), and the
Export popover is drawn without its shadow (it would render as a black frame). The program
in the `.oui` file is still the authored fixture; only the data is live. The command card
shows binary names without their `dist/…/bin/` path.

The closing card reads its numbers from `scripts/evidence-manifest.py --card`; the repository
line defaults to `github.com/yigitcankzl/openui-gtk`. If the repository is published under
another name, re-record: `REPO_URL=github.com/<user>/<name> ./scripts/capture-demo.sh`
(about 3 minutes; the packaged release binary in `dist/` is used when present). Re-record on
a quiet machine: under heavy load (load average ~15) one run came out at 95.7 s, mostly from
the replay and the runner start in the last scene; the committed run was made at load ~6.

## Upload

- **Title:** openui-gtk: streaming OpenUI Lang into native GTK4 widgets (Burn The Chat, Renderer)
- **Description:**

  ```text
  openui-gtk is a Rust SDK that renders OpenUI Lang inside GTK4 apps as real native widgets. No browser, no WebView, just GTK.

  Everything in this video is the real Workbench app replaying hand written OpenUI Lang fixtures (not model output) through the same streaming path a live model uses. Typing and clicks are real X11 input. The inventory data is a local SQLite file. At the end the screen is exported as a .oui file and opened by openui-gtk-run with a local MCP server (inventory-mcp) serving live data from the same SQLite file.

  Code and install steps https://github.com/yigitcankzl/openui-gtk
  Built for the Burn The Chat buildathon by Thesys, Renderer track.
  ```
- Visibility: public or unlisted (the form needs a link anyone can open).
