#!/bin/sh
# linuxdeploy AppRun hook: the Workbench finds the bundled recordings.
export OPENUI_RECORDINGS_DIR="${OPENUI_RECORDINGS_DIR:-$APPDIR/usr/share/openui-gtk/recordings}"
