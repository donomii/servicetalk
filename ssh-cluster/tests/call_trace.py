#!/usr/bin/env python3
"""Trace, at the Mac broker, every message one object call causes.

Spawns a WhereAmI on the given machine (mac or devbox), turns on the Mac
broker's trace, makes one call, turns the trace off, and prints the broker's
message lines from that call with milliseconds since the call started.
Messages between two devbox processes stay on the devbox broker and do not
appear.
"""
import json
import re
import sys
import time
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import smtnode  # noqa: E402
from dead_worker_probe import HUB_LOG, set_hub_trace  # noqa: E402
from first_call_timing import latest_worker  # noqa: E402

STAMP = re.compile(r"^(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{6}) \[broker\] trace (.*)$")


def main():
    where = sys.argv[1] if len(sys.argv) > 1 else "devbox"
    reply = json.loads(smtnode.http("/spawn", {"className": "WhereAmI", "autoInit": True,
                                               "preferWorker": latest_worker(where)}))
    object_id = reply["objectId"]
    smtnode.http(f"/object/{object_id}/call", {"method": "os", "args": []})
    offset = len(HUB_LOG.read_text(errors="replace").splitlines())
    set_hub_trace(True)
    started = time.time()
    result = smtnode.http(f"/object/{object_id}/call", {"method": "os", "args": []})
    took = (time.time() - started) * 1000
    time.sleep(0.5)
    set_hub_trace(False)
    print(f"call to {where} object {object_id}: {took:.0f} ms -> {result}")
    for line in HUB_LOG.read_text(errors="replace").splitlines()[offset:]:
        found = STAMP.match(line)
        if found is None:
            continue
        else:
            pass
        at = datetime.strptime(found.group(1), "%Y-%m-%dT%H:%M:%S.%f").timestamp()
        text = found.group(2)
        if at < started - 0.01 or at > started + took / 1000 + 0.01:
            continue
        elif "PING" in text or "PONG" in text:
            continue
        else:
            print(f"{(at - started) * 1000:8.1f} ms  {text[:230]}")


if __name__ == "__main__":
    main()
