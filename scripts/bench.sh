#!/usr/bin/env bash
# Benchmarks (release build), results in artifacts/benchmarks/ (JSON + CSV), summarized by
# hand in docs/BENCH.md.
#
#   ./scripts/bench.sh            # parser (headless) + GTK replay (real window; Xvfb when headless)
#   ONLY=parser ./scripts/bench.sh
#   ONLY=gtk REPEATS=3 ./scripts/bench.sh
#   BENCH_OUT=artifacts/benchmarks/rc-0.1.0 ./scripts/bench.sh   # another output directory
#
# The release target is removed afterwards (`cargo clean --release`) unless KEEP_RELEASE=1:
# the build machine is short on disk.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cd "$root"
# shellcheck source=/dev/null
source "$here/env.sh"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
export GSK_RENDERER="${GSK_RENDERER:-cairo}"
out="${BENCH_OUT:-$root/artifacts/benchmarks}"
case "$out" in /*) ;; *) out="$root/$out" ;; esac
mkdir -p "$out"
commit="$(git -C "$root" rev-parse --short HEAD 2>/dev/null || echo unknown)"
dirty="$(git -C "$root" status --porcelain -- crates vendor benches 2>/dev/null | head -c1)"
export BENCH_COMMIT="$commit${dirty:+-dirty}"
repeats="${REPEATS:-3}"
nice -n 10 cargo build --release --locked -p openui-gtk-bench --bins
if [ "${ONLY:-}" != "gtk" ]; then
  echo "==> parser (headless, no GTK)"
  nice -n 10 "$root/target/release/bench-parser" --repeats "$repeats" --out "$out"
fi
if [ "${ONLY:-}" != "parser" ]; then
  echo "==> GTK replay (real window)"
  if [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ] && [ -z "${FORCE_XVFB:-}" ]; then
    BENCH_DISPLAY_LABEL="desktop session (${XDG_SESSION_TYPE:-unknown}), GSK ${GSK_RENDERER}" \
      nice -n 10 "$root/target/release/bench-gtk" --repeats "$repeats" --out "$out"
  else
    BENCH_DISPLAY_LABEL="headless: Xvfb (no compositor, no vsync), GSK ${GSK_RENDERER}" \
      nice -n 10 dbus-run-session -- xvfb-run -a -s "-screen 0 1280x1100x24" \
      "$root/target/release/bench-gtk" --repeats "$repeats" --out "$out"
  fi
fi
if [ -z "${KEEP_RELEASE:-}" ]; then
  cargo clean --release
fi
echo "results in $out (commit $BENCH_COMMIT)"
