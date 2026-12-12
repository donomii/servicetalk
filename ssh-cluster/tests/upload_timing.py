#!/usr/bin/env python3
"""Time small and large POSTs to the coordinator over one kept-alive connection.

Run on the devbox to measure what a request body costs through the tunnel.
The body goes to /deregister naming no registered object, which reads the
whole JSON body and changes nothing.
"""
import http.client
import json
import statistics
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import smtnode  # noqa: E402


def main():
    token = smtnode.read_token()
    headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json"}
    conn = http.client.HTTPConnection("127.0.0.1", smtnode.CONFIG["coordinator_port"], timeout=30)
    sizes = (0,) if "small" in sys.argv else (0, 4_000, 30_000, 120_000)
    for size in sizes:
        samples = []
        body = json.dumps({"objectId": "upload-timing-probe", "pad": "x" * size}).encode()
        for _ in range(6):
            started = time.perf_counter()
            conn.request("POST", "/deregister", body=body, headers=headers)
            response = conn.getresponse()
            response.read()
            samples.append((time.perf_counter() - started) * 1000)
        print(f"body {len(body):7d} bytes: median {statistics.median(samples[1:]):6.0f} ms "
              f"(first {samples[0]:.0f} ms, all {[round(s) for s in samples]})")
    conn.close()


if __name__ == "__main__":
    main()
