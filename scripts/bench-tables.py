#!/usr/bin/env python3
"""Prints the Markdown tables of docs/BENCH.md from artifacts/benchmarks/*.json.

    python3 -I scripts/bench-tables.py [artifacts/benchmarks]
"""
import json
import sys
from pathlib import Path

d = Path(sys.argv[1] if len(sys.argv) > 1 else "artifacts/benchmarks")


def f(x, nd=2):
    if x is None:
        return "-"
    if isinstance(x, (int, float)):
        if x != x:  # NaN
            return "-"
        return f"{x:.{nd}f}"
    return str(x)


p = d / "parser.json"
if p.exists():
    r = json.loads(p.read_text())
    print("### Vendored parser, headless (no GTK)\n")
    print("| workload | bytes | tokens | batch parse+eval+tree ms | build share of one parse ms | one more token at the end ms (parse / runtime / tree) | whole stream, 1 parse per token ms | 1 parse per 16 tokens ms | 1 parse per line ms |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
    for w in r["results"]:
        b = w["batch_ms"]
        end = w["token_cost_by_position_ms"][-1]
        tot = w["stream_total_ms_4b"]
        print(
            f"| {w['workload']} | {w['bytes']} | {w['chunks_4b']} | "
            f"{f(b['parse'] + b['eval_set_program'] + b['tree'])} | {f(w['full_buffer_parse_breakdown_ms']['build'])} | "
            f"{f(end['parse'], 3)} / {f(end['eval_set_program'], 3)} / {f(end['tree'], 3)} | "
            f"{f(tot['p50'] if tot else None, 0)} | {f(w['stream_total_ms_16_tokens_per_parse'], 0)} | {f(w['stream_total_ms_per_line'], 0)} |"
        )
    print()

g = d / "gtk-replay.json"
if g.exists():
    r = json.loads(g.read_text())
    print(f"### GTK replay ({r['label']})\n")
    for replay in ["burst", "60tps"]:
        rows = [x for x in r["results"] if x["replay"] == replay]
        if not rows:
            continue
        print(f"Replay `{replay}`: {r['replays'][replay]}.\n")
        print("| workload | mode | renders | apply p50 / p95 / p99 / max ms | flush p95 / max ms | flushes > 16.7 ms | missed frames | first widget ms | settle ms | finish runtime / apply ms | one edit apply ms | created / updated / destroyed | CPU ms | RSS MiB |")
        print("| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
        for x in rows:
            a, fl, w = x["apply_ms"], x["flush_ms"], x["widgets_per_run"]
            print(
                f"| {x['workload']} | {x['mode']} | {f(x['renders_per_run'], 1)} | "
                f"{f(a['p50'])} / {f(a['p95'])} / {f(a['p99'])} / {f(a['max'])} | {f(fl['p95'])} / {f(fl['max'])} | "
                f"{x['flushes_over_16_7ms']} | {x['missed_frames']} | {f(x['first_useful_widget_ms'], 1)} | {f(x['total_settle_ms'], 0)} | "
                f"{f(x['finish_runtime_ms']['p50'])} / {f(x['finish_apply_ms']['p50'])} | {f(x['edit_apply_ms']['p50'])} | "
                f"{f(w['created'], 0)} / {f(w['updated'], 0)} / {f(w['destroyed'], 0)} | {f(x['cpu_ms_per_run'], 0)} | "
                f"{f((x['rss_kib_after'] or 0) / 1024, 0)} |"
            )
        print()
