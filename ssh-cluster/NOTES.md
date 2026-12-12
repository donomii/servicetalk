# ServiceTalk across a Mac and a Linux devbox, over SSH only

## Results (11 December 2026)

- One cluster runs across the Mac (darwin/arm64) and the devbox (Linux
  aarch64, Ubuntu 22.04) joined by one SSH connection. Every listener on both
  machines binds 127.0.0.1; `check.xsh` verifies this on both and passed after
  every restart.
- NATS is gone. Both machines run ServiceTalk's own broker (`smt broker`,
  package `broker/`); the devbox broker links to the Mac broker through the
  tunnel. Every result below was measured on it unless marked NATS.
- Workers open no port. They take spawn requests on their broker subject, so all
  traffic in the SSH connection is dialled from the devbox end (two `-R`
  forwards, no `-L`).
- No request is lost when a devbox subscriber dies: 0 of 236 in
  `tests/dead_worker_probe.py`, against 4 of 236 under NATS. See "Requests
  lost when a devbox subscriber dies".
- Live resilience test (`tests/resilience.py`), 8 of 8 cases passing:
  with the SSH link cut, 4 of 4 spawns go to the Mac with no errors; the devbox
  worker re-registers about 23 s after the cut; a devbox object keeps its
  state across the outage; 6 of 6 spawns reach the devbox again. With the
  devbox worker killed without warning, 4 of 4 spawns go to the Mac with no
  errors, the worker's object keeps running and answering, and a restarted
  worker registers and receives 6 of 6 spawns.
- Blocks are spawned by their owner's worker directly, new processes register
  over the broker, and a worker learns that its new process is ready from the
  process itself (see "Spawns that stay on the worker's machine"). Calls to a
  devbox object went from 1.88 s to 0.58 s and calls to a Mac object from
  220 ms to 21 ms; spawns went from 663 ms to 385 ms (devbox) and from 111 ms
  to 12 ms (Mac).
- A spawn sent just after the devbox worker died (`tests/dead_worker_spawn.py`)
  takes 0.02 s, 4 of 4, and lands on the Mac (0.11 s before the change above). Under NATS it took 0.12 s or
  5.1 s (the acknowledgement timeout), depending on whether NATS answered "no
  responders"; before the acknowledgement it took 80 s, the whole spawn
  timeout.
- Work spills over by memory (12 December). A task of 32 objects holding
  1 GB of random bytes each, 32 GB in all, more than the Mac's 23.8 GB
  available, ran to completion: 12 GB on the Mac until it reached its
  reserve, 20 GB on the devbox, 32 of 32 objects answering at the end. Before
  the change placement ignored memory (16 of 16 chunks went to the devbox in
  one run). See "Memory: work spills to machines with room".
- Calls to a devbox object took 2.9–3.2 s, then 2.1 s after the Nagle fix
  (NATS), then 1.85–1.90 s on the broker, and take 0.58 s with direct block
  spawns; devbox spawns took 965 ms, then 726 ms, then 649–663 ms, and take
  385 ms. An HTTP request from the devbox to the
  coordinator took 395 ms and now takes 205 ms. The Nagle fix is explained in
  "Where a devbox call's time goes"; why the broker is faster than NATS here
  has not been measured.

### Requests lost when a devbox subscriber dies (`tests/dead_worker_probe.py --trace`)

Measured by sending a request to the devbox worker's spawn subject every
50 ms while its screen session was quit, with the Mac broker's trace on:

| Broker, tunnel | Requests answered | Lost (timed out) | No responders |
| --- | --- | --- | --- |
| NATS, `ssh -N` (Nagle on) | 86 | 7, sent within about 350 ms | 143 |
| NATS, `ssh -tt` (Nagle off) | 81 | 4, sent within about 200 ms | 151 |
| `smt broker`, `ssh -tt`, run 1 | 81 | 0 | 155 |
| `smt broker`, `ssh -tt`, run 2 | 78 | 0 | 158 |

Why NATS lost them: the Mac hub learned that a devbox client had
unsubscribed only when the leaf's `LS-` for that subject arrived through the
tunnel. Until then the hub forwarded each request to the leaf, and the
leaf, with no subscriber left, dropped it without an answer. NATS produces
"no responders" only on the server the requester is connected to, and only
when that server sees no interest at all. The window was a one-way trip in
each direction.

What `smt broker` does instead, as seen in its trace (run 2):

- A broker answers any request it receives for a subject with no local
  subscriber. The devbox broker therefore answers "no responders" back up
  the link for each of the 3 requests that were on their way down when the
  worker died (20:31:37.070, .123, .172); they arrive about one round trip
  after they were sent.
- The Mac broker records which connection each request went to. When the
  devbox's `UNSUB` arrives (20:31:37.031), every request sent after that
  gets "no responders" from the Mac broker at once.
- A request whose holder disconnects before replying gets "responder gone"
  at once (4 such answers at 20:31:37.031, for requests from the devbox
  worker itself, which had gone too, so they went to nobody).

A call to an object that dies mid-call now ends with "responder gone"
instead of waiting for its call timeout. The spawn acknowledgement stays: it
covers a worker that is connected but stuck.
- Test suites: the full Mac suite passes (`go test ./...`: `smt` 67.9 s,
  `smt/broker` 0.7 s; `go test -race -count=3 ./broker` passes), and `go vet`
  passes for macOS and Windows. The Mac suite includes the three macOS
  terminal and working-directory tests that failed before this work. On the
  devbox, before the broker change (not rerun since), every test passed except
  `TestRunnableExamplesCatalogAndIsolation`, which needs a Go toolchain the
  devbox lacks (see Open items). The tree builds and vets for `GOOS=windows`;
  the Windows test binary builds but has not been run on Windows.

### Timings on this link (`tests/first_call_timing.py`, `tests/upload_timing.py`)

The network round trip between the Mac and the devbox is about 180–195 ms (a
request to the devbox worker and its acknowledgement).

| Measured from the coordinator's HTTP API, median of 5 objects | NATS, `ssh -N` | NATS, `ssh -tt` | `smt broker` | `smt broker`, direct block spawns |
| --- | --- | --- | --- | --- |
| devbox spawn | 965 ms | 726 ms | 663 ms | 385 ms |
| devbox call 1 (`os`) | 3,249 ms | 2,189 ms | 1,903 ms | 578 ms |
| devbox calls 2, 3, 4 (`os`) | 2,902–3,006 ms | 2,093–2,112 ms | 1,872–1,884 ms | 578–585 ms |
| Mac spawn | 111 ms | 111 ms | 111 ms | 12 ms |
| Mac calls 1–4 (`os`) | 219–223 ms | 219–223 ms | 219–223 ms | 21 ms |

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
coordinator sends the spawn to the object's worker over the broker, the worker
starts the process and polls `GET /registry?id=` until the new process has
registered, and only then is `value` sent to the block. One call is two
spawns. On the Mac each spawn takes about 110 ms, which is the whole 220 ms
call.

### Spawns that stay on the worker's machine

Before this change each block spawn from a devbox object went object →
coordinator (Mac) → devbox worker → coordinator → object, and the worker
learned the new process had registered by polling `GET /registry?id=` every
100 ms, over a new HTTP connection through the tunnel for the registration
and the polls. On the Mac the same poll sleep was most of a 110 ms spawn.
Now:

- An object on a worker sends a block spawn to its own worker's spawn
  subject (`spawnOnOwnWorker`, `spawn_direct.go`), naming the source bundle
  by digest; the worker has it cached from the parent. If the worker cannot
  be reached (no responders, responder gone, no acknowledgement), the spawn
  goes to the coordinator as before.
- A new process registers on `smt.<cluster>.coordinator.register` over the
  broker connection it already holds, and falls back to `POST /register`.
- It then publishes its id on `smt.<cluster>.worker.<id>.ready`; the worker
  answers the spawn on that signal. The registry poll stays as a fallback,
  once a second when the worker has the broker. A process that exits before
  it is ready fails the spawn at once with its exit status; before, the
  worker polled until the 75 s spawn timeout.

Spawn semantics are unchanged: a spawn returns once the object has
registered with the coordinator. The coordinator's spawn counters no longer
count block spawns made directly by a worker.

Mac broker trace of one devbox call after this change (780 ms; untraced
calls take 578 ms):

| ms | Step |
| --- | --- |
| 0 → 302 | Call crosses to the devbox; the object asks its worker for the first block (on the devbox); the block process starts and its registration arrives at the coordinator. |
| 302 → 591 | Registration answer returns; the block runs; the second block's registration arrives. |
| 591 → 780 | Registration answer returns; the object's answer returns. |

What is left on the link is the call itself and one registration round trip
per block.

Mac broker trace of one devbox call on `smt broker` before this change
(1,875 ms in all):

| ms | Step |
| --- | --- |
| 0 → 194 | Call crosses to the devbox; the object's spawn request for the first block crosses back. |
| 194 → 377 | Coordinator sends the spawn to the devbox worker; acknowledgement returns (one round trip). |
| 377 → 845 | Worker starts the block process, which registers with the coordinator; the result returns. |
| 845 → 1,035 | Coordinator answers the object; the object's spawn request for the second block arrives. |
| 1,035 → 1,690 | Second block spawn, same steps (655 ms). |
| 1,690 → 1,875 | Coordinator answers the object; the object sends `value` to the block on the devbox and its answer returns. |

Messages between two devbox processes stay on the devbox broker and do not
appear in this trace. The first step is about 100 ms shorter than under
NATS; the cause has not been measured.

NATS hub trace of one devbox call after the tunnel change (2,157 ms in all):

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
later, and the reply came one round trip after that. The NATS hub did the
same on the Mac side when it wrote `LS+` for a reply inbox and then the spawn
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

### Memory: work spills to machines with room (`tests/memory_spill.py`)

Each worker reports how much memory it can still give new objects: the
memory the OS calls available, less a reserve it leaves to the machine, and,
with a limit, no more than the limit less what its objects hold. The
coordinator places a new object on a worker with room, and a worker below
256 MB free refuses the spawn, which then goes to the next worker. When every
worker refuses, the spawn fails with "no worker has memory" instead of
landing on the coordinator's machine. The design is in SPEC.md under
"Memory-aware placement".

Settings here (`cluster.json`, `worker_memory`): the Mac worker keeps a
10 GB reserve so the Mac stays usable; the devbox worker may hold at most
24 GB, which leaves the devbox's other services (ClickHouse, k3s) their
memory, and keeps the default reserve of a tenth of its memory (9.5 GB).

Run of 12 December, 32 objects of 1 GB of random bytes each, filled one
after another (`memory_spill.py --chunks 32 --mb 1024`, 93 s):

| | Mac | devbox |
| --- | --- | --- |
| Available before | 23,841 MB | 44,059 MB |
| Free for objects before | 13,086 MB | 24,576 MB (the limit) |
| Objects placed | 12 (12 GB) | 20 (20 GB) |
| Available with the objects held | 8,577 MB | 21,843 MB |
| Available after they stopped | 19,680 MB | 46,106 MB |

Chunks alternated between the machines until the Mac's free memory reached
0 at chunk 22. After that 10 of the last 11 went to the devbox; the one that
went to the Mac (chunk 27) went when the Mac briefly showed 459 MB free.
None failed and none was refused. The Mac ended 1.4 GB inside its 10 GB
reserve: a worker admits a spawn at 256 MB free, and the object then fills
1 GB.

What the runs showed along the way:

- A string of one repeated letter is no test on macOS: the memory
  compressor shrinks it to almost nothing. 24 such 1 GB objects put 12 on
  the Mac while its available memory fell only from 16.1 GB to 12.7 GB.
  `MemoryHog fillRandom:from:or:` fills from a 64 MB file of random bytes
  repeated, so every page differs and cannot be compressed.
- On macOS, idle objects' pages get compressed or swapped, so their resident
  size falls (in the first random run the Mac's objects went from 9.2 GB to
  4.4 GB resident) and the available figure recovers. The worker then
  accepts more. The kernel's own compressor held 11.4 GB at one point
  (`vm.compressor_bytes_used`). The Mac was also busy with other work (load
  average 50 to 95 on 15 cores).
- A live test of every worker refusing has not been run; it is covered by
  `TestSpawnFailsWhenEveryWorkerIsOutOfMemory`.

Go tests: `TestIntegrationMemorySpillsToWorkersWithRoom` runs two workers
limited to 250 MB and 2000 MB and places six 100 MB objects; the small
worker gets 2 and the large one 4. With the memory check turned off the
small worker got 3 (300 MB) and the test failed. Unit tests cover the
placement order, a worker refusing, the spawn failing when every worker
refuses, and oversized replies; `TestClientRefusesOversizedFrame` covers the
broker client.

## Topology

| Machine | Process | Address | Started by |
| --- | --- | --- | --- |
| Mac | `smt broker` | 127.0.0.1:18442 | `smtnode.py broker --where mac` |
| Mac | coordinator (HTTP, web UI) | 127.0.0.1:18440 | `smtnode.py coordinator` |
| Mac | worker, no port | none | `smtnode.py worker --where mac` |
| Mac | SSH supervisor | none (ssh client) | `smtnode.py tunnel` |
| devbox | `smt broker --upstream smt://127.0.0.1:18444` | 127.0.0.1:18442 | screen `smt-broker` |
| devbox | `-R` forward to coordinator | 127.0.0.1:18440 (sshd) | the SSH connection |
| devbox | `-R` forward to the Mac broker | 127.0.0.1:18444 (sshd) → Mac 127.0.0.1:18442 | the SSH connection |
| devbox | worker, no port | none | screen `smt-worker` |

The devbox broker dials the Mac broker as an ordinary client through the
forward and marks the connection as a link. It mirrors its local
subscriptions there (`SUB`/`UNSUB`), delivers what it can locally, and sends
the rest up the link. Reply subjects are mirrored only when a request
naming them goes up, so a call between two devbox processes sends nothing
through the tunnel (`TestLeafLocalRequestSendsNothingUpstream`). The Mac
has no separate link port any more. Trade-off: a devbox client's `Flush`
confirms its subscription on the devbox broker; the Mac broker learns of it
about half a round trip later.

The SSH connection: `ssh -tt -o BatchMode=yes -o ExitOnForwardFailure=yes -o
ServerAliveInterval=5 -o ServerAliveCountMax=3 -R 127.0.0.1:18440:127.0.0.1:18440
-R 127.0.0.1:18444:127.0.0.1:18442 devbox sleep infinity`, with stdin from
`/dev/null`. `-tt` is there for `TCP_NODELAY` (see "Where a devbox call's time
goes"). The supervisor restarts it 3 s after it exits. The devbox sshd has `gatewayports no`, so the remote forwards
are loopback-only there too.

Authentication: one random token, `/Users/jer/.config/servicetalk-ssh/token`
on the Mac and `/home/ubuntu/.config/servicetalk-ssh/token` on the devbox (both
0600). It is the coordinator and worker bearer token (`SMT_AUTH_TOKEN`) and
the broker token (`--token-file`; clients use `smt://TOKEN@127.0.0.1:18442`,
and the devbox broker presents it on its link). Logs show broker URLs with
the token replaced by `REDACTED`.

## Commands

All scripts are in this directory and run with `/Users/jer/.local/bin/xsh <absolute path>`.

| Script | What it does |
| --- | --- |
| `build.xsh` | Builds `smt` for darwin/arm64 and linux/arm64 into `build/`. |
| `deploy.xsh` | Copies the Linux binary, `smtnode.py`, `cluster.json` and the token to `/home/ubuntu/servicetalk-ssh` (via `.new` and rename, since Linux will not overwrite a running binary). |
| `up.xsh` | Starts the Mac side, the tunnel, then the devbox broker and worker; waits until both workers register. |
| `down.xsh` | SIGTERM to both workers (each stops its objects), `/shutdown` to the coordinator, then stops the brokers on both machines and the tunnel. |
| `broker-logs.xsh` | The broker log lines (not trace lines) on both machines. |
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
| `call_trace.py mac\|devbox` | Every Mac broker message one call causes, from its trace. |
| `dead_worker_probe.py [--trace]` | Requests to the devbox worker's spawn subject every 50 ms while its screen is quit. |
| `dead_worker_spawn.py` | Spawn times right after the devbox worker is quit. |
| `tunnel_capture.py` | tcpdump on the devbox of a few HTTP requests through the tunnel. |
| `upload_timing.py` (on the devbox) | HTTP request time to the coordinator by body size over one connection. |
| `conn_count.py [n]` | New devbox connections to the coordinator per call. |
| `memory_spill.py --chunks N --mb M [--letters]` | Fills N `MemoryHog` objects with M MB each (random bytes, or one letter repeated) one after another; prints where each lands and every worker's free memory; refuses stop the run; then stops them. `--stop-all` stops every `MemoryHog` a failed run left. |
| `hog_probe.py [--mb M] [--random]` | Times each call on one `MemoryHog`, including a block reading a large field. |
| `alloc_timing.py PATH` (also `alloc-timing.xsh`) | Builds and reads 1 GB in plain Python on each machine, for comparison. |

`call_trace.py` and `dead_worker_probe.py --trace` turn the Mac broker's
trace on and off with SIGUSR1 and wait for its `[broker] trace true|false`
line. `brokerprobe/` is the Go request loop `dead_worker_probe.py` uses.

## Cases found and what changed

| Case seen | Cause | Change |
| --- | --- | --- |
| The NATS token appeared in coordinator and worker logs. | The connect URL was logged as is. | `brokerURLForLog` (then `natsURLForLog`) redacts credentials; the token was rotated. |
| Evals timed out (30 s) when blocks landed on the devbox. | Blocks were placed least-loaded, so a block could run across the link from the object whose fields it touches. | `preferWorker`: a block is spawned on its owner's worker. |
| 3 of 6 spawns failed after the devbox worker died. | The coordinator kept routing to it until the 30 s eviction. | A worker that cannot be reached is evicted at once and the spawn moves to the next worker, then to the coordinator host. |
| Devbox calls took 6.3 s. | Every message went through the Mac hub. | A broker on the devbox linked to the Mac one (first a NATS leaf node, now `smt broker --upstream`). |
| `exec format error` for a C class on Linux. | A Mach-O binary copied with the sources looked up to date (mtime only). | Foreign binaries are checked for target OS and architecture (ELF, Mach-O, PE headers). |
| Objects died when the devbox worker's screen session was closed. | Children shared the worker's process group. | Worker children get their own process group (`Setpgid`; `CREATE_NEW_PROCESS_GROUP` on Windows). |
| `screen -X quit` left the devbox nats-server running. | nats-server takes SIGHUP as "reload". | `down` sends SIGTERM to the exact binary path. |
| Copying a new binary over a running one failed on Linux. | ETXTBSY. | Deploy copies to `.new` and renames. |
| A cache test failed on its second Mac run. | macOS `os.UserCacheDir` ignores `XDG_CACHE_HOME`. | Tests isolate `HOME` as well. |
| Terminal tests failed on macOS ("does not support deadline", then no output). | macOS cannot poll ptys, so a non-blocking pty returns EAGAIN to every read. | The pty stays blocking on macOS; input writes are bounded by a goroutine there. |
| A process test failed on macOS. | `/var` is `/private/var`; the child reports the resolved path. | The test compares against the resolved temp directory. |
| The Mac needed a `-L` forward into the devbox for spawns. | Workers took spawns only over HTTP. | Spawns over the broker on `smt.<cluster>.worker.<id>.spawn`; bundles by digest, fetched once from `GET /source-bundle`; `smt worker --no-listen`. |
| A spawn after the devbox worker died waited 80 s, then went to the Mac. | The NATS hub forwarded to the leaf until the leaf's `LS-` arrived, and the leaf dropped requests for a subject nobody held without answering. | First: the worker acknowledges each spawn request at once; no acknowledgement within 5 s (`SMT_WORKER_ACK_TIMEOUT_MS`) evicts it. Then: NATS replaced by `smt broker`, which answers "no responders" back up the link and "responder gone" when a holder disconnects. |
| Nothing stopped the old devbox NATS leaf after the broker change. | The new `down` knows only `smt broker`. | Stopped once by hand (SIGTERM to its binary path, then `screen -S smt-nats -X quit`). |
| Every request across the tunnel took two round trips. | Nagle's algorithm on the SSH connection: `ssh -N` sets no `TCP_NODELAY`. | The tunnel runs `ssh -tt ... sleep infinity`. |
| Chunks of memory all went to one worker, whatever memory it had: 16 of 16 to the devbox in the first run. | Placement counted only spawns in flight and spawns assigned since the worker registered; the devbox worker had registered more recently. | Memory-aware placement (`memory.go`): workers report free memory, refuse spawns below a minimum, and the coordinator places on workers with room first. |
| A 256 MB object died on the first call that ran a block. | The block read the object's field with `getVar:`; the 256 MB reply was larger than the broker's 64 MiB frame limit, so the broker closed the object's connection. | A reply too large for one frame becomes an error reply; the broker client refuses an oversized frame instead of sending it. |
| `size` on a 1 GB string of random bytes took over 30 s on the Mac (about 8 s on the devbox) and timed out. | `size` counts characters with `utf8.RuneCountInString`, which goes byte by byte through invalid UTF-8. | None in the runtime; `MemoryHog fillRandom:from:or:` returns the size it was asked for. |
| Portless workers cannot take `POST /shutdown`. | `down` used each worker's HTTP port. | A worker stops its objects and exits on SIGTERM or interrupt; `down` signals the workers first. A hangup (`screen -X quit`) or crash still leaves the objects running. |

## Open items

- `TestRunnableExamplesCatalogAndIsolation` fails on the devbox because it has
  no Go toolchain on `PATH`; the cross-compiled test binary runs examples that
  call `go`. The examples now report the exit code and output.
- What is left of a 0.58 s devbox call: the call's own round trip and one
  registration round trip for each of the two blocks. Two block processes
  are spawned per `os` call, though only one block runs. Two ways to go
  further, neither done:
  - Answer a block spawn before the coordinator confirms the registration
    (the block still registers, a moment later). That would take the call
    to about one round trip, but the registry would briefly lack objects
    that are already in use, and an object that cannot register (link down)
    would run unregistered instead of failing its spawn.
  - Inline literal blocks given to `ifTrue:ifFalse:`, `and:`, `or:` and
    `whileTrue:`. That ends the rule that every block is its own object.
- During a link outage a devbox object that creates a block now waits for
  the link (its block's registration retries until the 75 s spawn timeout)
  instead of failing the spawn at once, as it did when the spawn itself
  needed the coordinator. Not yet measured.
- Workers still heartbeat and fetch bundles over the coordinator's HTTP, and
  objects register there, so a worker needs outbound access to the
  coordinator's HTTP as well as the broker. Moving heartbeats and
  registration onto the broker would leave it as the only connection a cloud
  or Windows worker needs.
- The broker has one upstream per broker and no clustering: the Mac broker
  is a single point of failure for calls that cross the link. Calls between
  devbox processes keep working while the link is down.
- Test function and file names still say NATS (`nats_transport_test.go`,
  `embedded_nats_test.go`, `worker_nats_test.go`,
  `worker_nats_integration_test.go`, `BenchmarkNATSTraffic`,
  `TestNATSURLForLogRedactsCredentials` and others); renaming them waits for
  Jer's go-ahead.
- Left on disk, gitignored: `build/nats-server-darwin-arm64`,
  `build/nats-server-linux-arm64`, `build/natsprobe` on the Mac and
  `/home/ubuntu/servicetalk-ssh/build/nats-server-linux-arm64` on the devbox.
- Memory placement, not done:
  - An object cannot say how much memory it will need, so a burst of spawns
    all land before any of them has filled. Placing one by one, as the test
    does, works. A class-level declaration of expected memory would let the
    coordinator reserve it.
  - An object is never moved once placed. An object that grows past what
    its worker can give is not stopped; the OS swaps or kills it.
  - On macOS the worker counts objects by resident size, which leaves out
    their compressed and swapped pages. The kernel's footprint figure would
    count them but needs a call that `golang.org/x/sys` does not wrap.
  - Among workers with room, placement still rotates by spawns assigned since
    each worker registered, so a worker that has just joined gets a run of
    spawns in a row.
- `pseudocode/Wiring.pseudocode` and `pseudocode/wiring.pseudocode` (and the
  two `Workbench`/`workbench` files) are separate tracked files whose names
  differ only in case. macOS keeps one of each pair, so they always show as
  modified on the Mac.
- Nothing has run on Windows yet; the memory readings for Windows compile but
  have not run.
- Objects that only some workers can run (hardware): see
  `HARDWARE-OBJECTS-PLAN.md`.
