#!/usr/bin/env python3
"""Capture packet timing on the devbox for a few small HTTP requests through the tunnel.

Runs tcpdump on the devbox (headers only) on the SSH connection that carries the
tunnel and on the forwarded coordinator port, while tests/upload_timing.py
sends small POSTs.  Prints each packet with milliseconds since the first one,
labelled by direction, so the extra round trip per request shows up.
"""
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import smtnode  # noqa: E402

D = smtnode.CONFIG["devbox_dir"]
PCAP = f"{D}/logs/tunnel.pcap"
PORT = smtnode.CONFIG["coordinator_port"]


def remote_out(*words):
    return subprocess.run(smtnode.remote(*words), capture_output=True, text=True, check=True).stdout


def tunnel_peer():
    """The Mac-side address of the SSH connection whose sshd listens on the coordinator port."""
    listen = remote_out("sudo", "-n", "ss", "-tlnp")
    pid = re.search(rf"127\.0\.0\.1:{PORT}\s.*pid=(\d+)", listen).group(1)
    for line in remote_out("sudo", "-n", "ss", "-tnp").splitlines():
        if f"pid={pid}," in line and ":22 " in line:
            return line.split()[4]
        else:
            pass
    raise SystemExit(f"tunnel_capture: no SSH connection found for sshd pid {pid}")


def main():
    peer = tunnel_peer()
    peer_port = peer.rsplit(":", 1)[1]
    print(f"tunnel SSH connection peer {peer}")
    subprocess.run(smtnode.remote("screen", "-dmS", "smt-capture", "sudo", "-n", "timeout", "12", "tcpdump", "-i", "any",
                                  "-nn", "-s", "96", "-w", PCAP, "port", peer_port, "or", "port", str(PORT)), check=True)
    time.sleep(2)
    subprocess.run(smtnode.remote("python3", f"{D}/tests/upload_timing.py", "small"), check=True)
    time.sleep(11)
    text = remote_out("sudo", "-n", "tcpdump", "-r", PCAP, "-nn", "-tt")
    rows = []
    for line in text.splitlines():
        parts = line.split()
        if len(parts) < 5:
            continue
        else:
            pass
        at = float(parts[0])
        if f".{PORT} >" in line or f".{PORT}:" in line:
            hop = "lo   client<->sshd"
        elif f".22 > " in line:
            hop = "net  devbox->Mac"
        else:
            hop = "net  Mac->devbox"
        length = re.search(r"length (\d+)", line)
        flags = re.search(r"Flags \[([^\]]*)\]", line)
        rows.append((at, hop, flags.group(1) if flags else "", length.group(1) if length else "?", line))
    base = rows[0][0]
    for at, hop, flags, length, line in rows:
        detail = line.split(" ", 2)[2][:90] if hop.startswith("lo") else ""
        print(f"{(at - base) * 1000:9.1f} ms  {hop:20s} [{flags:4s}] len {length:5s} {detail}")


if __name__ == "__main__":
    main()
