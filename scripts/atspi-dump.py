#!/usr/bin/env python3
"""Dumps the AT-SPI accessibility tree of one running application as JSON.

    python3 -I scripts/atspi-dump.py APP_NAME OUT.json

This is what a screen reader such as Orca reads: roles, names, descriptions, states,
relations and values as exported over the accessibility bus. The GTK a11y suite
(`gtk_a11y`) starts this script against its own window and checks the result. Needs the
`Atspi-2.0` GObject introspection data (Ubuntu: gir1.2-atspi-2.0) and a running a11y bus
(`dbus-run-session`).
"""
import json
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

MAX_NODES = 6000


def names(states):
    out = []
    for s in range(int(Atspi.StateType.LAST_DEFINED)):
        st = Atspi.StateType(s)
        if states.contains(st):
            out.append(st.value_nick)
    return out


def relations(acc):
    out = {}
    try:
        for rel in acc.get_relation_set() or []:
            kind = rel.get_relation_type().value_nick
            targets = []
            for i in range(rel.get_n_targets()):
                t = rel.get_target(i)
                targets.append({"role": t.get_role_name(), "name": t.get_name() or ""})
            out[kind] = targets
    except Exception as e:  # noqa: BLE001 - report, keep walking
        out["error"] = str(e)
    return out


def value_of(acc):
    try:
        v = acc.get_value_iface()
        if v is None:
            return None
        return {"current": v.get_current_value(), "min": v.get_minimum_value(), "max": v.get_maximum_value()}
    except Exception:  # noqa: BLE001
        return None


def walk(acc, depth, parent, out):
    if len(out) >= MAX_NODES or depth > 80:
        return
    me = len(out)
    node = {
        "id": me,
        "parent": parent,
        "depth": depth,
        "role": acc.get_role_name(),
        "name": acc.get_name() or "",
        "description": acc.get_description() or "",
        "states": names(acc.get_state_set()),
        "relations": relations(acc),
        "value": value_of(acc),
        "children": acc.get_child_count(),
    }
    try:
        attrs = acc.get_attributes() or {}
        node["attributes"] = {k: v for k, v in attrs.items()}
    except Exception:  # noqa: BLE001
        node["attributes"] = {}
    out.append(node)
    for i in range(acc.get_child_count()):
        child = acc.get_child_at_index(i)
        if child is not None:
            walk(child, depth + 1, me, out)


def main():
    app_name, path = sys.argv[1], sys.argv[2]
    Atspi.set_timeout(5000, 30000)
    desktop = Atspi.get_desktop(0)
    app = None
    for _ in range(100):
        for i in range(desktop.get_child_count()):
            c = desktop.get_child_at_index(i)
            if c is not None and (c.get_name() or "") == app_name:
                app = c
        if app is not None:
            break
        time.sleep(0.1)
    if app is None:
        seen = [desktop.get_child_at_index(i).get_name() for i in range(desktop.get_child_count())]
        json.dump({"error": f"application {app_name!r} not on the a11y bus", "seen": seen}, open(path, "w"))
        return 2
    out = []
    walk(app, 0, None, out)
    json.dump({"app": app_name, "nodes": out}, open(path, "w"), indent=1)
    return 0


if __name__ == "__main__":
    sys.exit(main())
