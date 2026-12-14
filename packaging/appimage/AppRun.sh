#!/bin/sh
# linuxdeploy AppRun hook: the Workbench finds the bundled recordings.
export OPENUI_RECORDINGS_DIR="${OPENUI_RECORDINGS_DIR:-$APPDIR/usr/share/openui-gtk/recordings}"
# The GTK plugin's hook (sourced before this one) sets GTK_THEME=Adwaita:<variant>, which
# overrides libadwaita's own stylesheet (bundled here); let libadwaita style the app.
unset GTK_THEME
