# ServiceTalk across a Mac and a Linux devbox, over SSH only

## Results (11 December 2026)

- One cluster runs across the Mac (darwin/arm64) and the devbox (Linux
  aarch64, Ubuntu 22.04) joined by one SSH connection. Every listener on both
  machines binds 127.0.0.1; `check.xsh` verifies this on both and passed after
  every restart.
- Workers open no port. They take spawn requests on their NATS subject, so all
  traffic in the SSH connection is dialled from the devbox end (two `-R`
  forwards, no `-L`).
- Live resilience test (`tests/resilience.py`), 8 of 8 cases passing:
  with the SSH link cut, 4 of 4 spawns go to the Mac with no errors; the devbox
  worker re-registers about 23 s after the cut; a devbox object keeps its
  state across the outage; 6 of 6 spawns reach the devbox again. With the
  devbox worker killed without warning, 4 of 4 spawns go to the Mac with no
  errors, the worker's object keeps running and answering, and a restarted
  worker registers and receives 6 of 6 spawns.
- A spawn sent just after the devbox worker died (`tests/dead_worker_spawn.py`)
  takes 0.12 s when the broker answers "no responders" and 5.1 s when it
  does not (the acknowledgement timeout). Before the acknowledgement it took
  80 s, the whole spawn timeout. Why the broker is sometimes silent: see
  "Requests lost when a devbox subscriber dies" below.
- Calls to a devbox object took 2.9–3.2 s and now take 2.1 s; devbox spawns
  took 965 ms and now take 726 ms; an HTTP request from the devbox to the
  coordinator took 395 ms and now takes 205 ms. The cause was Nagle's
  algorithm on the SSH connection; see "Where a devbox call's time goes".

### Requests lost when a devbox subscriber dies (`tests/dead_worker_probe.py --trace`)

The Mac hub learns that a devbox client has unsubscribed only when the leaf
server's `LS-` message for that subject arrives through the tunnel. Until
then the hub still sees interest on the leaf link and forwards each request
there; the leaf server, which no longer has a subscriber, drops it and
sends nothing back. "No responders" is only produced by the server the
requester is connected to, and only when that server sees no interest at all.

Measured by sending a request to the devbox worker's spawn subject every
50 ms while its screen session was quit, with the hub's protocol trace on:

| Tunnel | Requests answered | Lost (timed out) | No responders |
| --- | --- | --- | --- |
| `ssh -N` (Nagle on) | 86 | 7, sent within about 350 ms | 143 |
| `ssh -tt` (Nagle off) | 81 | 4, sent within about 200 ms | 151 |

In the trace the hub forwards the last request at 18:54:26.222943 and
receives `LS- smt.macdevbox.worker.58cd027989f5cc15.spawn` at
18:54:26.259896; every request after that gets "no responders" at once. The
window is a one-way trip in each direction: requests already on their way to
the devbox when the subscriber died, and requests sent while the `LS-` was on
its way back. It cannot be closed from outside NATS. A spawn sent right after
the `ssh` that quit the worker returned raced that `LS-` (both cross the
same tunnel), which is why `dead_worker_spawn.py` saw both outcomes. The
acknowledgement timeout covers spawns; a call to an object that dies in this
window waits for its call timeout in the same way.
- Test suites: the full Mac suite passes (`go test .`, 88.5 s), including the
  three macOS terminal and working-directory tests that failed before this
  work. On the devbox every test passes except
  `TestRunnableExamplesCatalogAndIsolation`, which needs a Go toolchain the
  devbox lacks (see Open items). The tree builds and vets for `GOOS=windows`;
  the Windows test binary builds but has not been run on Windows.

### Timings on this link (`tests/first_call_timing.py`, `tests/upload_timing.py`)

The network round trip between the Mac and the devbox is about 195 ms (a NATS
request to the devbox worker and its acknowledgement).

| Measured from the coordinator's HTTP API, median of 5 objects | Mac object | devbox object, `ssh -N` | devbox object, `ssh -tt` |
| --- | --- | --- | --- |
| Spawn | 111 ms | 965 ms | 726 ms |
| Call 1 (`os`) | 219 ms | 3,249 ms | 2,189 ms |
| Calls 2, 3, 4 (`os`) | 223 ms | 2,902–3,006 ms | 2,093–2,112 ms |

The slow call is not a first-call cost: every call is slow.

| `POST /deregister` from the devbox over one kept-alive connection, median of 5 | `ssh -N` | `ssh -tt` |
| --- | --- | --- |
| 46-byte body | 394 ms | 205 ms |
| 120,046-byte body | 400 ms | 210 ms |

Source bundle: 48 files, 0.11 MB as JSON, sent to workers by digest and
fetched once.

### Where a devbox call's time goes (`tests/call_trace.py`, `tests/tunnel_capture.py`)

`WhereAmI>>os` is `('/proc/version' fileExists) ifTrue: [ 'linux' ] ifFalse:
[ 'darwin' ]`. Each block literal is spawned as its own `__block__` process
on every evaluation: the object sends `POST /spawn` to the coordinator, the
coordinator sends the spawn to the object's worker over NATS, the worker
starts the process and polls `GET /registry?id=` until the new process has
registered, and only then is `value` sent to the block. One call is two
spawns. On the Mac each spawn takes about 110 ms, which is the whole 220 ms
call.

Hub trace of one devbox call after the tunnel change (2,157 ms in all):

| ms | Step |
| --- | --- |
| 0 → 297 | Call crosses to the devbox; the object's spawn request for the first block, which carries the 0.11 MB source bundle, crosses back. |
| 297 → 503 | Coordinator sends the spawn to the devbox worker; acknowledgement returns (one round trip). |
| 503 → 1,015 | Worker starts the block process; the process registers with the coordinator over a new HTTP connection through the tunnel; the worker's registry poll sees it; the result returns. |
| 1,015 → 1,229 | Coordinator answers the object; the object's spawn request for the second block arrives. |
| 1,229 → 1,950 | Second block spawn, same steps (721 ms). |
| 1,950 → 2,157 | Coordinator answers the object; the object sends `value` to the block on the devbox and its answer returns. |

Before the change each step that crosses the tunnel took one extra round
trip. The packet capture on the devbox showed why: a client writes an HTTP
request's headers and body separately; sshd sent the headers at once and
held the 46-byte body until the Mac acknowledged the headers, one round trip
later, and the reply came one round trip after that. The hub does the same
on the Mac side when it writes `LS+` for a reply inbox and then the spawn
message, which is why a spawn acknowledgement took 380 ms instead of 190 ms.
This is Nagle's algorithm. OpenSSH sets `TCP_NODELAY` on its socket only for
an interactive session; `ssh -N` opens no session, so neither end set it. The
tunnel now runs `ssh -tt ... devbox sleep infinity`: the session's terminal
makes both the client and sshd set `TCP_NODELAY`, and `sleep` exits when the
terminal closes with the connection (checked after a tunnel cut: one `sleep`,
a child of the sshd holding the forwards).

Connection reuse was not a factor: over 5 calls the devbox opened 2 new
connections to the coordinator per call (`tests/conn_count.py`), one for
each new block process registering; the object's and worker's connections
were reused.

## Topology

| Machine | Process | Address | Started by |
| --- | --- | --- | --- |
| Mac | NATS hub, client port | 127.0.0.1:18442 | `smtnode.py nats --where mac` |
| Mac | NATS hub, leaf-node port | 127.0.0.1:18444 | same process |
| Mac | coordinator (HTTP, web UI) | 127.0.0.1:18440 | `smtnode.py coordinator` |
| Mac | worker, no port | none | `smtnode.py worker --where mac` |
| Mac | SSH supervisor | none (ssh client) | `smtnode.py tunnel` |
| devbox | NATS leaf, client port | 127.0.0.1:18442 | screen `smt-nats` |
| devbox | `-R` forward to coordinator | 127.0.0.1:18440 (sshd) | the SSH connection |
| devbox | `-R` forward to hub leaf port | 127.0.0.1:18444 (sshd) | the SSH connection |
| devbox | worker, no port | none | screen `smt-worker` |

The SSH connection: `ssh -tt -o BatchMode=yes -o ExitOnForwardFailure=yes -o
ServerAliveInterval=5 -o ServerAliveCountMax=3 -R 127.0.0.1:18440:127.0.0.1:18440
-R 127.0.0.1:18444:127.0.0.1:18444 devbox sleep infinity`, with stdin from
`/dev/null`. `-tt` is there for `TCP_NODELAY` (see "Where a devbox call's time
goes"). The supervisor restarts it 3 s after it exits. The devbox sshd has `gatewayports no`, so the remote forwards
are loopback-only there too.

Authentication: one random token, `/Users/jer/.config/servicetalk-ssh/token`
on the Mac and `/home/ubuntu/.config/servicetalk-ssh/token` on the devbox (both
0600). It is the coordinator and worker bearer token (`SMT_AUTH_TOKEN`), the
NATS client token, and the leaf-node password. Logs show the NATS URL with the
credential replaced by `REDACTED`.

## Commands

All scripts are in this directory and run with `/Users/jer/.local/bin/xsh <absolute path>`.

| Script | What it does |
| --- | --- |
| `build.xsh` | Builds `smt` and `nats-server` for darwin/arm64 and linux/arm64 into `build/`. |
| `deploy.xsh` | Copies the Linux binaries, `smtnode.py`, `cluster.json` and the token to `/home/ubuntu/servicetalk-ssh` (via `.new` and rename, since Linux will not overwrite a running binary). |
| `up.xsh` | Starts the Mac side, the tunnel, then the devbox leaf and worker; waits until both workers register. |
| `down.xsh` | SIGTERM to both workers (each stops its objects), `/shutdown` to the coordinator, then stops NATS on both machines and the tunnel. |
| `check.xsh` | Exposure check on both machines, coordinator metrics, devbox worker start line. |
| `status.xsh` | Which cluster processes run on each machine. |
| `worker-devbox-stop.xsh`, `worker-devbox-start.xsh` | Kill the devbox worker abruptly (screen quit, SIGHUP; its objects keep running) and start it again. |
| `rotate-token.xsh` | New token on both machines; run between `down.xsh` and `up.xsh`. |
| `linux-tests.xsh` | Cross-compiles the Go test binary and runs the whole suite on the devbox from an rsynced copy of the tree. |
| `linux-test-examples.xsh` | Reruns the runnable-examples test verbosely on the devbox. |
| `probe-devbox.xsh` | Read-only look at the devbox: OS, toolchains, listeners, sshd forwarding settings. |

`python3 smtnode.py eval 'WhereAmI new describe'`, `smtnode.py get /metrics --brief`
and `smtnode.py ping` work against the running cluster.

Measurement scripts in `tests/`, run with `python3` from this directory:

| Script | What it measures |
| --- | --- |
| `resilience.py` | The 8 link-cut and worker-kill cases. |
| `first_call_timing.py [n]` | Spawn and calls 1–4 for n fresh objects on each machine. |
| `call_trace.py mac\|devbox` | Every NATS message one call causes, from the hub's protocol trace. |
| `dead_worker_probe.py [--trace]` | Requests to the devbox worker's spawn subject every 50 ms while its screen is quit. |
| `dead_worker_spawn.py` | Spawn times right after the devbox worker is quit. |
| `tunnel_capture.py` | tcpdump on the devbox of a few HTTP requests through the tunnel. |
| `upload_timing.py` (on the devbox) | HTTP request time to the coordinator by body size over one connection. |
| `conn_count.py [n]` | New devbox connections to the coordinator per call. |

`call_trace.py` and `dead_worker_probe.py --trace` turn the hub's trace on
by appending `debug`/`trace` to its config and sending SIGHUP (a reload), and
turn it off the same way. `natsprobe/` is the Go request loop they use.

## Cases found and what changed

| Case seen | Cause | Change |
| --- | --- | --- |
| The NATS token appeared in coordinator and worker logs. | The connect URL was logged as is. | `natsURLForLog` redacts credentials; the token was rotated. |
| Evals timed out (30 s) when blocks landed on the devbox. | Blocks were placed least-loaded, so a block could run across the link from the object whose fields it touches. | `preferWorker`: a block is spawned on its owner's worker. |
| 3 of 6 spawns failed after the devbox worker died. | The coordinator kept routing to it until the 30 s eviction. | A worker that cannot be reached is evicted at once and the spawn moves to the next worker, then to the coordinator host. |
| Devbox calls took 6.3 s. | Every message went through the Mac hub. | NATS leaf node on the devbox. |
| `exec format error` for a C class on Linux. | A Mach-O binary copied with the sources looked up to date (mtime only). | Foreign binaries are checked for target OS and architecture (ELF, Mach-O, PE headers). |
| Objects died when the devbox worker's screen session was closed. | Children shared the worker's process group. | Worker children get their own process group (`Setpgid`; `CREATE_NEW_PROCESS_GROUP` on Windows). |
| `screen -X quit` left the devbox nats-server running. | nats-server takes SIGHUP as "reload". | `down` sends SIGTERM to the exact binary path. |
| Copying a new binary over a running one failed on Linux. | ETXTBSY. | Deploy copies to `.new` and renames. |
| A cache test failed on its second Mac run. | macOS `os.UserCacheDir` ignores `XDG_CACHE_HOME`. | Tests isolate `HOME` as well. |
| Terminal tests failed on macOS ("does not support deadline", then no output). | macOS cannot poll ptys, so a non-blocking pty returns EAGAIN to every read. | The pty stays blocking on macOS; input writes are bounded by a goroutine there. |
| A process test failed on macOS. | `/var` is `/private/var`; the child reports the resolved path. | The test compares against the resolved temp directory. |
| The Mac needed a `-L` forward into the devbox for spawns. | Workers took spawns only over HTTP. | Spawns over NATS on `smt.<cluster>.worker.<id>.spawn`; bundles by digest, fetched once from `GET /source-bundle`; `smt worker --no-listen`. |
| A spawn after the devbox worker died waited 80 s, then went to the Mac. | The hub forwards to the leaf until the leaf's `LS-` arrives, and the leaf drops requests for a subject nobody holds without answering. | The worker acknowledges each spawn request at once; no acknowledgement within 5 s (`SMT_WORKER_ACK_TIMEOUT_MS`) evicts it. |
| Every request across the tunnel took two round trips. | Nagle's algorithm on the SSH connection: `ssh -N` sets no `TCP_NODELAY`. | The tunnel runs `ssh -tt ... sleep infinity`. |
| Portless workers cannot take `POST /shutdown`. | `down` used each worker's HTTP port. | A worker stops its objects and exits on SIGTERM or interrupt; `down` signals the workers first. A hangup (`screen -X quit`) or crash still leaves the objects running. |

## Open items

- `TestRunnableExamplesCatalogAndIsolation` fails on the devbox because it has
  no Go toolchain on `PATH`; the cross-compiled test binary runs examples that
  call `go`. The examples now report the exit code and output.
- What is left of a 2.1 s devbox call, largest first:
  - Two block processes are spawned per `os` call, though only one block
    runs: 1.44 s of the 2.16 s on the devbox, and the whole 220 ms on the
    Mac. Inlining literal blocks given to `ifTrue:ifFalse:`, `and:`, `or:`
    and `whileTrue:` would remove those spawns, but it ends the rule that
    every block is its own object, so it is not done.
  - Each devbox spawn waits for the new process to register over a new
    HTTP connection through the tunnel, and for the worker's next registry
    poll across the tunnel to see it. A local ready signal from the process
    to its worker, with the registration carried in the spawn reply, would
    remove those trips; the saving is estimated, not measured, at 0.3–0.4 s
    per devbox spawn.
  - Objects still send the full 0.11 MB source bundle with each spawn
    request to the coordinator (about 0.1 s here in the first step of the
    trace); sending the digest, as the coordinator now does to workers,
    would remove it.
- Workers still heartbeat and fetch bundles over the coordinator's HTTP, and
  objects register there, so a worker needs outbound access to the
  coordinator's HTTP as well as NATS. Moving heartbeats and registration onto
  NATS would leave NATS as the only connection a cloud or Windows worker needs.
- Nothing has run on Windows yet.
- Objects that only some workers can run (hardware): see
  `HARDWARE-OBJECTS-PLAN.md`.
