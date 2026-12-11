#!/usr/bin/env bash
# Runs every test suite, GTK ones under a headless X server.
#
#   ./scripts/test-all.sh
#
# Steps: fmt check, clippy (-D warnings), GTK-only and `adwaita` feature builds, unit tests,
# library function goldens,
# pinned conformance (L1 + runtime-only L2), fixture hash check, coverage ledger check, and the
# GTK suites under xvfb-run (real widgets, Cairo renderer), rustdoc, the secret scan and the
# license audit. Logs go to artifacts/test-results/.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cd "$root"
# shellcheck source=/dev/null
source "$here/env.sh"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
export GSK_RENDERER="${GSK_RENDERER:-cairo}"
# Results and screenshots go to this checkout even when the target dir is shared.
export OPENUI_REPO_ROOT="$root"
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
# GTK suites: the GO gate, the M1 layout suite, native L2 (real widgets), forms (signal level),
# the xdotool walkthrough (real X11 input), the forms gallery screenshots and the M3 data,
# media and drawing widgets (with screenshots), M5 security (limits, policies, seeded fuzz;
# under an 8 GB address-space cap so a decoder regression fails instead of exhausting RAM) and
# M5 accessibility (AT-SPI tree over the private D-Bus session, keyboard, contrast, capture
# matrix into artifacts/screenshots/a11y/).
gtk_suites=(gtk_go_gate gtk_layout gtk_l2_native gtk_forms gtk_walkthrough gtk_forms_gallery gtk_data_widgets gtk_security gtk_a11y)
if command -v xvfb-run >/dev/null; then
  session=()
  command -v dbus-run-session >/dev/null && session=(dbus-run-session --)
  for t in "${gtk_suites[@]}"; do
    cap=()
    [ "$t" = gtk_security ] && cap=(prlimit --as=8000000000 --)
    run "${t//_/-}" "${session[@]}" xvfb-run -a -s "-screen 0 1400x1100x24" "${cap[@]}" cargo test -p openui-gtk-tests --test "$t" --locked
  done
  # A throwaway host crate outside the workspace (path dependency only), built, run, deleted.
  run clean-host xvfb-run -a ./scripts/clean-host-smoke.sh
else
  echo "==> ${gtk_suites[*]} clean-host: SKIPPED (xvfb-run not installed)"
fi
run doc cargo doc -p openui-gtk --no-deps --locked
run secret-scan ./scripts/secret-scan.sh --history
run license-audit python3 -I scripts/license-audit.py
echo "all suites passed"
