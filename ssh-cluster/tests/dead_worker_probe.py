#!/usr/bin/env python3
"""Probe the devbox worker's spawn subject every 50 ms while its screen is quit.

Shows, from the Mac broker's side, when requests stop being answered and
whether they then get 'no responders', 'responder gone' or time out, and for
how long.
"""
import os
import re
import signal
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import smtnode  # noqa: E402

REPO = HERE.parent.parent
PROBE = HERE.parent / "build" / "brokerprobe"


def devbox_subject():
    text = (HERE.parent / "logs" / "coordinator.log").read_text()
    found = re.findall(r'worker registered: \S+ at devbox-\S+, spawn subject "([^"]+)"', text)
    if not found:
        raise SystemExit("dead_worker_probe: no devbox worker registration in logs/coordinator.log")
    else:
        return found[-1]


HUB_LOG = HERE.parent / "logs" / "broker.log"
TRACE_STATE = re.compile(r"\[broker\] trace (true|false)$")


def hub_pid():
    found = subprocess.run(["pgrep", "-f", "smt-darwin-arm64 broker"], capture_output=True, text=True).stdout.split()
    if len(found) != 1:
        raise SystemExit(f"dead_worker_probe: expected one Mac broker, found {found}")
    else:
        return int(found[0])


def hub_tracing():
    states = [m.group(1) for m in map(TRACE_STATE.search, HUB_LOG.read_text(errors="replace").splitlines()) if m]
    return bool(states) and states[-1] == "true"


def set_hub_trace(on):
    """Turn the Mac broker's message trace on or off; SIGUSR1 toggles it."""
    if hub_tracing() != on:
        os.kill(hub_pid(), signal.SIGUSR1)
    else:
        pass
    deadline = time.time() + 5
    while hub_tracing() != on and time.time() < deadline:
        time.sleep(0.05)
    if hub_tracing() != on:
        raise SystemExit(f"dead_worker_probe: the Mac broker did not log 'trace {str(on).lower()}' within 5s")
    else:
        pass


def show_hub_trace(subject, start_offset):
    """Print the Mac broker's trace lines about the probed subject, its replies, and the devbox link."""
    token = subject.split(".")[3]
    lines = HUB_LOG.read_text(errors="replace").splitlines()[start_offset:]
    print("Mac broker trace (subscriptions to the worker's subject, the last requests sent down the link, broker answers):")
    forwarded = []
    answers = 0
    for line in lines:
        if token in line and (" SUB " in line or " UNSUB " in line):
            for kept in forwarded[-3:]:
                print("   ", kept)
            forwarded = []
            print("   ", line)
        elif token in line and " PUB " in line:
            forwarded.append(line)
        elif "Smt-Broker=" in line or "gone holding" in line:
            answers += 1
            if answers <= 10:
                print("   ", line)
            else:
                pass
        else:
            pass
    for kept in forwarded[-3:]:
        print("   ", kept)
    print(f"    ({answers} broker answers in all; the first 10 are shown)")


def main():
    subprocess.run(["go", "build", "-o", str(PROBE), "./ssh-cluster/tests/brokerprobe"], cwd=REPO, check=True)
    subject = devbox_subject()
    trace = "--trace" in sys.argv
    start_offset = len(HUB_LOG.read_text(errors="replace").splitlines())
    if trace:
        set_hub_trace(True)
    else:
        pass
    url = f"smt://127.0.0.1:{smtnode.CONFIG['broker_port']}"
    token_file = Path.home() / smtnode.CONFIG["secret_dir"] / "token"
    print(f"probing {subject}", flush=True)
    probe = subprocess.Popen([str(PROBE), "-url", url, "-token-file", str(token_file), "-subject", subject,
                              "-for", "12s"], stdout=subprocess.PIPE, text=True)
    time.sleep(2)
    kill_start = time.time() * 1000
    subprocess.run(smtnode.remote_stop("smt-worker"), check=True)
    kill_end = time.time() * 1000
    lines = probe.communicate()[0].split()
    rows = sorted((int(lines[i]), lines[i + 1], int(lines[i + 2])) for i in range(0, len(lines), 3))
    base = rows[0][0]
    print(f"screen quit sent at {kill_start - base:.0f} ms, ssh returned at {kill_end - base:.0f} ms")
    previous = None
    for sent, outcome, took in rows:
        if outcome != previous:
            print(f"{sent - base:6d} ms  {outcome:14s} took {took} ms")
            previous = outcome
        else:
            pass
    counts = {}
    for _, outcome, _ in rows:
        counts[outcome] = counts.get(outcome, 0) + 1
    print("counts:", counts)
    if trace:
        set_hub_trace(False)
        show_hub_trace(subject, start_offset)
    else:
        pass
    subprocess.run(smtnode.remote_start("smt-worker", "worker"), check=True)


if __name__ == "__main__":
    main()
