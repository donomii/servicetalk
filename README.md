# ServiceTalk

**Smalltalk all the way down, and all the way up.**

Development is now migrating incrementally to [smalltalk-rs](smalltalk-rs/README.md),
an original Smalltalk runtime in Rust using only its standard libraries. Its
tokenizer, parser, and first execution layer have Pharo compatibility checks. It
runs the shared counter/facade and inventory/orders HTTP clusters, including
compatible journal persistence and recovery.
Typed error handlers also execute the service's original error-status selection locally.
Original JSON parsing/encoding supports its existing data calls; try the
[local JSON example](smalltalk-rs/README.md#wire-json).
Its original HTTP client now runs the unchanged Smalltalk remote proxy against
Pharo peers; try the [mixed-runtime counter example](smalltalk-rs/README.md#outbound-http).
The original request router and dispatcher also run in
[in-process compatibility tests](smalltalk-rs/README.md#request-routing-and-dispatch),
and the [original mailbox and admission logic](smalltalk-rs/README.md#processes-and-the-service-mailbox)
now run with real Smalltalk processes and an original Rust HTTP listener.
The Pharo implementation remains the default reference backend.
New increments are submitted as PRs for review; see the
[migration roadmap](smalltalk-rs/ROADMAP.md).

Run both demos or a configured cluster using only the Rust binary on Linux x86-64
(after installing a Rust toolchain; no Pharo, Python, Bash or external runtime):

```sh
cargo build --offline --locked --manifest-path smalltalk-rs/Cargo.toml
./smalltalk-rs/target/debug/smalltalk-rs demo
./smalltalk-rs/target/debug/smalltalk-rs demo --shop
./smalltalk-rs/target/debug/smalltalk-rs cluster examples/shop-persistent.json
```

Check a configuration and print its dependency order using only the Rust binary:

```sh
./smalltalk-rs/target/debug/smalltalk-rs check-config examples/shop-persistent.json
```

The [configuration check](smalltalk-rs/README.md#native-configuration-checking)
executes Smalltalk validation without starting services or creating state.

The [native supervisor](smalltalk-rs/README.md#native-cluster-supervision) starts
separate Rust service processes, checks readiness and handles Ctrl-C/SIGTERM.
`ST_BACKEND=rust` on the existing cluster/demo wrappers delegates to this binary.

The binary also [runs the existing Smalltalk scripts directly](smalltalk-rs/README.md#inbound-http-and-rust-clusters)
without a Python launcher, including persistent inventory/orders services.
Rust and Pharo can replay each other's version-1 journals; stop the current owner
before switching backends. See [persistence coverage and limits](smalltalk-rs/README.md#journal-persistence-and-recovery).

A small proof of concept for microservice talk: ordinary Smalltalk messages cross
process boundaries over HTTP. A counter is an object in one Pharo VM. A façade
in a second VM sends it messages. A third Smalltalk VM acts as the client.
Zinc's HTTP server/client, JSON handling, the remote-object proxy, and the service
logic all run in Smalltalk. The native Pharo VM supplies the underlying runtime
and OS primitives.

```smalltalk
remote := STRemoteObject at: 'http://127.0.0.1:19082'.
remote value.          "0"
remote addTwice: 3.    "6 — two HTTP calls from the façade to the counter"
remote value.          "6"
```

## Run the Pharo reference demo

The Rust commands above do not require this reference setup.

Requires Linux x86_64, Bash, and Python 3.11 or newer. No pip packages are needed.
Make is optional. Setup downloads about 90 MiB of pinned Pharo image/VM archives.

```sh
cd ~/servicetalk
./scripts/setup
./scripts/demo
```

The demo chooses free loopback ports, starts the two service VMs, runs the
Smalltalk client, and stops both services. Expected client output (key order may
vary):

```json
{"before":0,"after":6,"expected":6}
```

## Run a configured cluster

Start the example in one terminal:

```sh
./scripts/cluster
# Or: make cluster
```

The launcher reads [cluster.json](cluster.json), starts each dependency before its
caller, and prints each service's name, URL, and process ID once `/health` responds.
Run `./scripts/client` in another terminal. Each invocation adds six to the
counter. Ctrl-C or SIGTERM to the launcher stops all VMs it started; it also stops
the cluster and exits nonzero if a service exits or startup fails. It gives each
service up to five seconds to terminate, then kills its remaining process group.

To use different names or ports, copy the configuration and pass its path:

```sh
./scripts/cluster path/to/cluster.json
```

The JSON has one `services` array. Every entry needs a unique `name` (lowercase
letters, digits, and hyphens, starting with a letter), a `role` (`counter`,
`facade`, `inventory`, or `orders`), and a unique integer `port` from 1024 through
65535. Façade and order services also need `peer`, naming their dependency; the
launcher supplies that service's loopback URL.
Inventory and orders optionally accept `data_dir`, a nonempty state-directory
path resolved relative to the configuration file. Each service needs its own
directory. Counter and façade roles do not accept this field.
Array order does not matter. Unknown fields, missing peers, and dependency cycles
are rejected before any VM starts. Occupied ports fail before startup and their
existing owners are left running. Startup waits up to 20 seconds per service for
`/health`; this checks the local HTTP server, not downstream application readiness.
Service output stays in the terminal alongside launcher diagnostics.

Configuration supplies static local addresses, not dynamic network discovery.
The launcher monitors process exits after startup; it does not restart services
or continuously probe HTTP health. Ports are reserved during preparation, then
released just before each VM binds them; another program could race that handoff.

Individual services can still be launched in separate terminals:

```sh
./scripts/serve counter 19081
./scripts/serve facade 19082 http://127.0.0.1:19081
```

Use Ctrl-C in the individual service terminals to stop them. The optional client
argument is the façade's base URL, for example `./scripts/client http://127.0.0.1:19082`.

## Order-and-inventory example

Run the complete in-memory shop workflow on disposable ports:

```sh
./scripts/demo --shop
```

A Smalltalk client calls the order service, which sends Smalltalk messages over
HTTP to inventory in a separate VM. The client places and retrieves a confirmed
order for two notebooks and a rejected order for 100 pens, then repeats the
confirmed order to check that the result is unchanged. It prints both orders and
the catalogue: eight notebooks and 25 pens remain. The demo stops both services.

For a running shop, use two terminals:

```sh
# Terminal 1:
./scripts/cluster examples/shop.json
# Terminal 2:
./scripts/shop-client
```

The configuration starts inventory on port 19181 and orders on 19182. The client
accepts an optional order-service URL. It uses fixed IDs `demo-order` and
`demo-out-of-stock`, so repeating it against the same running shop consumes no
additional stock. Run it against fresh stock for the expected confirmed result.

The order service exports five messages:

| Message | Result |
| --- | --- |
| `catalog` | Current inventory catalogue fetched over HTTP |
| `place:quantity:withId:` | A confirmed or rejected order for one SKU and quantity |
| `order:` | A locally recorded order, or `null` for an unknown ID |
| `pendingOrders` | Unfinished orders with their saved payloads, sorted by ID |
| `recover:` | Retry a saved order by ID; completed orders return unchanged |

For example, the Smalltalk call
`orders place: 'notebook' quantity: 2 withId: 'customer-order-1'` is equivalent to:

```sh
curl -H 'Content-Type: application/json' \
  -d '{"selector":"place:quantity:withId:","arguments":["notebook",2,"customer-order-1"]}' \
  http://127.0.0.1:19182/messages
```

With sufficient stock it returns
`{"result":{"id":"customer-order-1","sku":"notebook","quantity":2,"status":"confirmed"}}`.
Insufficient stock returns HTTP 200 with `status: "rejected"` and
`reason: "outOfStock"`. Both outcomes are recorded and returned unchanged on a
matching repeat; a conflicting reuse of an already recorded ID returns 422.
IDs and quantities have the same limits as inventory below. Malformed local
arguments return 422 before claiming an ID; inventory errors, including unknown
SKUs, surface as 502 and leave the order pending. Pending IDs also reject changed
payloads. Correcting an unknown SKU requires a new order ID; recovery will keep
failing while the saved SKU is unknown to inventory.

The order ID is also the inventory reservation ID. Use distinct IDs for direct
inventory experiments and shop orders. Orders record the ID, SKU, and quantity
with `status: "pending"` before contacting inventory. A timeout returns 502 and
leaves this pending record; stock may or may not have been reserved. Call
`recover:` with that ID, or retry `place:quantity:withId:` with the **same ID, SKU,
and quantity**, while inventory retains its receipts.
Completed order lookups and matching repeats use local state and remain available
during an inventory outage. The default shop is in memory; use the persistent
configuration below to retain stock, duplicate protection, and all order
records across process restarts.

## Retain the shop across restarts

```sh
./scripts/cluster examples/shop-persistent.json
# In another terminal:
./scripts/shop-client
```

Stop the cluster with Ctrl-C, start the same configuration again, and repeat the
client. Inventory reloads its stock and both reserved/out-of-stock receipts from
`.data/inventory/`, and orders reloads its pending/confirmed/rejected records from
`.data/orders/` (both ignored by Git). Order lookup works immediately, before
resubmission, and matching repeats allocate no additional stock. Completed order
lookups and repeats also work when inventory is offline after an order restart.
The disposable demos and `examples/shop.json` continue to start with fresh stock.

Startup restores pending orders without sending any inventory requests. Inspect
and explicitly recover an interrupted order after restarting or repairing its
dependency:

```sh
curl -H 'Content-Type: application/json' \
  -d '{"selector":"pendingOrders","arguments":[]}' \
  http://127.0.0.1:19182/messages
# Substitute an ID returned by pendingOrders:
curl -H 'Content-Type: application/json' \
  -d '{"selector":"recover:","arguments":["customer-order-1"]}' \
  http://127.0.0.1:19182/messages
```

The equivalent Smalltalk messages are `orders pendingOrders` and
`orders recover: 'customer-order-1'`. Recovery uses the saved payload, and
inventory deduplicates by the same ID. A confirmed or rejected result removes the
order from the pending list. Repeated recovery of a completed order returns its
saved outcome; an unknown ID returns 422. There is no automatic retry loop.

The existing inventory journal format is unchanged. When upgrading a shop that
previously persisted only inventory, its first matching order resubmission saves
the recovered order in the new order directory. Existing completed-only order
journals remain readable; new orders add a pending record followed by a completed
record. Use persistent inventory and
orders together, keep their state directories separate, and back up both while
the cluster is stopped. Do not reset inventory beneath retained completed orders:
orders intentionally trusts its saved outcomes rather than reserving them again.

For a standalone persistent inventory, use an absolute path or a path relative
to your shell's current directory:

```sh
ST_DATA_DIR="$PWD/.data/inventory" ./scripts/serve inventory 19181
# In another terminal, using a different directory:
ST_DATA_DIR="$PWD/.data/orders" ./scripts/serve orders 19182 http://127.0.0.1:19181
```

The launcher acquires an exclusive OS file lock that the VM inherits; another
service using the same directory fails startup. The lock is released by the OS
on exit, including a killed VM. Keep the `.lock` file in place. Configuration
controls each service's directory explicitly; cluster and demo launchers ignore
an inherited `ST_DATA_DIR` so it cannot accidentally affect other roles.

Both services use the Smalltalk `STJournal` writer. It writes a versioned JSON
record to `receipt.pending`, flushes and synchronizes the file, then renames it to
the next numbered journal file (`1.json`, `2.json`, …) before replying. Inventory
records have a `reservation` field; order records have an `order` field. Inventory
publishes before changing live stock; orders publishes its intent before calling
inventory, then its completed outcome before exposing completion through lookup.
Completed repeats append nothing, and pending retries reuse the existing intent.
Startup replays inventory outcomes against the initial catalogue and validates
order fields locally, without calling inventory. The only repeated-ID order
transition allowed is pending to confirmed/rejected with the same SKU and quantity.
Malformed, inconsistent, unsupported-version, invalid-transition, wrong-role, or gapped
journals stop startup without replacing the published files. An unpublished
`receipt.pending` is ignored and replaced by the next write.

A storage failure returns 503 from the affected service (an inventory 503 surfaces
as 502 through orders). Inventory write failures leave live stock unchanged.
An intent write failure leaves no local order and makes no inventory call. An
outcome write failure can happen **after inventory has reserved stock**; that
order remains pending and is not exposed as completed. Once a journal
has failed, new writes are blocked until restart; orders also stops making new
inventory calls. Previously recorded outcomes and matching repeats remain usable.
Stop the service, inspect its
terminal error and state directory, resolve storage access/capacity problems or
restore a known-good complete backup, and restart. Do not edit or remove individual
journal files or the lock while a VM is running. To deliberately reset this demo,
stop it and choose a new empty `data_dir`; keep the old directory as a backup.

After repairing order storage and restarting, list pending orders and recover each
desired ID using the messages above. Inventory returns any retained receipt, so
the order can be completed without another allocation. A process crash between
intent publication and outcome publication has the same recovery path. Pending
means the final outcome is unknown locally; it does not prove that stock was
reserved. Keep the original ID when retrying a request whose response was lost.

This supports service-process crash/restart recovery on the local Linux filesystem.
The directory rename is not followed by a directory sync, so host power-loss
durability is not promised. The journal is unbounded and replay grows with its
size; it has no compaction, backup automation, or protection against deletion of
a final journal suffix. Shared network filesystems and multiple writers are outside
this example. Public API references and license notes are in [UPSTREAM.md](UPSTREAM.md).

## Inspect inventory directly

Use inventory in the running shop above, or launch it alone:

```sh
./scripts/serve inventory 19181
```

In another terminal, inspect stock and reserve two notebooks:

```sh
curl -H 'Content-Type: application/json' \
  -d '{"selector":"catalog","arguments":[]}' \
  http://127.0.0.1:19181/messages
curl -H 'Content-Type: application/json' \
  -d '{"selector":"reserve:quantity:withId:","arguments":["notebook",2,"direct-reservation-1"]}' \
  http://127.0.0.1:19181/messages
curl -H 'Content-Type: application/json' \
  -d '{"selector":"reservation:","arguments":["direct-reservation-1"]}' \
  http://127.0.0.1:19181/messages
```

The last two calls return the same receipt (JSON key order may vary):

```json
{"result":{"id":"direct-reservation-1","sku":"notebook","quantity":2,"status":"reserved"}}
```

The initial catalogue contains `notebook` (Notebook, 10 available) and `pen`
(Pen, 25 available). `catalog` returns an array sorted by SKU, with `sku`, `name`,
and current `available` fields. With fresh stock, this reservation leaves eight notebooks.
The equivalent Smalltalk call through an `STRemoteObject` is
`inventory reserve: 'notebook' quantity: 2 withId: 'direct-reservation-1'`.

Reservations accept one known SKU, an integer quantity from 1 to 1,000,000, and a
case-sensitive string ID of 1–100 characters. Repeating the same ID, SKU, and
quantity returns the recorded receipt without another stock change. Reusing an
ID with a different SKU or quantity returns HTTP 422. A valid request exceeding
available stock returns HTTP 200 with `status: "outOfStock"`, records that outcome,
and allocates nothing. Repeating it returns the same outcome. `reservation:`
looks up either outcome; an unknown valid ID returns `{"result":null}`.
Invalid inputs return 422 without changing stock or claiming the ID.

The service mailbox serializes the stock check, update, and receipt recording,
so concurrent requests cannot oversell and concurrent repeats allocate only once.
Without a configured state directory, stock and receipts reset on restart.
Persistent inventory retains this duplicate protection through process restarts.
Reservations have no expiry, cancellation, restocking, or storage limit yet.

## Inspect a service

`GET /status` returns service identity, a mailbox snapshot, and the current
health of the configured direct dependency. With the shop running:

```sh
curl http://127.0.0.1:19182/status
```

```json
{
  "service": {"name": "orders", "role": "orders", "url": "http://127.0.0.1:19182"},
  "ready": true,
  "dependency": {"url": "http://127.0.0.1:19181", "ready": true},
  "mailbox": {"outstanding": 0, "capacity": 32, "queueWaitMilliseconds": 1000}
}
```

Both launchers pass the configured service name as `ST_NAME`; direct `serve`
commands default to the role, and can set `ST_NAME` explicitly. Custom
`STService on:exports:port:` instances default to name `service`, role `custom`,
and no dependency; `identifyAs:role:dependency:` can supply metadata before start.
Only identity, peer URL and aggregate mailbox usage are exposed, without journal
paths, request payloads or reservation records.

The endpoint always returns HTTP 200 for a successful inspection, including
when `ready` is false. It accepts only GET (other methods return 405). With no
peer, `dependency` is null and `ready` is true. With a peer, the service performs
one GET of its `/health` with a one-second timeout, no retries or redirects; only
HTTP 200 is ready. Connection failure, timeout or another status makes both
readiness flags false. A later request probes again and observes recovery.
This is direct-peer HTTP liveness, not a transitive dependency walk or a promise
that a business call or storage write will succeed. No application methods run.

Inspection bypasses the mailbox and remains available when admitted work is
full. `outstanding` includes the active call, queued calls and canceled entries
awaiting draining. A full mailbox can still have `ready: true`; inspect the count
for capacity. The count is sampled after the peer probe, not an atomic snapshot
across services. Probe I/O holds no admission lock. Connection limits and normal
scheduler latency still apply; inspection is on demand, not a background monitor.
`GET /health` retains its exact local `{"status":"ok"}` response during a peer
outage, and cluster startup continues to use that local liveness check.

## Messages on the wire

`GET /health` returns `{"status":"ok"}`. `POST /messages` accepts a selector
and a JSON array of arguments:

```sh
curl -H 'Content-Type: application/json' \
  -d '{"selector":"addTwice:","arguments":[3]}' \
  http://127.0.0.1:19082/messages
```

The response is `{"result":6}` for a fresh counter. Counter messages are `value`
and `add:`; façade messages are `value` and `addTwice:`. Amounts must be integers
from 0 to 1,000,000. Each service has its own in-memory receiver and a sequential
mailbox. HTTP requests enqueue messages and wait for their results.

The proxy subclasses `ProtoObject`; `doesNotUnderstand:` forwards messages to
HTTP. `send:withArguments:` is also available explicitly when a selector
collides with a method implemented by the proxy. Only the server's exported
selectors are callable. No Smalltalk source code is evaluated from requests.

Clients can discover those exported messages with `GET /capabilities`:

```sh
curl http://127.0.0.1:19082/capabilities
```

```json
{"messages":[{"selector":"value","arity":0},{"selector":"addTwice:","arity":1}]}
```

`arity` is the number of entries required in a message's `arguments` array.
The counter advertises `add:` instead of `addTwice:`. This read-only endpoint
lists only the configured exports in their declaration order; it does not invoke
the receiver, reveal other methods, or check downstream availability. It remains
usable when a dependency is offline. Other HTTP methods receive 405. Argument
types and constraints are still validated by the receiver when a message is sent.

Errors use `{"error":"..."}` with these statuses:

| Status | Meaning |
| --- | --- |
| 400 | Malformed JSON/envelope or wrong argument count |
| 404 | Unknown route or unexported selector |
| 405 | Wrong HTTP method |
| 413 | Message exceeds the 4 KiB application limit |
| 422 | Receiver rejects the argument or raises an error |
| 502 | Downstream service fails, is unavailable, or times out |
| 503 | Service is busy, queue wait expired, or local storage is unavailable; inspect the error text |

## Correlate a request

A message can include an optional `requestId` with 1–64 ASCII letters, digits,
dots, underscores or hyphens. It travels with downstream Smalltalk proxy calls
without changing business-method arguments or response bodies:

```sh
curl -H 'Content-Type: application/json' \
  -d '{"selector":"place:quantity:withId:","arguments":["notebook",2,"order-42"],"requestId":"checkout-42"}' \
  http://127.0.0.1:19182/messages
```

Each service writes JSON lines to **stderr**. Filter the service/cluster log by
`"requestId":"checkout-42"` to connect the incoming order with its outgoing
inventory call. Records contain `event`, `requestId`, `service`, `url`, `selector`,
`peer` and numeric `status`; they exclude argument payloads, results, error text
and journal paths. Each complete record is written as one UTF-8 byte sequence.
Stdout keeps its existing client/demo output.

Events are `message.received` after envelope/export/arity/ID validation,
`message.started` and `message.finished` around receiver execution, and
`message.reply` once dispatch has a response. Remote proxies add `remote.started`
and `remote.finished`. Status is zero on start/receipt, or when an outgoing call
has no HTTP response; completion/reply records use the HTTP status. Local receiver
errors, downstream failures, busy responses and queue-expiry replies retain their
normal status codes. Busy or expired calls have no worker start/finish records;
a disconnected caller can leave worker completion records after it has gone.
A reply event means a response was constructed, not that the client received it.

When omitted, the service generates `local-PORT-SEQUENCE` and forwards it on all
outgoing calls for that invocation. These IDs are local to that service lifetime,
can repeat after restart, and are visible in logs rather than added to responses.
Supply an opaque ID when correlation must span retries/restarts or multiple
clusters. An ID groups events; it does not deduplicate calls, provide distributed
object identity, authenticate a caller or replace reservation/order IDs.
Invalid IDs return 400 before execution. Requests rejected before validated
message dispatch and health/capability/status probes do not produce these records.
Older peers can ignore the optional field and process a call without continuing
its trace.

The worker explicitly binds the caller context for one invocation and restores
it afterward. Child processes do not automatically inherit bindings; asynchronous
work needs an explicit context handoff. Logs are best effort: caught output errors
do not change the business response, and crashes/termination can leave partial
traces. There is no log rotation, retention, timestamp/latency service or background
collector. Capture stderr using the host's normal process supervision.

## Overload and retries

Each service admits at most **32 messages**, counting the active invocation and
all queued work. Admission is atomic across concurrent HTTP requests. A full
service immediately returns HTTP 503 with `{"error":"Service busy; retry later"}`
without enqueueing or invoking that message. Capacity returns when the receiver
finishes, including when it raises an error. A caller disconnecting does not
cancel admitted work or free its slot early. Queued work can expire independently
of the connection as described below.

`/health`, `/capabilities`, `/status`, and envelope validation bypass the mailbox. Zinc's
connection limit is set to 64 to leave room for inspection and busy responses
while the mailbox is full. This is not reserved capacity: enough simultaneous
or idle connections can still exhaust the connection limit, where Zinc returns
its own non-JSON 503 response before application routing.

Admitted callers wait up to **1,000 milliseconds for queued work**. When that
wait times out, the caller and worker atomically compete to cancel or start the
invocation. If cancellation wins, HTTP 503 contains
`{"error":"Queue wait expired; message not executed; retry later"}`. That message
will never invoke the receiver, even after capacity returns. Its canceled queue
entry retains its slot until the worker drains it; repeated retries cannot grow
the mailbox beyond 32 entries. When execution wins, the caller waits for its
normal result and execution is never interrupted by the queue timer. This is a
queue cancellation limit, subject to scheduler latency, not a total response or
receiver execution deadline. `STService>>queueWaitMilliseconds` defines the
policy; it is not an HTTP/client option or a cluster configuration field.

For an application busy or explicit queue-expiry response, wait before retrying
and keep the same order or reservation ID and payload. There is no automatic
retry. Busy responses from inventory, including queue expiry, surface as 502
through the order service, leaving its saved order pending; use `recover:` when inventory can accept work again. A lost response or
client timeout does not prove an admitted operation was cancelled. Use lookup
and same-ID recovery rather than submitting a new order ID.

The other application 503 error is `Service storage unavailable; repair and restart`.
Follow the storage-repair procedure above for that error; repeatedly retrying it
will not restore writes. Receiver execution time is not bounded by the queue timer.
A client-side timeout or lost response remains an unknown outcome; only the
explicit application queue-expiry response proves that particular call did not run.

## Source and history

`src/ServiceTalk.st` contains the transport, counter, façade, inventory, and order objects.
`scripts/serve.st`, `scripts/client.st`, and `scripts/shop-client.st` are the Smalltalk entry points. The
shell/Python scripts only install, launch, or test the Smalltalk processes.

The full Pharo source tree is in `vendor/pharo`. Its **37,605-commit development
history is merged without squashing**. Snapshot branch tags and namespaced
release tags retain **38,664 original commits** across all upstream refs.
See [UPSTREAM.md](UPSTREAM.md) for provenance, licenses, exact revisions,
history browsing, and the distinction between the vendored development source
and the prebuilt Pharo 13 runtime used by this demo.

## Test

```sh
make test
# Or, without Make:
python3 tests/verify-history.py
python3 tests/integration.py
python3 tests/cluster.py
python3 tests/inventory.py
python3 tests/orders.py
python3 tests/persistence.py
python3 tests/admission.py
python3 tests/queue_deadlines.py
python3 tests/inspection.py
python3 tests/diagnostics.py
```

Tests start independent VMs on ephemeral ports and clean them up. They cover
state, a Smalltalk client, service-to-service calls, concurrent messages,
validation, exported selectors, downstream failure and recovery, configuration
validation, launcher startup/shutdown/failure cleanup, inventory reservations,
concurrent overselling and duplicate prevention, cross-service order outcomes,
inventory timeout/retry recovery, both journals after restart/crash, order-write
failure before/after inventory allocation, pending-order recovery through Smalltalk,
legacy journals, corruption handling, exclusive state ownership, and preservation of
upstream Git history. Admission tests fill a real Smalltalk inventory's mailbox
behind a test-only gate, check overload without stock mutation, recover an order
after downstream overload, and verify slot release after receiver errors and
caller disconnection. Deadline tests verify canceled calls never execute later,
bounded canceled entries, running completion, and same-ID order recovery. The
test gate and its outstanding-count hook are not loaded by normal services.
Inspection tests cover all four identities, read-only behavior, dependency
outage/recovery, status/redirect/timeout policy, and both launchers passing names;
the copied native binary also reports configured identities without runtime files.
Diagnostics tests check ID validation/generation, concurrent isolation, cross-service
forwarding, failure statuses, payload exclusion and optional mixed-runtime peers.

See [ROADMAP.md](ROADMAP.md) for the planned example cluster, its completion
checks, and completed increments.

## PoC boundaries

Services bind to IPv4 loopback. This is a local experiment with no authentication,
TLS, dynamic discovery, or automatic retries. Inventory and pending/completed orders have
opt-in persistence; other service state resets on restart. Network operations have a two-second timeout. A failed call can
have an unknown outcome; `addTwice:` comprises two independent updates, so it is
not atomic and may partially succeed. Calls from other clients can interleave
between those updates. The 4 KiB check occurs after Zinc reads the request; it is
an application limit, not a hardened transport-level memory limit.

Results travel by JSON value; distributed object identity, references, callbacks,
method migration, and arbitrary remote evaluation are outside this small demo.
The mailbox admits at most 32 active/queued entries per service, including canceled
entries awaiting draining. Queue cancellation starts after one second, but running
receiver methods have no execution deadline; circular synchronous service calls
can still deadlock once all involved invocations are running.
