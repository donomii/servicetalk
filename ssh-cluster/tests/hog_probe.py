#!/usr/bin/env python3
"""Time each step of one MemoryHog: spawn, fill: --mb, os, held, heldViaBlock, and show any error the calls return.

heldViaBlock reads the string from inside a block, so the block process asks the
hog for it with getVar:.  Over 64 MB that reply is too large for one broker frame:
the call fails with an error, and the hog must still answer the calls after it.
"""
import argparse
import json
import sys
import time
import urllib.error
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import smtnode  # noqa: E402


def timed(label, path, body):
    started = time.perf_counter()
    try:
        reply = smtnode.http(path, body, timeout=200)
    except urllib.error.HTTPError as error:
        reply = f"HTTP {error.code}: {error.read().decode(errors='replace')}"
    print(f"{label}: {(time.perf_counter() - started) * 1000:.0f} ms -> {reply[:300]}", flush=True)
    return reply


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mb", type=int, default=64)
    parser.add_argument("--wait", type=float, default=0)
    parser.add_argument("--random", action="store_true", help="fill with fillRandom:from:or: (the 64 MB random files memory_spill.py makes) instead of fill:")
    args = parser.parse_args()
    spawned = json.loads(timed("spawn", "/spawn", {"className": "MemoryHog"}))
    object_id = spawned["objectId"]
    call = f"/object/{object_id}/call"
    if args.random:
        mac = str(smtnode.HERE / "build" / "random-64m.bin")
        devbox = f"{smtnode.CONFIG['devbox_dir']}/build/random-64m.bin"
        timed("fillRandom:from:or:", call, {"method": "fillRandom:from:or:", "args": [{"kind": "number", "num": args.mb}, {"kind": "string", "str": mac}, {"kind": "string", "str": devbox}]})
    else:
        timed("fill:", call, {"method": "fill:", "args": [{"kind": "number", "num": args.mb}]})
    timed("os", call, {"method": "os", "args": []})
    timed("held", call, {"method": "held", "args": []})
    timed("heldViaBlock", call, {"method": "heldViaBlock", "args": []})
    timed("held after heldViaBlock", call, {"method": "held", "args": []})
    if args.wait:
        time.sleep(args.wait)
        timed(f"held after {args.wait:.0f}s", call, {"method": "held", "args": []})
    else:
        pass
    timed("__shutdown", call, {"method": "__shutdown", "args": []})


if __name__ == "__main__":
    main()
