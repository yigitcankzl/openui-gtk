#!/bin/sh
# Flatpak launcher: the Workbench with the packaged authored recordings.
OPENUI_RECORDINGS_DIR="${OPENUI_RECORDINGS_DIR:-/app/share/openui-gtk/recordings}" exec /app/bin/openui-gtk-demo "$@"
