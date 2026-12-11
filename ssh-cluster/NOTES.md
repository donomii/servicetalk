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
  80 s, the whole spawn timeout. Both outcomes occurred on this link; the
  reason the broker sometimes stays silent for a dead worker's subject has not
  been found.
- Test suites: the full Mac suite passes (`go test .`, 88.5 s), including the
  three macOS terminal and working-directory tests that failed before this
  work. On the devbox every test passes except
  `TestRunnableExamplesCatalogAndIsolation`, which needs a Go toolchain the
  devbox lacks (see Open items). The tree builds and vets for `GOOS=windows`;
  the Windows test binary builds but has not been run on Windows.

### Timings on this link (`tests/spawn_timing.py`, `tests/bundle_and_rtt.py`)

| Measured from the coordinator's HTTP API | Mac object | devbox object |
| --- | --- | --- |
| Spawn, median of 10 | 111 ms | 1,037 ms |
| First call (`os`), median of 10 | 224 ms | 3,222 ms |

Devbox to coordinator `GET /ping` through the `-R` forward, new connection
each time: median 542 ms. Source bundle: 48 files, 0.11 MB as JSON, now
fetched once per digest instead of sent with every spawn.

Earlier, with the NATS hub alone on the Mac (no leaf on the devbox), a devbox
spawn took 2.3 s and a call 6.3 s. The leaf brought them to about 0.9 s and
2.9 s. Why a devbox call still takes about 3 s on a 0.5 s link has not been
measured; the per-request HTTP connections from new devbox object processes
back to the coordinator are the first thing to check.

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

The SSH connection: `ssh -N -o BatchMode=yes -o ExitOnForwardFailure=yes -o
ServerAliveInterval=5 -o ServerAliveCountMax=3 -R 127.0.0.1:18440:127.0.0.1:18440
-R 127.0.0.1:18444:127.0.0.1:18444 devbox`. The supervisor restarts it 3 s
after it exits. The devbox sshd has `gatewayports no`, so the remote forwards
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
| A spawn after the devbox worker died waited 80 s, then went to the Mac. | Across the leaf link the broker sometimes kept routing the dead worker's subject and sent no "no responders". | The worker acknowledges each spawn request at once; no acknowledgement within 5 s (`SMT_WORKER_ACK_TIMEOUT_MS`) evicts it. |
| Portless workers cannot take `POST /shutdown`. | `down` used each worker's HTTP port. | A worker stops its objects and exits on SIGTERM or interrupt; `down` signals the workers first. A hangup (`screen -X quit`) or crash still leaves the objects running. |

## Open items

- `TestRunnableExamplesCatalogAndIsolation` fails on the devbox because it has
  no Go toolchain on `PATH`; the cross-compiled test binary runs examples that
  call `go`. The examples now report the exit code and output.
- Why a devbox call takes about 3 s (see Timings).
- Workers still heartbeat and fetch bundles over the coordinator's HTTP, and
  objects register there, so a worker needs outbound access to the
  coordinator's HTTP as well as NATS. Moving heartbeats and registration onto
  NATS would leave NATS as the only connection a cloud or Windows worker needs.
- Nothing has run on Windows yet.
- Objects that only some workers can run (hardware): see
  `HARDWARE-OBJECTS-PLAN.md`.
