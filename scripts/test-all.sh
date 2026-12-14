#!/usr/bin/env bash
# Runs every test suite, GTK ones under a headless X server.
#
#   ./scripts/test-all.sh
#
# Steps: fmt check, clippy (-D warnings), GTK-only and `adwaita` feature builds, unit tests
# (including the fast stream fuzz: 12 seeds per program, ~1,700 runs; the full 10,000-run
# fuzz is scripts/fuzz.sh), library function goldens, pinned conformance (L1 + runtime-only
# L2), the differential test against the pinned upstream reference, fixture hash check,
# coverage ledger check, bench workload checks, the export formats (.oui, tool discovery, the
# Rust app generator's escaping checked by rustc), and the GTK suites under xvfb-run (real
# widgets, Cairo renderer; including Export and use: runner, round trip, generated apps built
# offline against this checkout), the clean-host smoke test, rustdoc, the secret scan and the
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
# TEST_WRAP="cmd args": each step runs as `cmd args STEP...` (for example a job-slot or flock
# wrapper), so a shared machine can interleave other heavy jobs between steps.
read -r -a lock <<<"${TEST_WRAP:-}"
run() { # name, command...
  local name="$1"; shift
  echo "==> $name: $*"
  if "${lock[@]}" nice -n 10 "$@" >"$out/$name.log" 2>&1; then echo "    ok"; else echo "    FAILED (see artifacts/test-results/$name.log)"; tail -n 30 "$out/$name.log"; exit 1; fi
}
run fmt cargo fmt --all --check
run clippy cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
run build-gtk-only cargo build -p openui-gtk --locked
run build-adwaita cargo build -p openui-gtk --features adwaita --locked
run build-live cargo build -p openui-gtk --features live --locked
run build-workspace cargo build --workspace --all-targets --locked
run unit cargo test -p openui-gtk --features live --lib --locked
run doctest cargo test -p openui-gtk --doc --locked
run functions-goldens cargo test -p openui-gtk --test functions_golden --locked
run prompt-goldens cargo test -p openui-gtk --test prompt_golden --locked
# Live transport against local mock SSE servers (no real model call).
run transport-live cargo test -p openui-gtk --features live --test transport_live --locked
run inventory-db cargo test -p inventory --test inventory_db --locked
run triage-db cargo test -p triage --test triage_db --locked
run sales-db cargo test -p sales --lib --test sales_db --locked
run system-unit cargo test -p system --lib --locked
# Export and use without GTK: .oui round trips, tool discovery on every recording, escaping.
run export-unit cargo test -p openui-gtk-run --lib --test export_unit --locked
# The MCP client (stdio JSON-RPC) against a scripted fake server: handshake, errors, malformed
# lines, crash mid-call, timeout and cancellation, size limit, environment allowlist, the
# --mcp bridge plan.
run mcp-protocol cargo test -p openui-gtk-run --test mcp_protocol --locked
run stream-fixtures cargo test -p openui-gtk --lib --locked stream_fuzz::stream_fixture_expectations
run conformance cargo test -p openui-gtk-tests --test conformance --locked
run differential cargo test -p openui-gtk-tests --test differential --locked
# Every prefix of every corpus program (fixtures, gallery, local streaming, recordings) against
# the hashed upstream reference: about 110k states.
run differential-prefixes cargo test -p openui-gtk-tests --test differential_prefixes --locked
run bench-workloads cargo test -p openui-gtk-bench --locked
run fixture-hashes cargo test -p openui-gtk-tests --test fixture_hashes --locked
run coverage-ledger cargo run -p openui-gtk-tests --bin spec-inventory --locked -- --check
run demo-gate python3 -I packaging/demo-live/gate/test_gate.py
# GTK suites: the GO gate, the M1 layout suite, native L2 (real widgets), forms (signal level),
# the xdotool walkthrough (real X11 input), the forms gallery screenshots, the M3 data,
# media and drawing widgets (with screenshots), the M4 streaming suite (scheduler,
# reconcile, preservation, 2,000-statement stress, GTK fuzz subset, lifecycle), native motion
# (enter, count-up, slide, reduced motion, focus/caret/scroll, leaks), M5 security
# (limits, policies, seeded fuzz; under an 8 GB address-space cap so a decoder regression
# fails instead of exhausting RAM) and M5 accessibility (AT-SPI tree over the private D-Bus
# session, keyboard, contrast, capture matrix into artifacts/screenshots/a11y/).
gtk_suites=(gtk_go_gate gtk_layout gtk_l2_native gtk_forms gtk_walkthrough gtk_forms_gallery gtk_data_widgets gtk_stream gtk_motion gtk_security gtk_a11y gtk_default_library gtk_proof)
if command -v xvfb-run >/dev/null; then
  session=()
  command -v dbus-run-session >/dev/null && session=(dbus-run-session --)
  for t in "${gtk_suites[@]}"; do
    cap=()
    [ "$t" = gtk_security ] && cap=(prlimit --as=8000000000 --)
    run "${t//_/-}" "${session[@]}" xvfb-run -a -s "-screen 0 1400x1100x24" "${cap[@]}" cargo test -p openui-gtk-tests --test "$t" --locked
  done
  # Example hosts and the Workbench (replay, inspector, live stream from a mock server), the
  # runner (missing-tool diagnostics, --desktop into a temp XDG dir) and Export and use (every
  # recording exported and reopened by openui-gtk-run with equal render trees; generated Cargo
  # projects built with --offline into this target dir and run; needs build-workspace above),
  # and --mcp against the real inventory-mcp server (needs its binary from build-workspace).
  for pt in inventory:inventory_gtk system:system_gtk custom-component:custom_gtk openui-gtk-demo:workbench_gtk \
    openui-gtk-run:runner_gtk openui-gtk-demo:export_gtk openui-gtk-run:mcp_gtk; do
    run "${pt#*:}" "${session[@]}" xvfb-run -a -s "-screen 0 1600x1000x24" cargo test -p "${pt%%:*}" --test "${pt#*:}" --locked
  done
  # The third host (issue triage); a taller screen so the full-page screenshots fit.
  run triage_gtk "${session[@]}" xvfb-run -a -s "-screen 0 1600x1600x24" cargo test -p triage --test triage_gtk --locked
  # The hero sales dashboard and incident board: real DB before/after, Acknowledge writes,
  # sales-mcp served over stdio.
  run sales_gtk "${session[@]}" xvfb-run -a -s "-screen 0 1600x1600x24" cargo test -p sales --test sales_gtk --locked
  # A throwaway host crate outside the workspace (path dependency only), built, run, deleted.
  run clean-host xvfb-run -a ./scripts/clean-host-smoke.sh
else
  echo "==> ${gtk_suites[*]}, the example/Workbench GTK suites and clean-host: SKIPPED (xvfb-run not installed)"
fi
# Same flags as CI: broken or private intra-doc links are errors.
run doc env RUSTDOCFLAGS="-D warnings" cargo doc -p openui-gtk --no-deps --locked
run secret-scan ./scripts/secret-scan.sh --history
run license-audit python3 -I scripts/license-audit.py
# Committed results must not carry this machine's paths: repo root -> ".", $HOME -> "~".
run sanitize-results sed -i -e "s#$root/#./#g" -e "s#$root#.#g" -e "s#$HOME#~#g" artifacts/test-results/*.json
echo "all suites passed"
