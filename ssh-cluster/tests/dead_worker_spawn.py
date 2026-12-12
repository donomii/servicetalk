#!/usr/bin/env python3
"""Kill the devbox worker (screen quit, no warning) and time the next spawns, one at a time.

A spawn routed to the dead worker should get the broker's 'no responders' at once and
move to the Mac worker; this shows how long each spawn takes and where it lands.
"""
import json
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import smtnode  # noqa: E402


def log(started, text):
    print(f"{time.time() - started:7.1f}s  {text}", flush=True)


def worker_count():
    return json.loads(smtnode.http("/metrics"))["workerCount"]


def main():
    started = time.time()
    if worker_count() < 2:
        subprocess.run(smtnode.remote_start("smt-worker", "worker"), check=True)
    else:
        pass
    while worker_count() < 2:
        time.sleep(0.5)
    log(started, "two workers registered")
    time.sleep(6)
    subprocess.run(smtnode.remote_stop("smt-worker"), check=True)
    log(started, "devbox worker screen quit")
    for attempt in range(4):
        before = time.time()
        reply = json.loads(smtnode.http("/spawn", {"className": "WhereAmI", "autoInit": True}, timeout=200))
        spawn_s = time.time() - before
        where = reply.get("error") or json.loads(smtnode.http(f"/object/{reply['objectId']}/call", {"method": "os", "args": []})).get("result")
        log(started, f"spawn {attempt + 1}: {spawn_s:.2f}s -> {where}; workers registered {worker_count()}")
    subprocess.run(smtnode.remote_start("smt-worker", "worker"), check=True)
    while worker_count() < 2:
        time.sleep(0.5)
    log(started, "devbox worker restarted and registered")


if __name__ == "__main__":
    main()
