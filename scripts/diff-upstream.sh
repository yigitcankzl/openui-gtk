#!/usr/bin/env bash
# Regenerates tests/fixtures/local/differential/upstream-canonical.json, the upstream side of the
# differential test (crates/openui-gtk-tests/tests/differential.rs).
#
#   scripts/diff-upstream.sh            # clone, build, generate, delete the clone
#   KEEP=1 scripts/diff-upstream.sh     # keep the clone in $DIR for another run
#   DIR=/tmp/other scripts/diff-upstream.sh
#
# Steps: clone thesysdev/openui at the commit pinned in UPSTREAM.md into $DIR (default
# /tmp/m4-upstream), install only what @openuidev/intelligent-ui-library needs (pnpm 10.33.0,
# --frozen-lockfile, no install scripts), build observability, lang-core, react-lang,
# react-components and libraries/intelligent-ui, then run scripts/diff-upstream.cjs, which writes
# the canonical summaries (see its header for the corpus and the split patterns). Needs Node
# (the committed file was written with v24.22.2) and network access for the clone and install.
# It also writes upstream-prefixes.json (every prefix of every corpus program, hashed; see the
# end of diff-upstream.cjs). Then check with:
#   cargo test -p openui-gtk-tests --test differential --test differential_prefixes --locked
set -euo pipefail

COMMIT=1d57534909714a1006ad5614444a6bfb3532dc1d
DIR=${DIR:-/tmp/m4-upstream}
PNPM="npx -y pnpm@10.33.0"
REPO=$(cd "$(dirname "$0")/.." && pwd)
OUT="$REPO/tests/fixtures/local/differential/upstream-canonical.json"
PREFIXES="$REPO/tests/fixtures/local/differential/upstream-prefixes.json"

cleanup() {
  if [ "${KEEP:-0}" != "1" ]; then rm -rf "$DIR"; fi
}
trap cleanup EXIT

if [ ! -d "$DIR/.git" ]; then
  git clone -q https://github.com/thesysdev/openui "$DIR"
fi
git -C "$DIR" checkout -q "$COMMIT"
test "$(git -C "$DIR" rev-parse HEAD)" = "$COMMIT"

if [ ! -f "$DIR/packages/libraries/intelligent-ui/dist/index.cjs" ]; then
  (cd "$DIR" && nice -n 10 $PNPM install --frozen-lockfile --ignore-scripts \
    --filter "@openuidev/intelligent-ui-library...")
  for p in observability lang-core react-lang react-components libraries/intelligent-ui; do
    (cd "$DIR/packages/$p" && nice -n 10 $PNPM run build)
  done
fi

nice -n 10 node "$REPO/scripts/diff-upstream.cjs" "$DIR" "$OUT" "$PREFIXES"
