# Contributing

Thanks for looking. openui-gtk is a native GTK4 renderer for OpenUI Lang; contributions that
make it more correct, more native or better measured are welcome.

## Setup

```bash
./scripts/check-env.sh        # Rust >= 1.92, GTK >= 4.14, libadwaita >= 1.5, optional tools
./scripts/test-all.sh         # must pass before a pull request
```

Ubuntu 24.04 packages: `build-essential pkg-config libgtk-4-dev libadwaita-1-dev libssl-dev`,
plus `xvfb xauth dbus xdotool at-spi2-core gir1.2-atspi-2.0 python3-gi` for the GTK suites. Without root, see `scripts/check-env.sh`
(user-level -dev extraction picked up by `scripts/env.sh`).

## Rules

- **English** everywhere in the repository: code, identifiers, comments, docs, commit messages,
  UI text, test names, fixtures.
- **GTK 4.14 / libadwaita 1.5 feature levels at most** (`v4_14`, `v1_5`): Ubuntu 24.04 is the
  minimum supported system.
- **No web views, no HTML rendering, no executing model output** (no generated Rust, CSS or
  shell). Colors and sizes from a model become generated CSS classes from parsed numbers only.
- **Never edit pinned upstream files** (`specs/`, `tests/fixtures/upstream/`): hashes are
  checked by `fixture_hashes`. Local regressions go to `tests/fixtures/local/`.
- **Honest coverage**: an entry in `artifacts/coverage.json` is `full` only with the tests named
  in it; `partial` states the exact limitation. Regenerate with
  `cargo run -p openui-gtk-tests --bin spec-inventory` (`-- --check` in CI).
- **Public API** changes go through `docs/API.md`; anything incompatible needs a
  `docs/DECISIONS.md` entry.
- New behavior needs a test: unit tests for logic without GTK, a GTK suite under
  `crates/openui-gtk-tests/tests/` (run with `xvfb-run`) for widgets. Report results in
  `artifacts/test-results/` through the suite's `Report` helper.
- `cargo fmt`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, no new
  dependency with a non-permissive license (`python3 -I scripts/license-audit.py`), no secrets
  (`./scripts/secret-scan.sh`).
- Benchmarks: claim a speedup only against the same workload, machine and build profile
  (`./scripts/bench.sh`, docs/BENCH.md).

## Pull requests

Small, focused commits with a descriptive English message. Describe what changed, how it was
tested (exact commands and results) and anything left partial.
