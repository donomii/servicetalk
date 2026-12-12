#!/usr/bin/env python3
"""Hold more memory than one machine can give, in chunks, and show where the chunks land.

Spawns --chunks MemoryHog objects one after another and has each fill a string of
--mb megabytes (a multiple of 64).  The string is a 64 MB file of random bytes
repeated, so every memory page holds random data that macOS's memory compressor
cannot shrink; the file is made on each machine the first time.  With --letters
the string is one letter repeated instead, which compresses to almost nothing.
For each chunk it prints the machine it landed on and the free
memory each worker reports (GET /workers).  A spawn the coordinator refuses
because no worker has memory ends the run.  Then it checks that every chunk still
holds its memory and stops them all.  Each machine's available memory is also read
from the OS before and after: the Mac from its page counts (free, speculative,
purgeable and file-backed pages), the devbox from MemAvailable in /proc/meminfo.
"""
import argparse
import json
import os
import subprocess
import sys
import time
import urllib.error
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import smtnode  # noqa: E402

MIB = 1024 * 1024
RANDOM_NAME = "random-64m.bin"
MAC_RANDOM = smtnode.HERE / "build" / RANDOM_NAME
DEVBOX_RANDOM = f"{smtnode.CONFIG['devbox_dir']}/build/{RANDOM_NAME}"


def ensure_random_files():
    if not MAC_RANDOM.exists():
        MAC_RANDOM.parent.mkdir(parents=True, exist_ok=True)
        MAC_RANDOM.write_bytes(os.urandom(64 * MIB))
    else:
        pass
    if subprocess.run(smtnode.remote("test", "-f", DEVBOX_RANDOM)).returncode != 0:
        subprocess.run(smtnode.remote("dd", "if=/dev/urandom", f"of={DEVBOX_RANDOM}", "bs=1M", "count=64", "status=none"), check=True)
    else:
        pass


def mac_available_mb():
    names = ["vm.page_free_count", "vm.page_speculative_count", "vm.page_purgeable_count", "vm.page_pageable_external_count", "hw.pagesize"]
    values = [int(v) for v in subprocess.run(["sysctl", "-n", *names], check=True, capture_output=True, text=True).stdout.split()]
    return sum(values[:4]) * values[4] // MIB


def devbox_available_mb():
    line = subprocess.run(smtnode.remote("grep", "MemAvailable", "/proc/meminfo"), check=True, capture_output=True, text=True).stdout
    return int(line.split()[1]) // 1024


def call(object_id, method, args=None, timeout=120):
    reply = json.loads(smtnode.http(f"/object/{object_id}/call", {"method": method, "args": args or []}, timeout=timeout))
    if reply.get("error"):
        raise RuntimeError(f"{method} on {object_id}: {reply['error']}")
    else:
        result = reply.get("result") or {}
        return result.get("num", result.get("str"))


def workers():
    """Worker id -> (machine name, memory report or None)."""
    found = {}
    for entry in json.loads(smtnode.http("/workers")):
        machine = "Mac" if entry["host"].startswith("mac-") else "devbox" if entry["host"].startswith("devbox-") else entry["host"]
        found[entry["id"]] = (machine, entry.get("memory"))
    return found


def describe(found):
    parts = []
    for machine, memory in sorted(found.values(), key=lambda item: item[0]):
        if memory:
            parts.append(f"{machine} {memory['freeMB']} MB free, objects {memory['objectsMB']} MB")
        else:
            parts.append(f"{machine} sends no memory report")
    return "; ".join(parts)


def stop_all_hogs():
    registry = json.loads(smtnode.http("/registry")).get("registry") or []
    hogs = [entry["id"] for entry in registry if entry.get("className") == "MemoryHog"]
    for object_id in hogs:
        try:
            smtnode.http(f"/object/{object_id}/call", {"method": "__shutdown", "args": []}, timeout=10)
        except (urllib.error.URLError, TimeoutError, ConnectionError):
            pass
    print(f"stopped {len(hogs)} MemoryHog objects")
    return len(hogs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--chunks", type=int, default=16)
    parser.add_argument("--mb", type=int, default=256)
    parser.add_argument("--letters", action="store_true", help="fill with one letter repeated instead of random bytes")
    parser.add_argument("--stop-all", action="store_true", help="only stop every MemoryHog in the registry, including any a failed run left behind")
    args = parser.parse_args()
    if args.stop_all:
        stop_all_hogs()
        return
    else:
        pass
    if args.letters:
        fill = ("fill:", [{"kind": "number", "num": args.mb}])
    elif args.mb % 64 == 0:
        ensure_random_files()
        fill = ("fillRandom:from:or:", [{"kind": "number", "num": args.mb}, {"kind": "string", "str": str(MAC_RANDOM)}, {"kind": "string", "str": DEVBOX_RANDOM}])
    else:
        raise SystemExit("--mb must be a multiple of 64 unless --letters is given")
    started = time.time()
    before = {"Mac": mac_available_mb(), "devbox": devbox_available_mb()}
    print(f"task: {args.chunks} chunks of {args.mb} MB = {args.chunks * args.mb} MB of {'one letter repeated' if args.letters else 'random bytes'}")
    print(f"available before: Mac {before['Mac']} MB, devbox {before['devbox']} MB")
    print(f"workers: {describe(workers())}")
    hogs = []
    refusal = None
    failures = []
    for index in range(args.chunks):
        spawned = json.loads(smtnode.http("/spawn", {"className": "MemoryHog", "pulseTimeoutSecs": 1800}, timeout=200))
        if spawned.get("error") and "no worker has memory" in spawned["error"]:
            refusal = spawned["error"]
            print(f"{time.time() - started:6.1f}s chunk {index + 1}: refused: {refusal}", flush=True)
            break
        elif spawned.get("error"):
            failures.append(spawned["error"])
            print(f"{time.time() - started:6.1f}s chunk {index + 1}: spawn failed: {spawned['error']}", flush=True)
            continue
        else:
            pass
        object_id = spawned["objectId"]
        try:
            held = call(object_id, *fill)
            worker = call(object_id, "worker")
        except (RuntimeError, urllib.error.URLError, TimeoutError) as error:
            failures.append(str(error))
            print(f"{time.time() - started:6.1f}s chunk {index + 1}: {error}", flush=True)
            continue
        found = workers()
        machine = found.get(worker, (worker, None))[0]
        hogs.append((object_id, machine))
        print(f"{time.time() - started:6.1f}s chunk {index + 1}: {args.mb} MB on {machine}; {describe(found)}", flush=True)
    after = {"Mac": mac_available_mb(), "devbox": devbox_available_mb()}
    still = 0
    for object_id, _machine in hogs:
        try:
            if call(object_id, "worker") is not None:
                still += 1
            else:
                pass
        except (RuntimeError, urllib.error.URLError, TimeoutError) as error:
            print(f"chunk {object_id} lost: {error}")
    for machine in ("Mac", "devbox"):
        count = sum(1 for _id, where in hogs if where == machine)
        print(f"{machine}: {count} chunks, {count * args.mb} MB; available {before[machine]} MB before, {after[machine]} MB with the chunks held")
    print(f"{len(hogs)} of {args.chunks} chunks placed and filled, {still} still answering at the end, {len(failures)} failures, {'refused when no worker had memory' if refusal else 'no refusal'}")
    for object_id, _machine in hogs:
        try:
            smtnode.http(f"/object/{object_id}/call", {"method": "__shutdown", "args": []}, timeout=10)
        except (urllib.error.URLError, TimeoutError, ConnectionError):
            pass
    time.sleep(3)
    print(f"available after stopping the chunks: Mac {mac_available_mb()} MB, devbox {devbox_available_mb()} MB")
    if failures or still != len(hogs):
        sys.exit(1)
    else:
        pass


if __name__ == "__main__":
    main()
