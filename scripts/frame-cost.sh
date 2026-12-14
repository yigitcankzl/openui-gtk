#!/usr/bin/env bash
# The frame-cost table (README, docs/BENCH.md "Frame cost"): the cost of one update at 200,
# 900 and 2,000 statements, keyed SDK as shipped, in a real GTK window (Xvfb when headless).
#
#   ./scripts/frame-cost.sh                 # writes artifacts/benchmarks/frame-cost.{json,md}
#   REPEATS=5 ./scripts/frame-cost.sh
#
# Release build of openui-gtk-bench; `cargo clean --release` afterwards unless KEEP_RELEASE=1.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cd "$root"
# shellcheck source=/dev/null
source "$here/env.sh"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
export GSK_RENDERER="${GSK_RENDERER:-cairo}"
out="$root/artifacts/benchmarks"
mkdir -p "$out"
commit="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
dirty="$(git status --porcelain -- crates benches 2>/dev/null | head -c1)"
export BENCH_COMMIT="$commit${dirty:+-dirty}"
nice -n 10 cargo build --release --locked -p openui-gtk-bench --bin bench-gtk
BENCH_DISPLAY_LABEL="headless: Xvfb (no compositor, no vsync), GSK ${GSK_RENDERER}" \
  nice -n 10 dbus-run-session -- xvfb-run -a -s "-screen 0 1280x1100x24" \
  "$root/target/release/bench-gtk" --frame-cost --repeats "${REPEATS:-3}" --out "$out"
if [ -z "${KEEP_RELEASE:-}" ]; then
  cargo clean --release
fi
