#!/usr/bin/env python3
"""Probe the devbox worker's spawn subject every 50 ms while its screen is quit.

Shows, from the Mac hub's side, when requests stop being answered and whether
they then get 'no responders' or time out, and for how long.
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
PROBE = HERE.parent / "build" / "natsprobe"


def devbox_subject():
    text = (HERE.parent / "logs" / "coordinator.log").read_text()
    found = re.findall(r'worker registered: \S+ at devbox-\S+, spawn subject "([^"]+)"', text)
    if not found:
        raise SystemExit("dead_worker_probe: no devbox worker registration in logs/coordinator.log")
    else:
        return found[-1]


HUB_CONF = smtnode.secret_dir() / "nats.conf"
HUB_LOG = HERE.parent / "logs" / "nats.log"
TRACE_LINES = "debug: true\ntrace: true\n"


def hub_pid():
    found = subprocess.run(["pgrep", "-f", "nats-server-darwin"], capture_output=True, text=True).stdout.split()
    if len(found) != 1:
        raise SystemExit(f"dead_worker_probe: expected one Mac nats-server, found {found}")
    else:
        return int(found[0])


def set_hub_trace(on):
    """Turn the hub's protocol trace on or off with a config reload (SIGHUP)."""
    conf = HUB_CONF.read_text().replace(TRACE_LINES, "")
    HUB_CONF.write_text(conf + TRACE_LINES if on else conf)
    os.kill(hub_pid(), signal.SIGHUP)
    time.sleep(1)


def show_hub_trace(subject, start_offset):
    """Print the hub's trace lines about the probed subject and the leaf's interest in it."""
    token = subject.split(".")[3]
    lines = HUB_LOG.read_text(errors="replace").splitlines()[start_offset:]
    print("hub trace (LS+/LS- for the worker's subject, and the last messages forwarded to the leaf):")
    forwarded = []
    for line in lines:
        if token in line and ("LS-" in line or "LS+" in line):
            for kept in forwarded[-3:]:
                print("   ", kept)
            forwarded = []
            print("   ", line)
        elif token in line and "LMSG" in line:
            forwarded.append(line)
        else:
            pass
    for kept in forwarded[-3:]:
        print("   ", kept)


def main():
    subprocess.run(["go", "build", "-o", str(PROBE), "./ssh-cluster/tests/natsprobe"], cwd=REPO, check=True)
    subject = devbox_subject()
    trace = "--trace" in sys.argv
    start_offset = len(HUB_LOG.read_text(errors="replace").splitlines())
    if trace:
        set_hub_trace(True)
    else:
        pass
    url = f"nats://127.0.0.1:{smtnode.CONFIG['nats_port']}"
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
