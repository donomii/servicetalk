#!/usr/bin/env python3
"""Spawn N WhereAmI objects through the coordinator and report spawn and call latency per machine."""
import json
import statistics
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import smtnode  # noqa: E402


def spawn(class_name):
    started = time.perf_counter()
    reply = json.loads(smtnode.http("/spawn", {"className": class_name, "autoInit": True}))
    return reply, (time.perf_counter() - started) * 1000


def call(object_id, method):
    started = time.perf_counter()
    reply = json.loads(smtnode.http(f"/object/{object_id}/call", {"method": method, "args": []}))
    return reply, (time.perf_counter() - started) * 1000


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 10
    by_os = {}
    for _ in range(count):
        reply, spawn_ms = spawn("WhereAmI")
        if reply.get("error"):
            print("spawn error:", reply["error"])
            continue
        else:
            pass
        object_id = reply["objectId"]
        result, call_ms = call(object_id, "os")
        where = json.dumps(result.get("result"))
        by_os.setdefault(where, []).append((spawn_ms, call_ms))
    for where, rows in sorted(by_os.items()):
        spawns = [r[0] for r in rows]
        calls = [r[1] for r in rows]
        print(f"{where:12} n={len(rows):3}  spawn ms median {statistics.median(spawns):7.1f} max {max(spawns):7.1f}"
              f"   call ms median {statistics.median(calls):6.1f} max {max(calls):6.1f}")


if __name__ == "__main__":
    main()
