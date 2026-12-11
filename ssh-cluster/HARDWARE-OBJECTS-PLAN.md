# Plan: objects that only work on some workers (cameras and other hardware)

Status: plan only. Nothing here is implemented yet.

## Recommendation

1. No cluster-wide resource registry. Whoever needs cameras asks every worker,
   once, by starting one probe object of a class such as `CameraHost` on each
   worker. The probe enumerates the cameras on its own machine.
2. Keep the probes that found something, drop the rest. A probe with no
   cameras is simply not referenced, and pulse GC ends it after its pulse
   timeout (it can also exit straight away). Every object is an OS process, so
   an empty probe left on every worker costs a process per worker per
   hardware kind.
3. The kept probes live in an ordinary object, a `WorkerPool`, owned by the
   code that wants cameras. The pool is the only record of where cameras are,
   and only for that user. Callers filter it as they need
   (`pool select: [:host | host hasCamera: 'front-door']`).
4. When a worker joins, the pool probes that worker only, the next time it
   refreshes. When a worker leaves, nothing happens until a call to one of its
   objects fails; then the pool drops that entry.

Keeping every probe and filtering at call time is the same pool with
`keepEmpty: true`. It suits hardware that comes and goes (USB cameras) on a
small cluster; a refresh re-probes anyway, so the default stays "drop empty".

## Why this fits the existing design

- Objects are independent processes; a probe is just an object placed on a
  chosen worker. Nothing new runs on the coordinator except "list workers" and
  "spawn on this worker".
- The object that owns a device serialises access to it: its mailbox runs one
  call at a time, so two users of the same camera queue instead of fighting.
- A probe whose class cannot run on a worker (a C class whose camera library is
  missing, a macOS-only class on Linux or Windows) fails to spawn there. The
  pool counts that as "no cameras on this worker" and moves on.
- Workers appear and disappear without warning. Worker IDs are new on every
  worker start, so a restarted worker is a new worker and gets probed again.

## What has to be built

### Step 1: placement primitives (coordinator and worker)

- `SpawnRequest.requireWorker` (worker ID). Unlike `preferWorker`, it never
  falls back: if that worker is not registered or cannot be reached, the spawn
  fails with an error naming the worker. Without it a probe meant for the
  devbox could silently land on the coordinator's host and report the Mac's
  cameras as the devbox's.
- Worker labels in the heartbeat: `os` and `arch` filled in automatically, plus
  operator labels from `smt worker --label camera --label site=office`. Labels
  are static facts the worker states about itself, not tracked resources.
  They let a pool skip workers that cannot qualify (cloud workers with no
  devices, Windows-only classes on Linux) without spawning anything there.
- Coordinator messages, reachable from Smalltalk:
  `Coordinator workers` returns an Array of Dictionaries
  (`id`, `host`, `os`, `arch`, `labels`); `Coordinator spawn: #CameraHost onWorker: id`
  spawns with `requireWorker`.
- A way for an object to create another object on its own worker
  (`CameraHost` handing out one `Camera` per device): `spawn: #Camera onWorker:`
  with its own `SMT_WORKER_ID`, which blocks already do through `preferWorker`.

### Step 2: probe protocol and `WorkerPool` (library classes)

- Probe protocol, implemented by classes like `CameraHost`:
  - `isUseful` → Boolean (default true; `CameraHost` answers `cameras notEmpty`).
  - `describe` → Dictionary with at least `machine` (a stable machine ID, not
    the worker ID) and the device IDs it controls.
- `WorkerPool forClass: #CameraHost` with:
  - `refresh`: read `Coordinator workers`; for each worker ID not probed yet
    and whose labels match the pool's `requireLabels:`, spawn a probe with
    `requireWorker`, in parallel, each with its own timeout. Keep probes that
    answer `isUseful`; record the others as probed-and-empty. Spawn errors also
    count as empty, with the error kept for inspection.
  - `members`, `select:`, `detect:`: refresh first if the last refresh is
    older than `refreshSeconds` (default 30), then answer from the kept probes.
  - Entries are keyed by `machine` plus device ID from `describe`, not by
    worker ID. A worker that crashed leaves its `CameraHost` running (objects
    outlive workers); the restarted worker's new probe then reports the same
    machine and devices, and the pool keeps one entry instead of two.
  - A call to a member that fails because nothing answers (NATS no responders,
    host gone) removes that member. The pool does not poll members.
  - `keepEmpty: true` keeps every probe, for the keep-all-and-filter style.

### Step 3: a real hardware class

`CameraHost` as a foreign (exec engine) class, one implementation per OS:
AVFoundation device list on macOS, `/dev/video*` and V4L2 on Linux,
Media Foundation on Windows. Answers `cameras`, `capture: deviceId` (returns
image bytes or a file path). The class directory holds the three sources; the
foreign build picks the one for the worker's OS, and a worker without the
needed toolchain fails to spawn it, which the pool counts as "no cameras".

### Step 4 (optional): join events instead of polling

The coordinator publishes `smt.<cluster>.events.worker.joined` and `.left` on
NATS when it registers or evicts a worker. A pool subscribed to those refreshes
at once instead of on its next timed refresh. Polling stays as the fallback,
because a missed event must not hide a worker.

## Worker join, leave and restart, case by case

| Event | What the pool does |
| --- | --- |
| New worker registers | Next refresh sees an unprobed worker ID and probes it. |
| Worker process crashes, machine stays up | Its objects keep running. Members still answer. The restarted worker has a new ID, is probed, and its probe is merged by machine and device. |
| Machine or network goes away | Calls to its members fail with no responders; the pool drops them on first failure. |
| Network returns | The worker heartbeats again (same ID); members answer again if they outlived the outage (pulse timeout). If they were dropped, the pool re-probes only after the worker ID changes, so `refresh: #all` forces a re-probe. |
| Camera plugged in later | Found on the next forced re-probe (`refresh: #all`), or by a `CameraHost` that rescans on each `cameras` call. A dropped empty probe cannot notice it. |
| Windows or cloud worker | Labels skip it, or the probe fails to spawn or reports nothing; either way it is not kept. |

## Tests to write with it

- Two workers on one machine, one started with a fake device
  (`SMT_TEST_CAMERAS=front,back`): the pool keeps exactly one `CameraHost`
  with two cameras.
- `requireWorker` naming an unregistered worker fails and starts nothing on
  the coordinator host.
- Kill a worker with SIGKILL: its member still answers; restart the worker:
  the pool still has one entry for that machine.
- Stop the machine's NATS link: the first failed call drops the member; restore
  it and `refresh: #all`: the member is back.
- On the Mac and devbox cluster: a `Cameras` probe finds the Mac's camera and
  nothing on the devbox.
