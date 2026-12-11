#!/usr/bin/env python3
"""Count new TCP connections the devbox opens to the coordinator for N calls to one devbox object.

Linux keeps a closed connection in TIME-WAIT for 60 s, so the rise in TIME-WAIT
plus ESTAB connections to the forwarded coordinator port over a short run is
the number of connections opened (and closed) during it.
"""
import json
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import smtnode  # noqa: E402
from first_call_timing import latest_worker  # noqa: E402


def devbox_conns():
    port = f"127.0.0.1:{smtnode.CONFIG['coordinator_port']}"
    out = subprocess.run(smtnode.remote("ss", "-tan"), capture_output=True, text=True, check=True).stdout
    rows = [line.split() for line in out.splitlines() if port in line]
    return sum(1 for r in rows if r[0] == "TIME-WAIT" and r[4] == port), sum(1 for r in rows if r[0] == "ESTAB" and r[4] == port)


def main():
    calls = int(sys.argv[1]) if len(sys.argv) > 1 else 5
    reply = json.loads(smtnode.http("/spawn", {"className": "WhereAmI", "autoInit": True,
                                               "preferWorker": latest_worker("devbox")}))
    object_id = reply["objectId"]
    quiet = []
    for _ in range(2):
        before = devbox_conns()
        time.sleep(5)
        after = devbox_conns()
        quiet.append(after[0] - before[0])
    print(f"idle: TIME-WAIT rose by {quiet} per 5 s (heartbeats and pulses)")
    before = devbox_conns()
    started = time.time()
    for _ in range(calls):
        smtnode.http(f"/object/{object_id}/call", {"method": "os", "args": []})
    took = time.time() - started
    after = devbox_conns()
    print(f"{calls} calls in {took:.1f} s: TIME-WAIT {before[0]} -> {after[0]} (+{after[0] - before[0]}), "
          f"ESTAB {before[1]} -> {after[1]}")


if __name__ == "__main__":
    main()
