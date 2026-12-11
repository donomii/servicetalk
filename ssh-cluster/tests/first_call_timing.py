#!/usr/bin/env python3
"""Time the first few calls to fresh WhereAmI objects on each machine.

For every object: the spawn, then calls 1-4 one after another, each timed from
this Mac through the coordinator's HTTP API.  Shows whether the slow first call
is a one-time cost per object and how it compares with later calls.
"""
import json
import re
import statistics
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import smtnode  # noqa: E402


def latest_worker(where):
    text = (HERE.parent / "logs" / "coordinator.log").read_text()
    found = re.findall(rf"worker registered: (\S+) at {where}-", text)
    if not found:
        raise SystemExit(f"first_call_timing: no {where} worker registration in logs/coordinator.log")
    else:
        return found[-1]


def timed(path, body):
    started = time.perf_counter()
    reply = json.loads(smtnode.http(path, body))
    return reply, (time.perf_counter() - started) * 1000


def main():
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 5
    for where in ("mac", "devbox"):
        worker = latest_worker(where)
        rows = []
        for _ in range(count):
            reply, spawn_ms = timed("/spawn", {"className": "WhereAmI", "autoInit": True, "preferWorker": worker})
            if reply.get("error"):
                raise SystemExit(f"spawn error: {reply['error']}")
            else:
                pass
            calls = []
            places = set()
            for _ in range(4):
                result, ms = timed(f"/object/{reply['objectId']}/call", {"method": "os", "args": []})
                places.add(json.dumps(result.get("result") or result.get("error")))
                calls.append(ms)
            rows.append([spawn_ms, *calls])
            print(f"{where:6} {reply['objectId']} on {','.join(sorted(places))}: spawn {spawn_ms:6.0f} ms, "
                  f"calls " + " ".join(f"{ms:6.0f}" for ms in calls) + " ms", flush=True)
        medians = [statistics.median(col) for col in zip(*rows)]
        print(f"{where:6} medians: spawn {medians[0]:6.0f} ms, calls " + " ".join(f"{m:6.0f}" for m in medians[1:]) + " ms")


if __name__ == "__main__":
    main()
