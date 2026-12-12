#!/usr/bin/env python3
"""Finds widgets of another running GTK app over AT-SPI, for the demo tour.

    python3 -I scripts/tour-atspi.py APP TIMEOUT_S "ROLE|NAME" ["ROLE|NAME" ...]

`openui-gtk-demo --tour` uses it to click real widgets in the separate `openui-gtk-run`
window (another process, so the tour cannot ask GTK for widget bounds). NAME ending in `*`
matches a prefix. Waits until every query matches a showing node (or TIMEOUT_S), then prints
one line per query: `x y w h<TAB>name` in window coordinates, or `-` when not found. Exit 0
when all were found. Needs the Atspi-2.0 GObject introspection data and an a11y bus
(`dbus-run-session`), like scripts/atspi-dump.py.
"""
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402


def find_app(name):
    desktop = Atspi.get_desktop(0)
    found = None
    for i in range(desktop.get_child_count()):
        c = desktop.get_child_at_index(i)
        if c is not None and (c.get_name() or "") == name:
            found = c  # the newest instance is listed last
    return found


def matches(acc, role, name):
    try:
        if acc.get_role_name() != role:
            return False
        n = acc.get_name() or ""
        if not (n.startswith(name[:-1]) if name.endswith("*") else n == name):
            return False
        return acc.get_state_set().contains(Atspi.StateType.SHOWING)
    except Exception:  # noqa: BLE001 - nodes can vanish while we walk
        return False


def walk(acc, queries, hits, depth=0):
    if depth > 80 or all(h is not None for h in hits):
        return
    for i, (role, name) in enumerate(queries):
        if hits[i] is None and matches(acc, role, name):
            e = acc.get_component_iface().get_extents(Atspi.CoordType.WINDOW)
            hits[i] = f"{e.x} {e.y} {e.width} {e.height}\t{acc.get_name()}"
    try:
        n = acc.get_child_count()
    except Exception:  # noqa: BLE001
        return
    for j in range(n):
        child = acc.get_child_at_index(j)
        if child is not None:
            walk(child, queries, hits, depth + 1)


def main():
    app_name, timeout = sys.argv[1], float(sys.argv[2])
    queries = [tuple(q.split("|", 1)) for q in sys.argv[3:]]
    Atspi.set_timeout(3000, 10000)
    end = time.monotonic() + timeout
    hits = [None] * len(queries)
    while True:
        app = find_app(app_name)
        hits = [None] * len(queries)
        if app is not None:
            walk(app, queries, hits)
        if all(h is not None for h in hits) or time.monotonic() > end:
            break
        time.sleep(0.1)
    for h in hits:
        print(h or "-")
    return 0 if all(h is not None for h in hits) else 1


if __name__ == "__main__":
    sys.exit(main())
