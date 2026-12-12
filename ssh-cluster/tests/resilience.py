#!/usr/bin/env python3
"""Break the Mac-devbox link in the ways it breaks in practice and check what the cluster does.

1. Drop the SSH connection (the tunnel supervisor reconnects it).
2. Kill the devbox worker, then start it again.

Each step spawns objects while the link is broken, checks that an object
already living on the devbox keeps its state, and waits for the devbox
worker to rejoin.
"""
import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import smtnode  # noqa: E402

T0 = time.time()


def log(text):
    print(f"{time.time() - T0:7.1f}s  {text}", flush=True)


def spawn():
    reply = json.loads(smtnode.http("/spawn", {"className": "WhereAmI", "autoInit": True, "pulseTimeoutSecs": 900}))
    if reply.get("error"):
        return None, reply["error"]
    else:
        return reply["objectId"], None


def call(object_id, method, timeout=30):
    reply = json.loads(smtnode.http(f"/object/{object_id}/call", {"method": method, "args": []}, timeout=timeout))
    result = reply.get("result", {})
    return result.get("str", result.get("num", reply))


def worker_count():
    return json.loads(smtnode.http("/metrics"))["workerCount"]


def linux_probe():
    for _ in range(8):
        object_id, error = spawn()
        if object_id and call(object_id, "os") == "linux":
            return object_id
        else:
            pass
    raise SystemExit("could not place a probe on the devbox in 8 spawns")


def spawn_burst(label, n):
    placed, errors = {}, []
    for _ in range(n):
        object_id, error = spawn()
        if error:
            errors.append(error)
        else:
            where = call(object_id, "os")
            placed[where] = placed.get(where, 0) + 1
    log(f"{label}: {n} spawns placed {placed}, errors {len(errors)}" + (f": {errors[0]}" if errors else ""))
    return errors


def wait_for_workers(want, seconds):
    deadline = time.time() + seconds
    while time.time() < deadline:
        count = worker_count()
        if count == want:
            log(f"coordinator sees {count} workers")
            return True
        else:
            time.sleep(1)
    log(f"coordinator still sees {worker_count()} workers after {seconds}s, wanted {want}")
    return False


def ssh_child_pid():
    out = subprocess.run(["pgrep", "-f", "ssh -tt -o BatchMode=yes -o ExitOnForwardFailure=yes"], capture_output=True, text=True).stdout.split()
    if out:
        return int(out[0])
    else:
        raise SystemExit("no tunnel ssh process found; is the cluster up?")


def check_probe(probe, expect):
    try:
        got = call(probe, "bump", timeout=60)
        log(f"devbox probe {probe} bump -> {got} (expected {expect})")
        return got == expect
    except Exception as error:  # report and carry on to the next case
        log(f"devbox probe {probe} did not answer: {error}")
        return False


def main():
    results = {}
    wait_for_workers(2, 30)
    probe = linux_probe()
    call(probe, "bump")
    log(f"devbox probe {probe} placed; bump -> 1")

    log("case 1: dropping the SSH connection")
    os.kill(ssh_child_pid(), signal.SIGTERM)
    time.sleep(0.5)
    results["spawn while tunnel down"] = not spawn_burst("tunnel down", 4)
    results["devbox worker rejoins after reconnect"] = wait_for_workers(2, 60)
    results["devbox object keeps state across reconnect"] = check_probe(probe, 2)
    results["spawns reach devbox again"] = not spawn_burst("after reconnect", 6)

    log("case 2: killing the devbox worker")
    subprocess.run(smtnode.remote_stop("smt-worker"))
    results["spawn while devbox worker dead"] = not spawn_burst("worker dead", 4)
    results["object outlives its worker"] = check_probe(probe, 3)
    subprocess.run(smtnode.remote_start("smt-worker", "worker"), check=True)
    log("devbox worker restarted")
    results["restarted worker rejoins"] = wait_for_workers(2, 30)
    results["spawns reach restarted worker"] = not spawn_burst("after restart", 6)

    print()
    for name, ok in results.items():
        print(f"{'PASS' if ok else 'FAIL'}  {name}")
    if all(results.values()):
        return 0
    else:
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
