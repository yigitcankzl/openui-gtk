#!/bin/bash
# Starts the AppImage under Xvfb with a clean environment (only HOME and PATH): the
# Workbench screenshot run must exit 0 and a plain start must stay up for 8 s. Leaves the
# screenshots in $WORK/shots (a temp dir unless WORK is set).
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
work="${WORK:-$(mktemp -d /tmp/openui-appimage-smoke.XXXXXX)}"
cp "$here"/dist/openui-gtk-*-x86_64.AppImage "$work/"
cd "$work"
mkdir -p home
AI="$(ls ./openui-gtk-*-x86_64.AppImage)"
env -i HOME=$work/home PATH=/usr/bin:/bin \
  xvfb-run -a -s "-screen 0 1600x1000x24" bash -c "
    $AI --appimage-extract-and-run --workbench-screenshots $work/shots --db $work/home/inv.sqlite; echo shots-exit \$?
    ( $AI --appimage-extract-and-run & p=\$!; sleep 8; if kill -0 \$p 2>/dev/null; then echo alive-after-8s; kill \$p; else wait \$p; echo exited \$?; fi )
  "
