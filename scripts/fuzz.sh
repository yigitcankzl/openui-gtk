#!/usr/bin/env bash
# Full seeded stream fuzz (headless: the SDK's adapter and render tree, no GTK).
#
#   ./scripts/fuzz.sh            # 72 seeds per program: 141 programs -> 10,152 runs
#   SEEDS=200 ./scripts/fuzz.sh  # more
#
# Writes artifacts/test-results/stream-fuzz.json. The fast variant (12 seeds per program)
# runs in scripts/test-all.sh; the GTK-integrated subset is the `gtk_stream` suite.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
cd "$root"
# shellcheck source=/dev/null
source "$here/env.sh"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
mkdir -p artifacts/test-results
OPENUI_FUZZ_SEEDS="${SEEDS:-72}" OPENUI_FUZZ_REPORT="$root/artifacts/test-results/stream-fuzz.json" \
  nice -n 10 cargo test -p openui-gtk --lib --locked stream_fuzz::stream_fuzz -- --nocapture
