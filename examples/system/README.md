# system: read-only system inspector

A host library and a small GTK app that show live Linux system data through OpenUI Lang
programs rendered by `openui-gtk`.

- `register_tools(&view)` allowlists five tools: `system_overview`, `cpu_usage`, `memory`,
  `disks`, `processes`. Every tool is registered with
  `ToolOptions::default().queries_only().with_input_schema(..).with_timeout(5 s)`, so a
  `Mutation` that names one is refused (`tool-not-allowed`) and never runs.
- Data comes from `/proc` (`stat`, `meminfo`, `mounts`, `loadavg`, `uptime`, `cpuinfo`,
  `sys/kernel/*`, `[pid]/stat`) and `statvfs` for mounted block file systems. If something
  cannot be read the result says `available: false` with a `note`; numbers are never invented.
- `processes` reads only `/proc/[pid]/stat`: pid, command name (`comm`), state, threads,
  resident memory and CPU percent. It never reads command lines (`cmdline`) or environments.
- CPU percentages are deltas against the previous call, kept in the tool's own state (no
  sleep on the main thread). The first `cpu_usage` call reports the average since boot and
  sets `sinceBoot: true`; the first `processes` call reports CPU since each process started.
- `tool_descriptors()` returns `{name, description, inputSchema, outputSchema,
  annotations: {readOnlyHint: true}}` per tool for a model prompt.

## Programs

`PROGRAMS` holds three programs in `programs/*.oui`. They are hand-written, **authored
fixtures** (`PROVENANCE`), not model output:

| id | layout |
| --- | --- |
| `overview` | host header, a Grid of stat Cards with tone Badges (CPU, memory, load, swap), per-core cells via `@Each`; queries refresh every 2-30 s |
| `processes` | search `Input`, sort `SegmentedControl`, row-count `Slider`, `@Each` rows; the query re-runs as you type |
| `storage` | one Card per mounted block file system with a Box-based usage meter and a tone Badge by percent, plus RAM/swap for comparison |

## Run

```sh
source scripts/env.sh
cargo run -p system
cargo test -p system --lib
GSK_RENDERER=cairo dbus-run-session -- xvfb-run -a -s "-screen 0 1400x1100x24" cargo test -p system --test system_gtk
```

The GTK suite writes `artifacts/test-results/system-gtk.json` and
`artifacts/screenshots/system/<id>.png`.
