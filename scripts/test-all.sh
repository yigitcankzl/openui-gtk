#!/usr/bin/env bash
# Runs every test suite, GTK ones under a headless X server.
#
#   ./scripts/test-all.sh
#
# Steps: fmt check, clippy (-D warnings), GTK-only and `adwaita` feature builds, unit tests,
# library function goldens,
# pinned conformance (L1 + runtime-only L2), fixture hash check, coverage ledger check, and the
# GTK GO gate and data-widget suite under xvfb-run (real widgets, Cairo renderer). Logs go to artifacts/test-results/.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cd "$root"
# shellcheck source=/dev/null
source "$here/env.sh"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
export GSK_RENDERER="${GSK_RENDERER:-cairo}"
out="$root/artifacts/test-results"
mkdir -p "$out"
run() { # name, command...
  local name="$1"; shift
  echo "==> $name: $*"
  if nice -n 10 "$@" >"$out/$name.log" 2>&1; then echo "    ok"; else echo "    FAILED (see artifacts/test-results/$name.log)"; tail -n 30 "$out/$name.log"; exit 1; fi
}
run fmt cargo fmt --all --check
run clippy cargo clippy --workspace --all-targets --locked -- -D warnings
run build-gtk-only cargo build -p openui-gtk --locked
run build-adwaita cargo build -p openui-gtk --features adwaita --locked
run build-workspace cargo build --workspace --all-targets --locked
run unit cargo test -p openui-gtk --lib --locked
run doctest cargo test -p openui-gtk --doc --locked
run functions-goldens cargo test -p openui-gtk --test functions_golden --locked
run conformance cargo test -p openui-gtk-tests --test conformance --locked
run fixture-hashes cargo test -p openui-gtk-tests --test fixture_hashes --locked
run coverage-ledger cargo run -p openui-gtk-tests --bin spec-inventory --locked -- --check
if command -v xvfb-run >/dev/null; then
  if command -v dbus-run-session >/dev/null; then
    run gtk-go-gate dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" cargo test -p openui-gtk-tests --test gtk_go_gate --locked
    run gtk-data-widgets dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" cargo test -p openui-gtk-tests --test gtk_data_widgets --locked
  else
    run gtk-go-gate xvfb-run -a -s "-screen 0 1280x800x24" cargo test -p openui-gtk-tests --test gtk_go_gate --locked
    run gtk-data-widgets xvfb-run -a -s "-screen 0 1280x800x24" cargo test -p openui-gtk-tests --test gtk_data_widgets --locked
  fi
else
  echo "==> gtk-go-gate, gtk-data-widgets: SKIPPED (xvfb-run not installed)"
fi
run doc cargo doc -p openui-gtk --no-deps --locked
echo "all suites passed"
