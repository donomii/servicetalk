#!/usr/bin/env python3
"""Run a ServiceTalk cluster split across this Mac and the devbox, joined only by SSH.

Every listener binds 127.0.0.1.  The Mac runs a broker (smt broker), the
coordinator and one worker; the devbox runs a broker linked to the Mac's, and
one worker.  Workers open no port: they take spawn requests on their broker
subject.  One SSH connection carries the traffic:

  devbox 127.0.0.1:<coordinator_port>  -R->  Mac coordinator
  devbox 127.0.0.1:<upstream_port>     -R->  Mac broker (the devbox broker's upstream link)

The same file runs on both machines; cluster.json sits beside it.
"""
import argparse
import json
import os
import platform
import secrets
import signal
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
CONFIG = json.loads((HERE / "cluster.json").read_text())
LOOPBACK = "127.0.0.1"


def secret_dir():
    return Path.home() / CONFIG["secret_dir"]


def token_path():
    return secret_dir() / "token"


def ensure_token():
    directory = secret_dir()
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    os.chmod(directory, 0o700)
    path = token_path()
    if not path.exists():
        path.write_text(secrets.token_hex(24) + "\n")
    else:
        pass
    os.chmod(path, 0o600)
    return path.read_text().strip()


def read_token():
    path = token_path()
    if not path.exists():
        raise SystemExit(f"smtnode: token file {path} is missing; run 'smtnode.py token' on the Mac and deploy.xsh to copy it")
    else:
        return path.read_text().strip()


def local_goos():
    name = platform.system().lower()
    if name in ("darwin", "linux"):
        return name
    else:
        raise SystemExit(f"smtnode: unsupported OS {platform.system()!r}; expected Darwin or Linux")


def local_goarch():
    machine = platform.machine().lower()
    arches = {"arm64": "arm64", "aarch64": "arm64", "x86_64": "amd64", "amd64": "amd64"}
    if machine in arches:
        return arches[machine]
    else:
        raise SystemExit(f"smtnode: unsupported CPU {platform.machine()!r}; expected arm64/aarch64 or x86_64")


def smt_binary():
    path = HERE / "build" / f"smt-{local_goos()}-{local_goarch()}"
    if path.exists():
        return path
    else:
        raise SystemExit(f"smtnode: runtime binary {path} is missing; run build.xsh on the Mac (and deploy.xsh for the devbox)")


def runtime_env(token):
    env = dict(os.environ)
    env.update({
        "SMT_BROKER_URL": f"smt://{token}@{LOOPBACK}:{CONFIG['broker_port']}",
        "SMT_CLUSTER": CONFIG["cluster"],
        "SMT_AUTH_TOKEN": token,
        "SMT_BIND": LOOPBACK,
        "SMT_HTTP_BIND": LOOPBACK,
        "SMT_HOST": LOOPBACK,
    })
    return env


def coordinator_url():
    return f"http://{LOOPBACK}:{CONFIG['coordinator_port']}"


def log_dir():
    path = HERE / "logs"
    path.mkdir(exist_ok=True)
    return path


def stamp():
    return time.strftime("%Y-%m-%dT%H:%M:%S")


def say(role, text):
    print(f"{stamp()} [{role}] {text}", flush=True)


# ---- roles -------------------------------------------------------------------

def broker_argv(where):
    """The Mac's broker stands alone; the devbox's links upstream to it through the tunnel.

    Objects on each machine talk to their own local broker, so calls between two
    devbox objects stay on the devbox.  Only traffic with a Mac object, or the
    coordinator, crosses the tunnel.  The token comes from the token file, so it
    never appears in a process list.
    """
    argv = [str(smt_binary()), "broker", "--listen", f"{LOOPBACK}:{CONFIG['broker_port']}",
            "--token-file", str(token_path()), "--name", where]
    if where == "mac":
        return argv
    else:
        return argv + ["--upstream", f"smt://{LOOPBACK}:{CONFIG['upstream_port']}"]


def run_broker(args):
    read_token()
    argv = broker_argv(args.where)
    os.execv(argv[0], argv)


def run_coordinator(_args):
    env = runtime_env(read_token())
    binary = smt_binary()
    argv = [str(binary), "coordinator", "--main", "", "--port", str(CONFIG["coordinator_port"]),
            "--path", str(REPO), "--path", str(HERE / "classes")]
    os.chdir(secret_dir())
    os.execve(str(binary), argv, env)


def run_worker(args):
    env = runtime_env(read_token())
    binary = smt_binary()
    argv = [str(binary), "worker", "--coordinator", coordinator_url(), "--no-listen", "--host", f"{args.where}-{platform.node()}"]
    memory = CONFIG.get("worker_memory", {}).get(args.where)
    if memory:
        argv += ["--memory-limit", str(memory["limit_mb"]), "--memory-reserve", str(memory["reserve_mb"])]
    else:
        pass
    os.chdir(secret_dir())
    os.execve(str(binary), argv, env)


def tunnel_argv():
    """The tunnel's ssh command.

    -tt and a remote command give the connection an interactive session, which
    makes both OpenSSH ends set TCP_NODELAY.  Under -N neither end does, and
    Nagle's algorithm holds the second of two quick writes (an HTTP body after
    its headers, a broker frame after another) for a full round trip.
    sleep exits when the session's terminal closes with the connection.
    """
    c = CONFIG
    return [
        "ssh", "-tt",
        "-o", "BatchMode=yes",
        "-o", "ExitOnForwardFailure=yes",
        "-o", "ServerAliveInterval=5",
        "-o", "ServerAliveCountMax=3",
        "-o", "ClearAllForwardings=no",
        "-R", f"{LOOPBACK}:{c['coordinator_port']}:{LOOPBACK}:{c['coordinator_port']}",
        "-R", f"{LOOPBACK}:{c['upstream_port']}:{LOOPBACK}:{c['broker_port']}",
        c["devbox_host"],
        "sleep", "infinity",
    ]


def run_tunnel(_args):
    """Keep the SSH connection up; restart it whenever it drops."""
    child = None

    def stop(_signum, _frame):
        if child is not None and child.poll() is None:
            child.terminate()
        else:
            pass
        raise SystemExit(0)

    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    while True:
        say("tunnel", "connecting: " + " ".join(tunnel_argv()))
        started = time.time()
        child = subprocess.Popen(tunnel_argv(), stdin=subprocess.DEVNULL)
        code = child.wait()
        say("tunnel", f"ssh exited with status {code} after {time.time() - started:.1f}s; reconnecting in {CONFIG['tunnel_restart_seconds']}s")
        time.sleep(CONFIG["tunnel_restart_seconds"])


def remote(*words):
    return ["ssh", "-o", "BatchMode=yes", CONFIG["devbox_host"], *words]


DEVBOX_SESSIONS = (("smt-broker", "broker"), ("smt-worker", "worker"))


def remote_start(session, role):
    d = CONFIG["devbox_dir"]
    return remote("screen", "-dmS", session, "-L", "-Logfile", f"{d}/logs/{role}.log",
                  "python3", f"{d}/smtnode.py", role, "--where", "devbox")


def remote_stop(session):
    return remote("screen", "-S", session, "-X", "quit")


def remote_sigterm(role):
    """SIGTERM our devbox process for role.

    screen quit sends SIGHUP: a worker dies of it leaving its objects running
    (as after a crash).  SIGTERM makes a worker stop its objects first, and
    stops the broker.
    """
    d = CONFIG["devbox_dir"]
    return remote("pkill", "-TERM", "-f", f"{d}/build/smt-linux-arm64 {role}")


def stop_devbox():
    for session, role in reversed(DEVBOX_SESSIONS):
        subprocess.run(remote_sigterm(role), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(1 if role == "broker" else 6)
        subprocess.run(remote_stop(session), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def wait_for_port(port, seconds):
    deadline = time.time() + seconds
    while time.time() < deadline:
        try:
            with socket.create_connection((LOOPBACK, port), timeout=1):
                return True
        except OSError:
            time.sleep(0.2)
    return False


def spawn_local(role, *extra):
    log = open(log_dir() / f"{role}.log", "ab")
    proc = subprocess.Popen([sys.executable, str(HERE / "smtnode.py"), role, *extra], stdout=log, stderr=subprocess.STDOUT,
                            start_new_session=True)
    say("up", f"started {role} {' '.join(extra)} as pid {proc.pid}; log {log.name}")
    return proc


def run_up(_args):
    ensure_token()
    procs = {}
    procs["broker"] = spawn_local("broker", "--where", "mac")
    if not wait_for_port(CONFIG["broker_port"], 10):
        raise SystemExit(f"smtnode: the broker did not listen on {LOOPBACK}:{CONFIG['broker_port']} within 10s; see {log_dir() / 'broker.log'}")
    else:
        pass
    procs["coordinator"] = spawn_local("coordinator")
    if not wait_for_port(CONFIG["coordinator_port"], 20):
        raise SystemExit(f"smtnode: coordinator did not listen on {LOOPBACK}:{CONFIG['coordinator_port']} within 20s; see {log_dir() / 'coordinator.log'}")
    else:
        pass
    procs["worker-mac"] = spawn_local("worker", "--where", "mac")
    procs["tunnel"] = spawn_local("tunnel")
    (secret_dir() / "pids.json").write_text(json.dumps({k: p.pid for k, p in procs.items()}))
    stop_devbox()
    for session, role in DEVBOX_SESSIONS:
        subprocess.run(remote_start(session, role), check=True)
        say("up", f"devbox {role} started in screen session {session}")
    if not wait_for_workers(2, 60):
        raise SystemExit(f"smtnode: two workers did not register within 60s; see {log_dir() / 'tunnel.log'} and the devbox logs")
    else:
        say("up", "both workers registered")
    say("up", f"coordinator UI {coordinator_url()}/  (bearer token in {token_path()})")


def wait_for_workers(count, seconds):
    deadline = time.time() + seconds
    while time.time() < deadline:
        try:
            if json.loads(http("/metrics", timeout=5)).get("workerCount", 0) >= count:
                return True
            else:
                pass
        except (urllib.error.URLError, OSError, ValueError):
            pass
        time.sleep(1)
    return False


def post_shutdown(name, port):
    """Ask the coordinator to stop its object processes and exit."""
    request = urllib.request.Request(f"http://{LOOPBACK}:{port}/shutdown", data=b"", method="POST",
                                     headers={"Authorization": f"Bearer {read_token()}"})
    try:
        urllib.request.urlopen(request, timeout=10).read()
        say("down", f"{name} on port {port} accepted /shutdown")
    except (urllib.error.URLError, OSError) as error:
        say("down", f"{name} on port {port} did not take /shutdown ({error}); stopping its process instead")


def run_down(_args):
    """Workers first (SIGTERM makes each stop its objects), then the coordinator, the broker and the tunnel.

    Objects run in their own process groups, so killing a worker's group does
    not reach them; the worker's SIGTERM handler stops them deliberately.
    """
    pids = secret_dir() / "pids.json"
    local = json.loads(pids.read_text()) if pids.exists() else {}
    subprocess.run(remote_sigterm("worker"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if "worker-mac" in local:
        try:
            os.kill(local["worker-mac"], signal.SIGTERM)
            say("down", f"sent SIGTERM to the mac worker (pid {local['worker-mac']})")
        except ProcessLookupError:
            say("down", f"mac worker (pid {local['worker-mac']}) was not running")
    else:
        pass
    time.sleep(6)
    post_shutdown("coordinator", CONFIG["coordinator_port"])
    time.sleep(2)
    stop_devbox()
    if pids.exists():
        for role, pid in json.loads(pids.read_text()).items():
            try:
                os.killpg(pid, signal.SIGTERM)
                say("down", f"stopped {role} (process group {pid})")
            except ProcessLookupError:
                say("down", f"{role} (pid {pid}) was not running")
        pids.unlink()
    else:
        say("down", f"no {pids}; nothing local to stop")


def http(path, body=None, timeout=60):
    token = read_token()
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(coordinator_url() + path, data=data, method="GET" if body is None else "POST",
                                     headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return response.read().decode()


def run_ping(_args):
    """Time GET /ping on the coordinator from this host (through the -R forward when run on the devbox)."""
    samples = []
    for _ in range(10):
        started = time.perf_counter()
        http("/ping", timeout=10)
        samples.append((time.perf_counter() - started) * 1000)
    samples.sort()
    print(f"{platform.node()} -> coordinator /ping: median {samples[len(samples) // 2]:.1f} ms, max {samples[-1]:.1f} ms")


def run_eval(args):
    code = args.code if args.code is not None else Path(args.file).read_text()
    try:
        print(http("/eval", {"code": code}, timeout=args.timeout))
    except urllib.error.HTTPError as error:
        print(f"HTTP {error.code}: {error.read().decode()}")
        raise SystemExit(1)


def run_get(args):
    body = http(args.path)
    if args.brief:
        data = json.loads(body)
        print(json.dumps({k: v for k, v in data.items() if k != "objects"}))
    else:
        print(body)


def listeners():
    """Every listening TCP socket on this host as (address, program)."""
    if local_goos() == "darwin":
        out = subprocess.run(["lsof", "-nP", "-iTCP", "-sTCP:LISTEN", "-F", "cn"], capture_output=True, text=True).stdout
        rows, command = [], ""
        for line in out.splitlines():
            if line.startswith("c"):
                command = line[1:]
            elif line.startswith("n"):
                rows.append((line[1:], command))
            else:
                pass
        return rows
    else:
        out = subprocess.run(["ss", "-ltnpH"], capture_output=True, text=True).stdout
        rows = []
        for line in out.splitlines():
            fields = line.split()
            rows.append((fields[3], fields[5] if len(fields) > 5 else "?"))
        return rows


def is_loopback_addr(addr):
    host = addr.rsplit(":", 1)[0].strip("[]")
    return host.startswith("127.") or host in ("::1", "localhost") or host.endswith("%lo")


def run_exposure(_args):
    """Fail if any smt or ssh process of ours listens beyond loopback."""
    ours = ("smt", "ssh")
    ports = {str(CONFIG[k]) for k in ("coordinator_port", "broker_port", "upstream_port")}
    bad = []
    for addr, program in listeners():
        port = addr.rsplit(":", 1)[-1]
        mine = any(tag in program for tag in ours) or port in ports
        if mine:
            state = "loopback" if is_loopback_addr(addr) else "EXPOSED"
            print(f"{state:8} {addr:28} {program}")
            if state == "EXPOSED" and "sshd" not in program:
                bad.append(addr)
            else:
                pass
        else:
            pass
    if bad:
        raise SystemExit(f"smtnode: exposed listeners: {bad}")
    else:
        print(f"{platform.node()}: every cluster listener is loopback-only")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="role", required=True)
    sub.add_parser("token").set_defaults(fn=lambda _a: print(token_path()) if ensure_token() else None)
    n = sub.add_parser("broker")
    n.add_argument("--where", choices=["mac", "devbox"], required=True)
    n.set_defaults(fn=run_broker)
    sub.add_parser("coordinator").set_defaults(fn=run_coordinator)
    w = sub.add_parser("worker")
    w.add_argument("--where", choices=["mac", "devbox"], required=True)
    w.set_defaults(fn=run_worker)
    sub.add_parser("tunnel").set_defaults(fn=run_tunnel)
    sub.add_parser("up").set_defaults(fn=run_up)
    sub.add_parser("down").set_defaults(fn=run_down)
    e = sub.add_parser("eval")
    e.add_argument("code", nargs="?")
    e.add_argument("--file")
    e.add_argument("--timeout", type=float, default=120)
    e.set_defaults(fn=run_eval)
    g = sub.add_parser("get")
    g.add_argument("path")
    g.add_argument("--brief", action="store_true", help="drop the per-object list from /metrics")
    g.set_defaults(fn=run_get)
    sub.add_parser("exposure").set_defaults(fn=run_exposure)
    sub.add_parser("ping").set_defaults(fn=run_ping)
    args = parser.parse_args()
    args.fn(args)


if __name__ == "__main__":
    main()
