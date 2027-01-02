# Example cluster roadmap

**Current direction:** the [smalltalk-rs migration roadmap](smalltalk-rs/ROADMAP.md)
supersedes this historical plan. Its cluster acceptance needs are now complete
on `main` after the user-authorized stack merge; see the acceptance report below.
Small maintenance now runs every day, 09:00–17:00 Asia/Tokyo, through PRs. This
document preserves the Pharo implementation's dated development record.

Build one coherent, local order-and-inventory example using separate Pharo VMs
and Smalltalk HTTP messages. Keep the counter demo as a small introduction and
transport regression check. Implement one small, tested increment per scheduled
run; split the milestones below into smaller changes as needed.

## Milestones

1. **Message capabilities — complete.** A read-only endpoint describes each
   service's explicitly exported selectors and argument counts.
2. **Repeatable cluster startup — complete.** A checked-in configuration names services,
   their endpoints, and dependencies; one command starts and stops the example
   with useful startup errors and no orphan processes.
3. **Inventory service — complete.** Smalltalk objects represent products, available stock,
   and reservations, with validation and concurrent-request integration tests.
4. **Order workflow — complete.** A separate order service calls inventory over HTTP. An
   example client submits and retrieves orders, including out-of-stock results.
5. **Durable state and duplicate handling — complete.** Restarted services retain accepted
   state. Repeating a request with the same identity does not reserve stock twice;
   partial failures have explicit recovery behavior.
   Inventory receipts and pending/completed order records survive process restarts;
   unfinished requests can be listed and explicitly recovered by their saved IDs.
6. **Failure limits.** Bound outstanding work and time spent waiting. Demonstrate
   dependency outages, recovery, and safe retry rules without duplicating updates.
   Admission is capped at 32 active/queued entries per service. Queue waits cancel
   unstarted work after one second; running operations finish normally. Expired
   entries retain capacity until drained, with explicit non-execution replies and
   same-ID order recovery tested on both backends. Milestone complete.
7. **Inspection and diagnostics.** Service identity, dependency readiness, request
   correlation, and useful logs make a cross-service request understandable.
   Read-only `/status` now exposes configured identity, mailbox usage and bounded
   direct-dependency health on both runtimes. Optional request IDs now propagate
   through proxy calls with structured stderr records; milestone complete.
8. **Complete runnable example — complete on `main`.** The
   [acceptance scenario](smalltalk-rs/ACCEPTANCE.md) automates clean startup,
   shutdown, concurrency, correlated workflow, restart and failure recovery.
   The user authorized the ordered stack merge; future changes still need PR review.

## Completion checks

- A fresh checkout can install the pinned runtime and launch the configured
  cluster using documented commands with no manual image editing.
- Separate inventory and order VMs complete a visible order workflow through
  HTTP, using Smalltalk for business logic and communication.
- Tests cover a successful order, insufficient stock, invalid messages,
  concurrent requests, duplicate submissions, and dependency failure/recovery.
- Restarting the stateful services preserves accepted orders and stock changes;
  retry/recovery tests show that inventory cannot be decremented twice for one
  accepted request.
- Diagnostics connect an incoming order to its outgoing inventory request.
- Shutdown cleans up all launched processes. The original counter demo and
  upstream-history verification continue to pass.
- Public source links, licenses, configuration, limitations, and recovery steps
  are documented. No private third-party references or proprietary dependencies
  are introduced.

Once these checks pass and the example is documented, report completion and
disable the scheduled development task. This is an example cluster, not a claim
of production readiness or unlimited future feature work.

## Completed increments

- **2026-12-28:** Imported Pharo with its original history and tags; added the
  counter/façade HTTP PoC and pinned runtime setup. Nine integration tests passed.
- **2026-12-29:** Added `GET /capabilities`, reporting exported message selectors
  and arities without invoking the receiver. Tests check both service roles,
  advertised calls, read-only behavior, method rejection, and availability while
  a downstream service is offline. No new dependencies or external reference
  material were required; existing Pharo provenance is in [UPSTREAM.md](UPSTREAM.md).
  Validation: all 11 integration tests, the counter/façade demo, and verification
  of all 377 upstream refs and 38,664 original commits passed.
- **2026-12-29:** Added `cluster.json` and `scripts/cluster` for dependency-ordered
  startup, static peer configuration, port checks, process supervision, and cleanup
  on Ctrl-C/SIGTERM or failure. Seven launcher tests cover the real Smalltalk
  workflow, both shutdown signals, invalid configuration, occupied ports, process
  exits, partial startup failure, cancellation during startup, and readiness timeout.
  Validation: 11 transport integration tests, seven launcher tests, the original
  demo, and upstream-history verification passed. No new dependencies or external
  reference material were used. Next: the inventory service.
- **2026-12-29:** Added the Smalltalk inventory role and `examples/shop.json`.
  The service exposes a seeded catalogue, stock reservations with caller-supplied
  IDs, and receipt lookup. It records reserved/out-of-stock outcomes, rejects
  conflicting reuse of an ID, and prevents duplicate allocation within one VM
  lifetime. Eight new tests exercise HTTP, the Smalltalk proxy, input validation,
  concurrent overselling prevention, duplicate requests, and conflicting requests.
  Validation: all 26 tests, the counter/façade demo, and upstream-history verification
  passed. No new dependencies or external reference material were used.
  Next: an order service calling inventory over HTTP; restart durability remains
  pending in milestone 5.
- **2026-12-29:** Added the Smalltalk order service, wired it to inventory in
  `examples/shop.json`, and added `scripts/shop-client` plus `scripts/demo --shop`.
  Orders record confirmed/rejected outcomes, support lookup and matching repeats,
  and retain the same ID when reserving inventory. Six new cross-service tests
  cover the Smalltalk client, validation, concurrent stock exhaustion, duplicate
  orders, and a paused-inventory timeout followed by recovery without double
  allocation. Validation: all 32 tests, both end-to-end demos, and upstream-history
  verification passed. No new dependencies or external reference material were used.
  Next: durable inventory state and reservation receipts before order persistence;
  completed workflows are still limited to the lifetime of their VMs.
- **2026-12-29:** Added opt-in inventory receipt persistence and
  `examples/shop-persistent.json`. Smalltalk publishes synchronized, versioned
  receipts before updating stock, replays and validates them on restart, and
  refuses new reservations after a storage failure. The launcher holds a VM-owned
  exclusive state-directory lock using the existing Python standard library.
  Six persistence tests cover normal restart, killed inventory, concurrent repeats,
  write failures, partial unpublished files, corrupt published journals, and lock
  ownership/release. Validation: all 38 tests, both demos, and upstream-history
  verification passed. Public Pharo/Python references and licenses are recorded
  in [UPSTREAM.md](UPSTREAM.md); no new third-party package was added.
  Next: persist order records and explicitly recover unfinished order requests.
  Host power-loss durability and journal compaction remain outside this increment.
- **2026-12-29:** Persisted completed order outcomes using a shared Smalltalk
  journal writer, preserving the existing inventory format. The persistent shop
  now uses distinct inventory/order directories with VM-owned locks. Order lookup
  and matching repeats work immediately after restart, including while inventory
  is offline. Five new tests cover order crashes, concurrent duplicates across
  restart, corrupt/partial order files, and recovery after inventory commits but
  the order write fails. Validation: all 43 tests, both demos, and upstream-history
  verification passed. No new dependencies or external reference material were
  required; existing public API/license references remain in [UPSTREAM.md](UPSTREAM.md).
  Next: persist unfinished order requests and make their recovery explicit;
  callers currently retain the original ID and payload and resubmit after repair.
- **2026-12-29:** Added durable pending order intents before inventory calls, plus
  `pendingOrders` and `recover:` messages. Restart restores unfinished payloads
  without issuing automatic requests; explicit recovery retains the reservation
  ID and completes either outcome without allocating twice. Journal replay checks
  pending-to-completed transitions and accepts older completed-only records.
  Four new tests cover a killed order VM with an outstanding request, intent-write
  failure before inventory, both recovery outcomes through the Smalltalk proxy,
  and journal compatibility; existing tests also cover outcome-write failure,
  conflicting pending IDs, and invalid transitions. Validation: all 47 tests,
  both end-to-end demos, and verification of all 377 upstream refs and 38,664
  original commits passed. No new dependencies or external references were
  required. Next: bounded outstanding work and failure
  limits in milestone 6.
- **2026-12-29:** Bounded Smalltalk message admission to 32 active/queued requests
  per service, with atomic admission and immediate JSON 503 responses for excess
  work. Zinc allows 64 connections to leave room for inspection and busy replies.
  Slots remain occupied until execution completes, even when the caller leaves.
  Three new HTTP tests cover exact saturation, rejection without execution,
  downstream overload followed by order recovery, repeated receiver failures,
  and disconnected clients. Validation: all 50 tests, both end-to-end demos,
  and verification of all 377 upstream refs and 38,664 original commits passed.
  Public API references and existing Pharo license
  provenance are in [UPSTREAM.md](UPSTREAM.md); no new dependency was added.
  Next: bound queue waiting while preserving safe retry and cancellation semantics.

- **2026-12-30:** Added queue-wait cancellation in shared Smalltalk. One-second
  timed waits atomically cancel only unstarted invocations and return an explicit
  JSON 503 proving non-execution. Running work and disconnected callers retain
  normal completion semantics. Canceled entries retain their slots until drained
  to prevent unbounded tombstones. Four new HTTP tests cover expiration, exact
  capacity, no late execution, disconnected callers, error/early completion and
  same-ID pending-order recovery; two new process comparisons agree with Pharo.
  Validation: 126 Rust tests, nine compatibility suites, all 54 wire cases on
  each backend, 21 focused/mixed cases, both demos on each backend and preserved
  upstream history pass. No new Rust primitives, crates, references, protocol
  fields or journal formats.
  Next: service/dependency inspection and correlated request diagnostics.

- **2026-12-30:** Added read-only GET /status in shared Smalltalk, reporting
  configured name/role/URL, bounded mailbox usage and a one-second direct-peer
  /health probe. Local /health remains unchanged during peer outages; inspection
  bypasses admission and accepts no redirects/retries. Both launchers propagate
  configured names, including a copied Rust binary without runtime source files
  or PATH. Three new wire cases on both runtimes and six dispatcher comparisons
  cover read-only behavior, all roles, methods, outages/recovery and probe policy;
  existing saturation/configuration tests also inspect real services. Validation:
  126 Rust tests, nine compatibility suites, all 57 wire cases on each backend,
  21 focused/mixed cases, both demos on each backend and preserved history pass.
  No new runtime primitive, dependency, external reference or persisted format.
  Next: request correlation/useful logs and final documented acceptance.

- **2026-12-30:** Added optional requestId validation/forwarding and structured
  stderr events in shared Smalltalk, connecting incoming messages to downstream
  calls without changing business arguments/responses or persisted records.
  Caller context is explicitly handed to the worker using a generic original
  Rust dynamic-binding subset; byte-array stdio preserves complete UTF-8 records.
  Five shared HTTP cases, both mixed-runtime directions, concurrency/failure/ID
  boundary tests and an expiry log audit cover behavior without logging payloads.
  Validation: 129 Rust tests, nine compatibility suites, 62 shared wire cases on
  each backend, the additional mixed correlation case, 21 focused/mixed cases,
  both demos on both backends and preserved history pass. Public API references
  and existing MIT notices are in UPSTREAM.md; no third-party dependency or
  copied implementation was added. Next: final documented acceptance checks.

- **2026-12-30, final acceptance:** Added `make test-rust-acceptance` and one
  cohesive copied-release-binary scenario outside the checkout with no usable
  PATH or inherited configuration. A clean offline build passes the persistent
  shop workflow, concurrency/duplicate safety, correlation, paused-peer timeout,
  pending replay/recovery, service crash and bounded cleanup, journal lock
  reacquisition, both shutdown signals and both embedded demos. Final verification
  passes 129 Rust tests, nine compatibility suites, 62 shared wire cases on each
  backend, additional mixed correlation, 21 focused/mixed cases, both demos on
  each backend, formatting/Clippy and all original upstream refs/history. See
  [smalltalk-rs/ACCEPTANCE.md](smalltalk-rs/ACCEPTANCE.md) for reproduction and
  explicit limits. No application/runtime/protocol/history changes were needed.
  The documented example is complete on the review stack; PRs remain unmerged.
  Stop the scheduled loop now rather than adding unrelated features.

- **2026-12-30, resumed maintenance — native help:** added `smalltalk-rs --help`
  and `-h`, listing service and source-tool commands without needing a checkout,
  runtime configuration or PATH. Invalid invocations still fail on stderr.
  CLI tests and the copied-release acceptance scenario cover help alongside
  existing cluster behavior. This is a small usability change under the user's
  resumed business-hours maintenance scope; Smalltalk behavior and history stay
  unchanged.
  Validation: 130 offline Rust tests, copied-release standalone acceptance with
  both demos, formatting/Clippy and original-history verification pass. No Pharo
  comparison was needed because language and service execution are unchanged.
  Follow-up: unknown two-argument commands and malformed help invocations now
  report usage before reading source files. The CLI regression reproduced the
  previous misleading file-not-found error and preserves real source-tool file
  errors; offline Rust checks and standalone acceptance pass again.

- **2026-12-30, resumed maintenance — chunk extension whitespace:** the shared
  Rust HTTP decoder now accepts SP/HTAB between a chunk size and its extension
  semicolon, including the terminating zero chunk, following
  [RFC 9112 section 7.1.1](https://www.rfc-editor.org/rfc/rfc9112.html#section-7.1.1).
  Request and response fixtures reproduced the previous rejection. Negative
  cases retain rejection of leading/internal size whitespace and whitespace on
  bare size lines. Existing limits and ignored-extension behavior remain; this
  does not claim full extension validation or full HTTP/Pharo parity. No
  Smalltalk application, persisted format, dependency or upstream-history change.
  Validation: 129 offline Rust tests, 8 live HTTP interoperability cases (with
  5 independent Pharo-client comparisons), all 62 shared wire cases on each
  backend, native server/persistence/lifecycle suites, both Pharo demos,
  standalone acceptance with both embedded Rust demos, formatting/Clippy and
  original-history verification pass. Optional mixed cases were not enabled.
