#!/usr/bin/env python3
"""Time building and reading 1 GB of random bytes in plain Python, outside ServiceTalk.

Repeats the 64 MB random file memory_spill.py makes sixteen times, reads the result
once, waits --idle seconds and reads it again.  A slow second read means the OS
compressed or swapped the memory out while it sat idle.
"""
import argparse
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path")
    parser.add_argument("--idle", type=float, default=20)
    args = parser.parse_args()
    started = time.time()
    data = open(args.path, "rb").read() * 16
    built = time.time()
    data.count(b"\x00")
    read = time.time()
    time.sleep(args.idle)
    again = time.time()
    data.count(b"\x00")
    done = time.time()
    print(f"build 1 GB {built - started:.1f}s, first read {read - built:.1f}s, read after {args.idle:.0f}s idle {done - again:.1f}s")


if __name__ == "__main__":
    main()
