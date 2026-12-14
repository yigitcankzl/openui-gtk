#!/usr/bin/env python3
"""Regenerates artifacts/evidence-manifest.json from what is on disk.

    python3 -I scripts/evidence-manifest.py          # write artifacts/evidence-manifest.json
    python3 -I scripts/evidence-manifest.py --check  # exit 1 if the file on disk is stale
    python3 -I scripts/evidence-manifest.py --card   # closing-card lines for the demo video

Every number in README.md, STATUS.md (Release Candidate section) and submission/ comes from
the `headline` block, and every headline entry names the file it was read from. Nothing is
typed in by hand: the inputs are git, the pinned spec files, artifacts/test-results/*.json,
the local test-all logs (artifacts/test-results/*.log, not committed), artifacts/coverage.json,
artifacts/benchmarks/*.json, artifacts/environment.json, artifacts/demo/ and dist/.
"""

import hashlib
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "artifacts", "evidence-manifest.json")


def path(*p):
    return os.path.join(ROOT, *p)


def load(*p):
    with open(path(*p), encoding="utf-8") as f:
        return json.load(f)


def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def tool_env():
    """PATH and PKG_CONFIG_PATH as scripts/env.sh sets them (user-level Rust and GTK -dev files)."""
    env = dict(os.environ)
    home = os.path.expanduser("~")
    cargo = os.path.join(home, ".cargo", "bin")
    if os.path.isdir(cargo):
        env["PATH"] = cargo + os.pathsep + env.get("PATH", "")
    dev = os.path.join(home, ".local", "gtkdev", "usr")
    if os.path.isdir(dev):
        extra = [os.path.join(dev, "lib", "x86_64-linux-gnu", "pkgconfig"), os.path.join(dev, "share", "pkgconfig")]
        env["PKG_CONFIG_PATH"] = os.pathsep.join(extra + [p for p in [env.get("PKG_CONFIG_PATH")] if p])
    return env


def run(*cmd):
    try:
        return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, check=True, env=tool_env()).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def build_info():
    # The last commit outside artifacts/, so committing this file does not make it stale.
    commit = run("git", "log", "-1", "--format=%H", "--", ".", ":!artifacts", ":!dist")
    # Generated outputs do not count as source changes.
    status = run("git", "status", "--porcelain", "--", ".", ":!artifacts", ":!dist") or ""
    return {
        "commit": commit,
        "commit_note": "last commit that changed anything outside artifacts/",
        "branch": run("git", "rev-parse", "--abbrev-ref", "HEAD"),
        "source_tree_dirty": bool(status.strip()),
        "workspace_version": re.search(r'^version = "([^"]+)"', open(path("Cargo.toml")).read(), re.M).group(1),
    }


def spec_info(coverage):
    spec = coverage["spec"]
    lang = path(spec["language"])
    lib = path(spec["library"])
    fixtures = path("tests", "fixtures", "upstream", "1.0")
    l1 = load("artifacts", "test-results", "conformance-l1.json")
    l2 = load("artifacts", "test-results", "conformance-l2-runtime-only.json")
    return {
        "upstream_repository": "https://github.com/thesysdev/openui",
        "upstream_commit": spec["upstream_commit"],
        "language_spec": spec["language"],
        "language_spec_sha256": sha256(lang),
        "language_spec_sha256_matches_ledger": sha256(lang) == spec["language_sha256"],
        "library_spec": spec["library"],
        "library_spec_sha256": sha256(lib),
        "library_spec_sha256_matches_ledger": sha256(lib) == spec["library_sha256"],
        "conformance_fixtures": os.path.relpath(fixtures, ROOT),
        "conformance_fixture_sums_sha256": sha256(path("tests", "fixtures", "upstream", "SHA256SUMS")),
        "conformance_cases": {"l1": l1["total"], "l2": l2["total"]},
    }


def lock_version(name):
    lock = open(path("Cargo.lock")).read()
    m = re.search(r'\[\[package\]\]\nname = "%s"\nversion = "([^"]+)"' % re.escape(name), lock)
    return m.group(1) if m else None


def runtime_info():
    patches = open(path("crates", "openui-gtk-lang", "PATCHES.md")).read()
    return {
        "parser_runtime": "crates/openui-gtk-lang (openui-gtk-lang 0.2.0: openui-lang 0.1.1 with additive patches)",
        "vendor_patches": re.findall(r"^#+\s*(\d{4}[^\n]*)", patches, re.M),
        "crates": {n: lock_version(n) for n in ("gtk4", "libadwaita", "pulldown-cmark", "pangocairo", "rusqlite")},
        "rustc": run("rustc", "--version"),
        "system_gtk4": run("pkg-config", "--modversion", "gtk4"),
        "system_libadwaita": run("pkg-config", "--modversion", "libadwaita-1"),
    }


CARGO_RESULT = re.compile(r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored")
# test-all.sh step name -> what it runs (the step's log is artifacts/test-results/<step>.log).
TEST_ALL_STEPS = [
    "fmt", "clippy", "build-gtk-only", "build-adwaita", "build-live", "build-workspace", "unit", "doctest",
    "functions-goldens", "prompt-goldens", "transport-live", "inventory-db", "triage-db", "system-unit", "export-unit", "mcp-protocol", "stream-fixtures",
    "conformance", "differential", "differential-prefixes", "bench-workloads", "fixture-hashes", "coverage-ledger", "gtk-go-gate",
    "gtk-layout", "gtk-l2-native", "gtk-forms", "gtk-walkthrough", "gtk-forms-gallery", "gtk-data-widgets",
    "gtk-stream", "gtk-security", "gtk-a11y", "gtk-default-library", "gtk-proof", "inventory_gtk", "system_gtk", "custom_gtk", "workbench_gtk", "runner_gtk", "export_gtk", "mcp_gtk", "triage_gtk",
    "clean-host", "doc", "secret-scan", "license-audit",
]


def test_all_logs():
    """Per-step cargo totals from the last local ./scripts/test-all.sh run (logs are not committed)."""
    steps = {}
    for step in TEST_ALL_STEPS:
        p = path("artifacts", "test-results", step + ".log")
        if not os.path.exists(p):
            steps[step] = None
            continue
        text = open(p, encoding="utf-8", errors="replace").read()
        found = CARGO_RESULT.findall(text)
        entry = {"log": os.path.relpath(p, ROOT)}
        if found:
            entry["passed"] = sum(int(a) for a, _, _ in found)
            entry["failed"] = sum(int(b) for _, b, _ in found)
            entry["ignored"] = sum(int(c) for _, _, c in found)
        steps[step] = entry
    return steps


def result_files():
    out = {}
    d = path("artifacts", "test-results")
    for name in sorted(os.listdir(d)):
        if not name.endswith(".json"):
            continue
        r = load("artifacts", "test-results", name)
        keep = {k: r[k] for k in ("suite", "total", "passed", "failed", "skipped", "runs", "failures") if k in r}
        if "totals" in r:
            keep["totals"] = r["totals"]
        out["artifacts/test-results/" + name] = keep
    return out


def coverage_info(coverage):
    counts = {}
    for k in ("components", "library_functions", "library_actions", "builtin_functions", "builtin_actions", "reserved_forms"):
        c = {}
        for e in coverage[k]:
            c[e["status"]] = c.get(e["status"], 0) + 1
        counts[k] = {"total": len(coverage[k]), **c}
    props = [p for comp in coverage["components"] for p in comp["props"]]
    c = {}
    for p in props:
        c[p["status"]] = c.get(p["status"], 0) + 1
    counts["component_props"] = {"total": len(props), **c}
    return {
        "source": "artifacts/coverage.json",
        "regenerate": "cargo run -p openui-gtk-tests --bin spec-inventory (check: -- --check)",
        "ledger_status_counts": coverage["summary"]["status_counts"],
        "by_kind": counts,
        "not_full_components": {e["name"]: e["status"] for e in coverage["components"] if e["status"] != "full"},
    }


def bench_pick(results, workload, mode, replay):
    for r in results:
        if r["workload"] == workload and r["mode"] == mode and r["replay"] == replay:
            return r
    return None


def bench_info(*sub):
    gtk = load("artifacts", "benchmarks", *sub, "gtk-replay.json")
    parser = load("artifacts", "benchmarks", *sub, "parser.json")
    base = "/".join(("artifacts/benchmarks",) + sub)
    rows = {}
    for w in ("flat-200", "nested-200", "form-198", "table-like-200", "chart-like-200"):
        for mode in ("keyed", "rebuild-all"):
            for replay in ("burst", "60tps"):
                r = bench_pick(gtk["results"], w, mode, replay)
                if r:
                    rows[f"{w}/{mode}/{replay}"] = {
                        "apply_p95_ms": r["apply_ms"]["p95"],
                        "flush_p95_ms": r["flush_ms"]["p95"],
                        "missed_frames": r["missed_frames"],
                        "edit_apply_p50_ms": r["edit_apply_ms"]["p50"],
                    }
    return {
        "source": [f"{base}/gtk-replay.json", f"{base}/parser.json", "docs/BENCH.md"],
        "label": gtk.get("label"),
        "commit": (gtk.get("machine") or {}).get("commit"),
        "machine": gtk.get("machine"),
        "display": gtk.get("gtk"),
        "parser_label": parser.get("label"),
        "gtk_200_statements": rows,
    }


def media_info():
    def listing(*d):
        base = path(*d)
        if not os.path.isdir(base):
            return []
        files = []
        for dirpath, _, names in os.walk(base):
            for n in sorted(names):
                if n.endswith((".png", ".gif", ".mp4")):
                    p = os.path.join(dirpath, n)
                    files.append({"path": os.path.relpath(p, ROOT), "bytes": os.path.getsize(p), "sha256": sha256(p)})
        return sorted(files, key=lambda f: f["path"])

    shots = listing("artifacts", "screenshots")
    shots = [s for s in shots if "/system/" not in s["path"]]  # local process names, not committed
    demo = listing("artifacts", "demo")
    video = next((f for f in demo if f["path"].endswith(".mp4")), None)
    if video:
        dur = run("ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", video["path"])
        size = run("ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height",
                   "-of", "csv=p=0", video["path"])
        audio = run("ffprobe", "-v", "error", "-select_streams", "a", "-show_entries", "stream=index", "-of", "csv=p=0",
                    video["path"])
        video["duration_s"] = round(float(dur), 1) if dur else None
        video["resolution"] = size.replace(",", "x") if size else None
        video["audio_streams"] = len(audio.split()) if audio else 0
        video["committed_to_git"] = video["bytes"] <= 20_000_000
    return {"screenshots": {"count": len(shots), "files": shots}, "demo": demo, "video": video}


def dist_info():
    sums = path("dist", "SHA256SUMS")
    if not os.path.exists(sums):
        return {"built": False, "how": "./scripts/package.sh"}
    files = []
    for line in open(sums):
        digest, name = line.split(maxsplit=1)
        name = name.strip().lstrip("*")
        p = path("dist", name)
        files.append({"file": "dist/" + name, "sha256": digest, "verified": os.path.exists(p) and sha256(p) == digest,
                      "bytes": os.path.getsize(p) if os.path.exists(p) else None})
    meta = path("dist", "BUILD-INFO.json")
    return {"built": True, "files": files, "build_info": json.load(open(meta)) if os.path.exists(meta) else None}


def frame_cost(statements):
    """p50/p95 update (flush) ms per workload of about `statements` statements."""
    out = {}
    for r in load("artifacts", "benchmarks", "frame-cost.json")["results"]:
        if abs(r["statements"] - statements) <= 4:
            out[r["shape"]] = {"p50": r["flush_ms"]["p50"], "p95": r["flush_ms"]["p95"]}
    return out


def headline(cov, tests, bench):
    l1 = load("artifacts", "test-results", "conformance-l1.json")
    l2rt = load("artifacts", "test-results", "conformance-l2-runtime-only.json")
    l2n = load("artifacts", "test-results", "conformance-l2-native.json")
    fuzz = load("artifacts", "test-results", "stream-fuzz.json")
    diff = load("artifacts", "test-results", "differential-upstream.json")["totals"]
    fn = load("artifacts", "test-results", "functions-goldens.json")
    c = cov["by_kind"]
    g = bench["gtk_200_statements"]
    gtk_suites = {k: v for k, v in tests.items() if os.path.basename(k).startswith(("gtk-", "inventory-gtk", "system-gtk", "custom-component-gtk", "workbench-gtk", "triage-gtk", "runner-gtk", "export-gtk", "mcp-gtk", "conformance-l2-native"))}
    return {
        "conformance_l1": {"value": f"{l1['passed']}/{l1['total']}", "source": "artifacts/test-results/conformance-l1.json"},
        "conformance_l2_runtime": {"value": f"{l2rt['passed']}/{l2rt['total']}", "source": "artifacts/test-results/conformance-l2-runtime-only.json"},
        "conformance_l2_native": {"value": f"{l2n['extra']['passed']}/{l2n['extra']['total']}",
                                  "note": f"{l2n['passed']} checks incl. the suite-size check and a negative control, {l2n['failed']} failed",
                                  "source": "artifacts/test-results/conformance-l2-native.json"},
        "components": {"value": c["components"], "source": "artifacts/coverage.json"},
        "component_props": {"value": c["component_props"], "source": "artifacts/coverage.json"},
        "library_functions": {"value": c["library_functions"], "source": "artifacts/coverage.json"},
        "builtin_functions": {"value": c["builtin_functions"], "source": "artifacts/coverage.json"},
        "builtin_actions": {"value": c["builtin_actions"], "source": "artifacts/coverage.json"},
        "reserved_forms": {"value": c["reserved_forms"], "source": "artifacts/coverage.json"},
        "function_goldens": {"value": {"total": fn["total"], "passed": fn["passed"], "known_deviations": fn["failed"],
                                       "skipped": len(fn["skipped_lone_surrogate"])},
                             "source": "artifacts/test-results/functions-goldens.json"},
        "stream_fuzz": {"value": {"runs": fuzz["runs"], "failures": fuzz["failures"], "renders_checked": fuzz["renders_checked"]},
                        "source": "artifacts/test-results/stream-fuzz.json"},
        "differential": {"value": diff, "source": "artifacts/test-results/differential-upstream.json"},
        "differential_every_prefix": {"value": load("artifacts", "test-results", "differential-prefixes.json")["totals"],
                                      "source": "artifacts/test-results/differential-prefixes.json"},
        "frame_cost_900": {"value": frame_cost(900), "source": "artifacts/benchmarks/frame-cost.json"},
        "atspi_and_typing": {"value": {k: load("artifacts", "test-results", "gtk-proof.json")["extra"][k] for k in ("atspi", "typing")},
                             "source": "artifacts/test-results/gtk-proof.json"},
        "gtk_suites": {"value": {k: {"passed": v.get("passed"), "failed": v.get("failed")} for k, v in gtk_suites.items()},
                       "source": "artifacts/test-results/*.json"},
        "bench_flat200_burst_p95_apply_ms": {"value": {"keyed": g["flat-200/keyed/burst"]["apply_p95_ms"],
                                                       "rebuild_all": g["flat-200/rebuild-all/burst"]["apply_p95_ms"]},
                                             "source": "artifacts/benchmarks/gtk-replay.json"},
        "bench_flat200_60tps": {"value": {"keyed_p95_apply_ms": g["flat-200/keyed/60tps"]["apply_p95_ms"],
                                          "keyed_missed_frames": g["flat-200/keyed/60tps"]["missed_frames"],
                                          "rebuild_all_missed_frames": g["flat-200/rebuild-all/60tps"]["missed_frames"]},
                                "source": "artifacts/benchmarks/gtk-replay.json"},
        "bench_form198_60tps": {"value": {"keyed_p95_apply_ms": g["form-198/keyed/60tps"]["apply_p95_ms"],
                                          "keyed_missed_frames": g["form-198/keyed/60tps"]["missed_frames"],
                                          "rebuild_all_missed_frames": g["form-198/rebuild-all/60tps"]["missed_frames"]},
                                "source": "artifacts/benchmarks/gtk-replay.json"},
    }


def blockers():
    return [
        {"task": "Live model evaluation (T6.9) and a live demo", "reason": "no authorization or budget for model calls; Live tab tested only against local mock SSE servers",
         "reproduce": "OPENUI_MODEL=... OPENAI_BASE_URL=... OPENAI_API_KEY=... cargo run -p openui-gtk-demo (see docs/EVALS.md)"},
        {"task": "crates.io publish", "reason": "vendored, patched openui-lang; spec file outside the crate (docs/LIMITATIONS.md)",
         "reproduce": "cargo package -p openui-gtk --locked"},
        {"task": "Remote CI run", "reason": "the repository has no remote yet", "reproduce": ".github/workflows/ci.yml"},
        {"task": "Orca screen reader session", "reason": "headless machine without audio (docs/ACCESSIBILITY.md checklist)", "reproduce": "manual"},
        {"task": "Flatpak build", "reason": "needs flatpak-builder, the GNOME runtime/SDK download and network (manifest only, packaging/)",
         "reproduce": "flatpak-builder --user build packaging/flatpak/dev.openui.gtk.Workbench.yml"},
        {"task": "Public repository, video upload, social post, Burn The Chat submission", "reason": "external accounts; user steps",
         "reproduce": "submission/SUBMISSION_CHECKLIST.md"},
    ]


def manifest():
    coverage = load("artifacts", "coverage.json")
    tests = result_files()
    cov = coverage_info(coverage)
    bench = bench_info()
    env = load("artifacts", "environment.json")
    return {
        "schema": "openui-gtk-evidence/1",
        "generated_by": "python3 -I scripts/evidence-manifest.py",
        "project": {"name": "openui-gtk", "license": "MIT",
                    "slogan": "Stream AI-generated interfaces directly into native GTK4 applications. No browser, no WebView, just GTK."},
        "build": build_info(),
        "spec": spec_info(coverage),
        "runtime": runtime_info(),
        "environment": env,
        "headline": headline(cov, tests, bench),
        "test_commands": {
            "all": "./scripts/test-all.sh",
            "fuzz": "./scripts/fuzz.sh",
            "bench": "./scripts/bench.sh",
            "package": "./scripts/package.sh",
            "capture": "./scripts/capture-demo.sh",
        },
        "test_all_last_local_run": test_all_logs(),
        "test_result_files": tests,
        "coverage": cov,
        "benchmarks": bench,
        # Same bench re-run on the release candidate; the headline above stays the M4 run.
        "benchmarks_rc": bench_info("rc-0.1.0") if os.path.exists(os.path.join(ROOT, "artifacts/benchmarks/rc-0.1.0/gtk-replay.json")) else None,
        "media": media_info(),
        "dist": dist_info(),
        "blockers": blockers(),
    }


def card(m):
    h = m["headline"]
    comp = h["components"]["value"]
    props = h["component_props"]["value"]
    fz = h["stream_fuzz"]["value"]
    b = h["bench_flat200_burst_p95_apply_ms"]["value"]
    s60 = h["bench_flat200_60tps"]["value"]
    gtk = h["gtk_suites"]["value"]
    gtk_checks = sum(v["passed"] or 0 for v in gtk.values())
    gtk_failed = sum(v["failed"] or 0 for v in gtk.values())
    repo = os.environ.get("REPO_URL", "github.com/yigitcankzl/openui-gtk")
    lines = [
        "Measured, not claimed",
        f"Conformance  {h['conformance_l1']['value']} L1 fixtures  ·  {h['conformance_l2_native']['value']} L2 through real GTK widgets",
        f"Spec coverage  {comp.get('full', 0)} of {comp['total']} components full  ·  {props.get('full', 0)} of {props['total']} props full",
        f"GTK suites  {len(gtk)} suites, real widgets under Xvfb  ·  {gtk_checks:,} checks  ·  {gtk_failed} failed",
        f"Streaming fuzz  {fz['runs']:,} seeded runs  ·  {fz['failures']} failures  ·  {fz['renders_checked']:,} renders checked",
        f"Keyed reconcile  p95 apply {b['keyed']:.2f} ms vs {b['rebuild_all']:.2f} ms rebuild-all (200 statements, M4 bench, Xvfb)",
        f"At 60 tokens/s  {s60['keyed_missed_frames']} missed frames keyed vs {s60['rebuild_all_missed_frames']:,} rebuild-all",
        "Offline replay of authored fixtures  ·  no live model call was made",
        repo,
    ]
    return "\n".join(lines)


def main():
    m = manifest()
    if "--card" in sys.argv:
        print(card(m))
        return 0
    text = json.dumps(m, indent=2, ensure_ascii=False) + "\n"
    if "--check" in sys.argv:
        old = open(OUT, encoding="utf-8").read() if os.path.exists(OUT) else ""
        if old != text:
            print("artifacts/evidence-manifest.json is stale: run python3 -I scripts/evidence-manifest.py")
            return 1
        print("evidence manifest up to date")
        return 0
    with open(OUT, "w", encoding="utf-8") as f:
        f.write(text)
    print("wrote artifacts/evidence-manifest.json")
    return 0


if __name__ == "__main__":
    sys.exit(main())
