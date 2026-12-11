#!/usr/bin/env python3
"""License audit of every crate in the build graph (from `cargo metadata`, offline).

    python3 -I scripts/license-audit.py            # write artifacts/licenses.json, check
    python3 -I scripts/license-audit.py --notices  # also print the THIRD_PARTY_NOTICES table

Every license expression must be satisfiable with the allowlist below (permissive licenses
compatible with this MIT project). Exit 1 when a crate has no license or only disallowed ones.
"""
import json
import os
import re
import subprocess
import sys

ALLOWED = {
    "MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause",
    "ISC", "Zlib", "Unicode-3.0", "Unicode-DFS-2016", "0BSD", "CC0-1.0", "Unlicense", "BSL-1.0",
    "MPL-2.0",
}
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def satisfiable(expr):
    """True when the SPDX expression can be met with allowed licenses (OR picks one)."""
    expr = expr.replace("/", " OR ")
    for alternative in re.split(r"\s+OR\s+", expr):
        alternative = alternative.strip("() ")
        parts = [p.strip("() ") for p in re.split(r"\s+AND\s+", alternative)]
        if all(p in ALLOWED for p in parts):
            return True
    return False


def main():
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked", "--offline",
             "--filter-platform", "x86_64-unknown-linux-gnu"],
            cwd=ROOT,
        )
    )
    workspace = set(meta["workspace_members"])
    resolved = {n["id"] for n in meta["resolve"]["nodes"]}
    rows, bad = [], []
    for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
        if p["id"] not in resolved:
            continue
        local = p["id"] in workspace
        lic = p.get("license") or ("(file) " + p["license_file"] if p.get("license_file") else "")
        ok = local or bool(lic) and satisfiable(lic)
        rows.append({"name": p["name"], "version": p["version"], "license": lic, "workspace": local,
                     "repository": p.get("repository") or "", "allowed": ok})
        if not ok:
            bad.append(f'{p["name"]} {p["version"]}: {lic or "no license"}')
    out = os.path.join(ROOT, "artifacts", "licenses.json")
    with open(out, "w") as f:
        json.dump({"allowed": sorted(ALLOWED), "crates": rows, "problems": bad}, f, indent=1)
        f.write("\n")
    third = [r for r in rows if not r["workspace"]]
    counts = {}
    for r in third:
        counts[r["license"]] = counts.get(r["license"], 0) + 1
    print(f"license audit: {len(third)} third-party crates, {len(bad)} problems")
    for lic, n in sorted(counts.items(), key=lambda x: -x[1]):
        print(f"  {n:4} {lic}")
    if "--notices" in sys.argv:
        for r in third:
            print(f'   {r["name"]} {r["version"]} — {r["license"]}')
    for b in bad:
        print("PROBLEM", b)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
