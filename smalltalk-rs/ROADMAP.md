# smalltalk-rs migration roadmap

Current direction, 2026-12-31: maintain the completed example using an original,
self-contained Smalltalk written in Rust, with only core/alloc/std. Make one
small, useful change at a time every day, 09:00–17:00 Asia/Tokyo, with
varied 40–50 minute wakeups. Skip scheduled development outside those hours;
resume unfinished work in the next window without overlap or catch-up runs.
Finish, verify and deliver each change through a PR before choosing another.
Never merge without explicit user authorization or push directly to main.
Preserve all existing Pharo history and provenance.

Implement enough of Smalltalk to run the existing programs faithfully, rather
than translating their business logic into Rust. Keep the reference implementation
runnable until the replacement passes its acceptance checks. Broader language
compatibility may follow only where required by the existing project.

**Status, 2026-12-30:** the documented Rust-only example and its planned acceptance
checks are complete on `main` after the user-authorized ordered merge of PRs
#2–#17. See [ACCEPTANCE.md](ACCEPTANCE.md) for reproduction and limits. The user
resumed small business-hours maintenance; preserve the acceptance baseline and
do not manufacture busywork or expand into a large new project.

## Reviewable stages

These stages describe the original migration, now complete for the documented
example; dated entries below preserve the status at each increment's delivery.

1. **Lexical foundation:** standard-library-only crate, source spans, CLI, and
   differential token boundaries against the current `.st` corpus.
2. **Parsing:** expressions and Smalltalk message precedence, blocks/temporaries,
   cascades/returns, literal/dynamic arrays, then file-in chunks and methods.
   Implemented for the current ServiceTalk corpus; broader Pharo syntax remains
   outside scope. Execution and semantic validation are next.
3. **Execution:** values, lexical environments, closures and nonlocal returns,
   classes/instances/inheritance, dynamic dispatch, `super`, and
   `doesNotUnderstand:`. Compare independent snippets with Pharo at each step.
   The first execution foundation runs unchanged counter methods. Full metaclasses,
   complete binding validation, garbage collection, and numeric parity remain.
4. **Required core library:** collections, strings/symbols, numbers, exceptions,
   streams/files, environment, and process/semaphore behavior used by ServiceTalk.
   Keep language-level behavior in Smalltalk where practical.
5. **Transport:** original HTTP/JSON implementation over `std::net`, with the
   current remote-object protocol, exports, errors, timeouts, and admission cap.
6. **Persistence and launch:** compatible journals and recovery, single-writer
   ownership, configuration, service lifecycle, and reproducible Rust-only startup.
7. **Acceptance:** run both demos and all existing integration scenarios against
   Rust, including mixed Pharo/Rust peers during migration, crashes, duplicate
   handling, overload, and recovery. Remove the runtime requirement for Pharo
   only after parity is demonstrated; keep its historical source and tags.

Keep maintenance changes small, coherent and sequential, with meaningful checks
appropriate to their scope. Reuse the existing integration tests when behavior
changes and preserve bounded waiting, diagnostics and end-to-end reproducibility.

## Compatibility matrix

| Area | Current Rust status | Evidence / next check |
| --- | --- | --- |
| Existing `.st` token boundaries | Covered | `tests/rust_lex.py`: all twenty-two current files including embedded core/configuration, 8,729 token spans |
| Token kinds, UTF-8 spans, errors | Covered for documented subset | Six Rust unit tests plus CLI failure check |
| Expressions, blocks, literals, precedence | Covered for current corpus | Fourteen parser tests and 63 differential valid/invalid cases |
| File-in chunks and method syntax | Covered for current corpus | Canonical trees for all twenty-two files / 295 declarations match Pharo |
| Message semantics and object model | Execution foundation implemented | Unchanged counter methods, user classes, inheritance/super, DNU, closures and returns; 14 runtime tests |
| Execution comparison | Covered for documented subset | 137 results / 29 failures compared with Pharo; native fault classes/messages not yet equivalent |
| Required Pharo core APIs | Partial | Original Smalltalk collections, search/filter, Exception/Error and request/response objects support local inventory, pending-order listing and original request dispatch; broad core APIs/hierarchy remain pending |
| Exception handling and cleanup | Abortive subset | Dynamic `on:do:`, explicit signals, message text, `pass`, nonlocal return and ensure ordering; original service status branches; 10 tests plus Pharo comparisons. Resumption/retry and specific native fault types pending |
| Runtime lifetime and numeric parity | Partial | Arena retains allocations; GC and arbitrary-precision integers pending |
| Wire JSON | Service data subset implemented | Original parser/encoder and STONJSON compatibility calls; 11 Rust tests, including exact 4 MiB wire-byte boundaries for ASCII, escapes and UTF-8; 32 documents / 13 programs / 11 failures compared with Pharo; i64/finite binary64 and documented limits |
| Outbound HTTP and mixed peers | Initial client subset | Unchanged proxy, facade and selected order methods execute on Rust with Pharo peers; 14 HTTP Rust tests including HTTP/1.0 Transfer-Encoding rejection for GET/POST, 8 live tests and 5 independent Pharo-client comparisons |
| Request routing and response serialization | In-process subset covered | Unchanged routing/export/arity/invocation/JSON methods; 8 Rust tests and 97 explicit expected outcomes compared with independent Pharo objects. Test subclass replaces only mailbox handoff |
| HTTP server and service lifecycle | In-memory services implemented | Original service start/stop and Smalltalk ZnServer subset over bounded std sockets; 10 Rust server tests, pure Rust demos, focused live tests and mixed peers. General HTTP/URL APIs remain limited |
| Persistent journals and recovery | Existing format and recovery implemented | Original STJournal executes with std file/stream primitives and CLI-owned exclusive lock; all 15 persistence cases pass on Rust, plus direct binary startup, crash/reacquisition and bidirectional Pharo/Rust replay/locks |
| Concurrency, admission and failures | Admission and queue cancellation covered | Shared Smalltalk atomic start/cancel with one-second queue wait, bounded tombstones and normal running completion; three capacity plus four deadline HTTP tests on both backends, and 26 process/mailbox comparisons |
| Service and dependency inspection | Shared Smalltalk implemented | Read-only GET /status identity, aggregate mailbox snapshot and bounded direct-peer liveness; three wire cases on both runtimes, saturated mailbox check, six dispatcher comparisons and copied-binary/configured-name checks |
| Request correlation and logs | Shared Smalltalk implemented | Optional requestId validation/forwarding, explicit dynamic context handoff and JSON-line stderr records; five shared HTTP cases plus bidirectional mixed peers, queue-expiry audit, 13 dispatcher comparisons and generic binding/stdio tests |
| Cluster configuration and lifecycle | Native Linux x86-64 supervision implemented | Smalltalk validation and readiness; native embedded serve/client/demo/cluster commands, own-child groups, all-port preflight, SIGINT/SIGTERM and bounded reverse cleanup. Nine focused lifecycle/readiness cases plus internal failure/timeout/stop tests; release signal tests pass. Pharo reference launcher retained |
| Complete Rust-only cluster | Documented example acceptance complete on Linux x86-64 | Copied binary provides command help and runs both demos, native clients/services and configured persistent clusters without source checkout, PATH, Python or Pharo. All 62 shared Rust wire cases use the native launcher. Clean offline release-build acceptance now covers persistent workflow, concurrency, correlation, outage/pending recovery, service crash, bounded cleanup and both demos from a copied binary; documented language/arena limits remain |

Tokenizer success is not full compatibility. Preserve failures and unsupported
constructs in this matrix as the scope grows. Use only public external references
and no third-party implementation dependencies.

## Maintenance increments

- **2026-12-30, HTTP/1.0 response framing:** reject Transfer-Encoding on
  HTTP/1.0 client responses, matching the existing inbound constraint and
  [RFC 9112 section 6.1](https://www.rfc-editor.org/rfc/rfc9112.html#section-6.1).
  A regression first reproduced the invalid acceptance. GET/POST fixtures cover
  final, bodyless and informational rejection and preserve valid HTTP/1.0 fixed
  and close-delimited responses plus HTTP/1.1 chunked responses. This strict
  malformed-input policy does not imply full Pharo parity. No dependencies,
  Smalltalk behavior, journal format or upstream history changed.
  Validation: 130 offline Rust tests, 8 live HTTP cases with 5 independent
  Pharo-client comparisons, all 62 reference wire cases, both Pharo demos,
  standalone Rust acceptance (including both embedded demos), formatting,
  Clippy and original-history verification pass.

## Review and delivery

On 2026-12-30, the user explicitly authorized merging the open stack in order.
PRs #2–#17 were retargeted to `main` after each predecessor landed and merged
with merge commits, ending at
[363c4c0eaf](https://github.com/donomii/servicetalk/commit/363c4c0eafe4804480cb06b11d8dcbb0a5619a13).
Every original head remains an ancestor; at the merge, the source tree matched
the tested acceptance head. That authorization does not permit merging future PRs.
New independent maintenance branches start from current `origin/main`; stack
only when a new change needs an unmerged predecessor.

### Original delivery record

First branch: `smalltalk-rs/001-lexer`, based on `origin/main` at `97508671cd`.
Its review is [PR #1](https://github.com/donomii/servicetalk/pull/1), merged at
`6486571fc7`. The parser branch, `smalltalk-rs/002-parser`, targets main at that
merge; the merge introduced no code changes beyond the reviewed lexer branch.
Its review is [PR #2](https://github.com/donomii/servicetalk/pull/2). The first
execution branch, `smalltalk-rs/003-execution`, is stacked on the parser branch at
`dbb10cf2ee` while that PR remains open; its review is
[PR #3](https://github.com/donomii/servicetalk/pull/3). The inventory collection
branch, `smalltalk-rs/004-inventory-collections`, is stacked on that execution
branch at `6e84628e99` while PR #3 remains open; its review is
[PR #4](https://github.com/donomii/servicetalk/pull/4). The exception branch,
`smalltalk-rs/005-exceptions`, is stacked on PR #4 at `01d8288e67`; its review is
[PR #5](https://github.com/donomii/servicetalk/pull/5). The wire JSON branch,
`smalltalk-rs/006-json`, is stacked on PR #5 at `0766c29024`; its review is
[PR #6](https://github.com/donomii/servicetalk/pull/6). The outbound HTTP branch,
`smalltalk-rs/007-http-client`, is stacked on PR #6 at `a8bca58b21`.
Its review is [PR #7](https://github.com/donomii/servicetalk/pull/7).
The request-dispatch branch, `smalltalk-rs/008-request-dispatch`, is stacked on
PR #7 at `9cec13350d`; it needs that unmerged client/JSON/core foundation.
Its review is [PR #8](https://github.com/donomii/servicetalk/pull/8).
The process branch, `smalltalk-rs/009-processes`, is stacked on PR #8 at
`a38b9cb662`; it depends on those request/response and dispatcher protocols.
Its review is [PR #9](https://github.com/donomii/servicetalk/pull/9).
The inbound HTTP branch, `smalltalk-rs/010-http-server`, is stacked on PR #9 at
`e3ab47f6ac`, using its process scheduler and synchronization. Its review is
[PR #10](https://github.com/donomii/servicetalk/pull/10).
The journal branch, `smalltalk-rs/011-journals`, is stacked on PR #10 at
`32683aa2f2`; it uses that branch's standalone CLI, HTTP server and host support. Its review is
[PR #11](https://github.com/donomii/servicetalk/pull/11).
The configuration branch, `smalltalk-rs/012-cluster-config`, is stacked on PR #11
at `3c9d5dddd9`; it reuses that branch's file/core foundation and standalone CLI. Its review is
[PR #12](https://github.com/donomii/servicetalk/pull/12).
The native cluster branch, `smalltalk-rs/013-native-cluster`, is stacked on PR #12
at `b6213b9ed2`, reusing its Smalltalk configuration policy; its review is
[PR #13](https://github.com/donomii/servicetalk/pull/13).
The queue-deadline branch, `smalltalk-rs/014-queue-deadlines`, is stacked on PR #13
at `2b50d9cc8c`. It changes the shared application policy and embeds it in native
services; existing semaphore support supplies execution on both runtimes. Its
review is [PR #14](https://github.com/donomii/servicetalk/pull/14).
The inspection branch, `smalltalk-rs/015-service-inspection`, is stacked on PR #14
at `12cdf2e69a`, preserving its shared mailbox and cancellation semantics. Its
review is [PR #15](https://github.com/donomii/servicetalk/pull/15).
The diagnostics branch, `smalltalk-rs/016-request-diagnostics`, is stacked on PR #15
at `9023adfe5b`, extending shared Smalltalk with generic dynamic-binding/byte-output
support and preserving the inspection/mailbox behavior. Its review is
[PR #16](https://github.com/donomii/servicetalk/pull/16).
The final acceptance branch, `smalltalk-rs/017-acceptance`, is stacked on PR #16
at `7011b1c389`. It adds the acceptance runner and completion documentation; no
application, runtime, protocol or history change is needed.
Later dependent increments should open stacked PRs against their immediate
predecessor until the user merges it; independent work can target main. Check PR
state before choosing a base. Do not rewrite branches already published.

PR creation needs an authenticated GitHub API or browser session in addition to
SSH Git push access. If publication is blocked, finish the concrete verified
increment, retain its PR description, report the blocker, and resolve delivery
before adding another feature.

## Completed increments

Dated entries retain their original delivery status and next steps. Current
maintenance and scheduling guidance above supersedes historical stop instructions.

- **2026-12-29, first increment:** added the original Rust tokenizer and CLI with
  no dependency crates. Six unit tests and differential scanning of all six
  project-owned `.st` files cover 2,942 token spans, plus CLI error reporting.
  Offline Cargo tests, formatting, and Clippy passed. All 50 existing integration
  tests, both Pharo demos, and upstream-history verification also passed.
  Parsing and execution remain unimplemented. The existing Pharo runtime is unchanged.
- **2026-12-29, parser:** added owned syntax trees, an original recursive-descent
  parser, chunk/method parsing, and `parse`, `parse-method`, and `parse-file` CLI
  modes. Decoded literals and receiver/argument grouping agree with Pharo across
  all seven current source files (70 declarations) and 63 focused valid/invalid
  cases. All 20 Rust tests, both differential suites, formatting, Clippy, and
  upstream-history verification passed. No third-party dependencies or copied
  parser implementation were introduced. Existing Pharo runtime source was not
  modified; its HTTP demos/tests are unchanged. Next: execute parsed Smalltalk
  with values, environments, dynamic message sends, and closures.
- **2026-12-29, execution foundation:** implemented an original arena-based runtime,
  compiled code/literal storage, class/instance method lookup, fields, lexical
  `super`, DNU messages, captured scopes, nonlocal returns, and `ensure:` cleanup.
  A bootstrap core protocol runs the unchanged `STCounter` methods and the new
  `examples/counter-local.st` without Pharo, Python, or external dependencies.
  All 34 Rust tests, lexical/parser comparisons for ten files, and 72 result / 15
  failure comparisons with Pharo pass, along with formatting, Clippy, and history
  verification. The Rust binary also runs with an empty environment and unusable
  PATH. Binding/number/heap/core-library limitations are explicit in the README;
  this does not yet run the HTTP shop cluster. Next: extend the required core
  library and exception semantics while retaining differential execution checks.
- **2026-12-29, local inventory collections:** added original embedded Smalltalk
  association/dictionary methods, array search/conversion/sorting, and native
  string comparisons. The unchanged `STInventory` runs catalog, reservation,
  duplicate/out-of-stock receipt and lookup behavior without a Pharo process.
  `examples/inventory-local.st` provides a runnable local workflow. All 41 Rust
  tests, 12-file lexical/parser comparisons, and 99 result / 25 failure comparisons
  pass, including defensive copies and state preservation after failed requests.
  Formatting, Clippy and history verification pass. Dictionary lookup is linear,
  collections remain partial, and HTTP/JSON, journals and remote orders remain
  pending. The existing Pharo implementation and launchers are unchanged.
  Next: required exception/core protocols before HTTP and journal execution.
- **2026-12-29, typed error handlers:** added original Smalltalk Exception/Error
  classes and dynamic abortive handler dispatch, including explicit class/instance
  signaling, message text, subclass selection, `pass`, and cleanup/nonlocal-return
  propagation. Native faults are catchable generic Errors; development limits
  remain noncatchable. The unchanged `STService invoke:arguments:` now passes
  local status-selection checks (200/422/502/503), using a test subclass only for
  response serialization. `examples/errors-local.st` demonstrates validation and
  pass/cleanup without Pharo. All 51 Rust tests, 14-file syntax comparisons, and
  131 result / 29 failure comparisons pass, plus formatting, Clippy and history
  verification. No third-party code/dependencies were introduced; existing Pharo
  source/launchers remain unchanged. Resumption/retry, full native fault types,
  HTTP/JSON, concurrency and persistence remain pending. Next: JSON and the core
  protocols needed to connect existing service dispatch to original transport.
- **2026-12-29, wire JSON:** added an original bounded JSON parser/encoder,
  `STONJSON fromString:` / `toString:` compatibility calls, public embedding APIs
  and `run-json` CLI output. JSON objects use real Smalltalk dictionaries; decimal
  point inputs remain floats and integral exponent forms become integers, matching
  existing quantity-validation decisions. Exact Fraction semantics remain pending.
  The local JSON example invokes unchanged inventory code and round-trips service
  and journal-shaped data without external tools. All 61 Rust tests, 16-file
  syntax comparisons, 137 execution results / 29 failures and separate wire
  comparisons (32 documents, 13 programs, 11 failures) pass. Formatting, Clippy and
  history verification pass. Shared containers/cycles and ByteArray JSON are
  rejected like Pharo; numeric/Unicode/resource limits are documented. There are
  no third-party dependencies, no copied implementation, and no changes to the
  production Pharo services/launchers. HTTP, full float language semantics,
  concurrency and journal I/O remain pending. Next: original HTTP transport and
  the remaining core protocols needed by the service dispatcher.
- **2026-12-29, outbound HTTP client:** added original std-only HTTP POST/framing,
  a single network deadline, bounded bodies/headers/chunks, and original Smalltalk
  client compatibility methods. The unchanged remote proxy now talks to live
  Pharo services; original facade and selected in-memory order methods also run
  on Rust with a Pharo inventory/counter peer. The remote counter example runs
  without any interpreter subprocess. All 73 Rust tests, 17-file syntax checks,
  existing execution/JSON suites, 8 live HTTP cases and 5 independent Pharo-client
  comparisons pass. Formatting, Clippy, history checks and both existing Pharo
  demos pass. No third-party dependencies/code were introduced and production
  Pharo sources/launchers remain unchanged. Plain HTTP numeric hosts/localhost
  only; inbound server, scheduling/admission, full core APIs (including array
  select for pending-order listing), and persistence remain pending. Next: the
  core protocols and HTTP server needed by the unchanged service dispatcher.

- **2026-12-29, request routing and dispatch:** added original embedded Smalltalk
  request/response/status/URI protocols and array search/filter methods, plus a
  bounded origin-form path decoder. The unchanged `STService` routes, checks
  exports/arity, invokes receivers, maps errors and builds real JSON responses
  on Rust. A test subclass replaces only the mailbox handoff; it starts no worker
  or listener. Pending-order listing now executes unchanged, including sorting
  and defensive copies. All 81 Rust tests and six compatibility suites pass:
  18-file syntax comparisons, existing execution/JSON/live-client comparisons,
  and 78 request/core scenarios with explicit expectations and an independent
  Pharo oracle. Tests preserve 4096-character Unicode body limits and verify
  state after failures. Formatting, Clippy and upstream-history verification
  pass. No third-party code/dependencies or production Pharo changes were
  introduced. Origin-form URLs are a documented subset; sockets, original
  mailbox/admission behavior and journal I/O remain pending. Next: original
  scheduling/synchronization and inbound transport to run the service lifecycle,
  then reuse the existing wire integration/admission tests on Rust servers.

- **2026-12-29, processes and original mailbox:** added original std-only,
  stack-preserving process scheduling with exclusive shared-arena ownership,
  priorities/yields, semaphores, FIFO queues and cancellation-safe mutex cleanup.
  Child termination runs active ensures, child handlers remain isolated, and
  outbound HTTP releases the arena during I/O. The original enqueue/admission,
  invocation/JSON and stop methods now run unchanged with a test-only mailbox
  startup boundary. Forty concurrent calls produce 32 accepted/eight busy;
  cancelled callers retain slots until work finishes, inspection bypasses a
  gated worker, and receiver failures release capacity. All 97 Rust tests,
  seven compatibility suites (including 18 process/mailbox comparisons), all
  50 legacy integration tests, both Pharo demos, formatting/Clippy and history
  checks pass. No dependency crates, copied implementations, production Pharo
  changes or history rewrites. Process limits, retained allocations, native I/O
  cancellation deadlines, timeout races and the oracle's queue-reuse limitation
  are documented. Next: inbound HTTP parsing/listening and service startup,
  then run the existing wire integration/admission tests against Rust servers.

- **2026-12-29, inbound HTTP and in-memory Rust clusters:** added bounded std-only
  HTTP request parsing/listening, original Smalltalk ZnServer lifecycle/handlers,
  and required host/core protocols. The unchanged service and serve/client scripts
  now run both in-memory demos entirely on Rust; existing launchers select it with
  `ST_BACKEND=rust` and retain Pharo by default. All 107 Rust tests, seven existing
  comparison suites, 35 reused Rust wire/configuration/domain/admission tests,
  seven focused Rust-only live cases plus an optional mixed-peer case pass.
  All 50 Pharo regression tests and both demos on both backends pass, along with
  formatting, Clippy and history verification. Tests cover malformed framing,
  Unicode limits, deadlines, stop/drop, 64-reader capacity, 350 requests with
  bounded descriptors/host threads, standalone scripts with unusable PATH, and
  Pharo/Rust peers in both directions. Closed sockets and completed host threads
  are released despite retained arena records; queue items/accepted requests get
  fresh turn budgets. No dependency crates, copied implementations, production
  Smalltalk changes or history rewrites. Persistence is explicitly rejected for
  Rust before touching state directories. HTTP/URL/host APIs remain documented
  subsets; GC, journals and a Rust-native supervisor remain pending. Next: original
  filesystem/journal primitives and differential durable-state/recovery tests,
  then the existing 15 persistence cases on Rust and final cluster acceptance.

- **2026-12-29, compatible journal persistence and recovery:** original generic
  filesystem/binary-stream primitives, UTF-8 encoding, stderr and Smalltalk
  File/OrderedCollection protocols execute the unchanged STJournal and domain
  replay/recovery methods. The Rust service CLI creates and exclusively locks
  ST_DATA_DIR with std::fs before source execution; no Python or Pharo is needed
  for direct persistent service startup. Existing launchers now allow persistent
  Rust configurations and retain the Pharo reference path. All 114 Rust tests,
  eight compatibility suites (including six file results/four failures/file-byte
  comparison), all 50 existing wire tests on each backend and both demos on each
  backend pass. Four focused persistence cases cover direct startup with unusable
  PATH, SIGKILL/reacquisition, invalid role before directory creation, Pharo→Rust→
  Pharo→Rust journal replay, pending intent recovery, cross-backend locking and
  100-record numeric replay with bounded descriptors. The st program budget is 10,000,000 steps per
  file-in/turn; expression/inspection and Runtime::new remain at 100,000.
  Formatting, Clippy and original upstream-history verification pass. Source
  corpus remains nineteen files, now 6,977 spans / 267 declarations. No application
  Smalltalk, journal schema, upstream history or dependencies changed. File streams
  close on error, return and process termination, releasing descriptors despite
  retained arena handles. Coverage concerns process crashes, not power-loss
  durability: parent directories are not synced, matching the existing journal.
  File contents/entry limits, cooperative locks, execution budget, no GC and
  unsupported broad filesystem APIs remain documented. Next: Rust-native
  configuration/supervision and standalone cluster acceptance, preserving all
  existing config validation, dependency ordering, readiness and cleanup checks.

- **2026-12-29, native Smalltalk configuration validation and planning:** added
  check-config, embedding original STClusterConfiguration policy for the existing
  schema, roles/fields, names/ports, peer checks and stable dependency batches.
  Rust supplies bounded document loading and generic path/blank-string calls;
  business/configuration rules remain Smalltalk. State paths resolve relative
  to the real config parent, including missing components and symlinks before
  parent traversal. A separate JSON number mode rejects exponent/decimal port
  tokens while preserving service STONJSON behavior. Copied-binary checks run
  with unusable PATH, no source checkout, occupied ports and untouched state.
  All 120 Rust tests and nine comparison suites pass, including five focused
  configuration tests with generated DAGs and Python parity, plus 16 policy
  cases on Pharo's own core. The corpus now has 22 files / 7,765 spans / 278
  declarations. All 50 wire tests on each backend, both demos on each backend,
  focused server/persistence tests, formatting/Clippy and history checks pass.
  No existing service Smalltalk, protocol, journals, launchers or dependencies
  changed. Config reads have the existing JSON/arena/budget limits; path
  resolution follows at most 40 symlinks and is validated on Linux. The command
  checks configuration only; it does not bind, probe, lock or launch anything.
  Next: native process supervision, readiness, failure/stop cleanup and final
  standalone cluster acceptance. Existing Python supervision remains in use;
  no native lifecycle or signal-handling compatibility is claimed by this PR.

- **2026-12-29, native cluster supervision and embedded programs:** added cluster,
  serve, client, shop-client and both demo commands using embedded unchanged
  Smalltalk scripts and existing example metadata. Configuration and GET health
  policy remain Smalltalk; Rust owns bounded transport and native process/resource
  lifecycle. All ports are preflighted before launch/state creation, children use
  separate groups, startup and steady-state failures clean up peers, and SIGINT/
  SIGTERM trigger reverse cleanup with five-second escalation/reaping. An original
  core::arch Linux x86-64 kernel ABI adapter supplies signals without a dependency
  crate, C FFI library, external executable or copied implementation. Other targets
  fail native supervision before binding/launching. Image-local environment
  overrides avoid changing the OS environment; fork sharing/isolation is tested.
  Existing Rust cluster/demo wrappers now exec the binary; the Pharo reference
  path is retained. All 126 Rust tests, nine comparison suites, all 50 existing
  wire cases on each backend, both demos on each backend and 21 focused server/
  persistence/cluster cases pass. New native cases cover copied binaries with
  unusable PATH/no runtime source files, clients, ordering, port conflicts, child
  SIGKILL, interrupted startup, failed journal replay, lock reacquisition, repeated
  signals, inherited ignored SIGCHLD and stopped-child escalation. Internal lifecycle tests cover later spawn
  failure, readiness timeout and startup stop. Four readiness outcomes agree with
  Pharo; optimized release signal/cleanup tests and non-executable stack checks
  pass. Formatting/Clippy and all 377 original refs / 38,664 upstream commits pass.
  Corpus: 22 files / 7,852 spans / 280 declarations. No existing application
  Smalltalk, protocol, journal schema, dependencies or history changed. Existing
  language/numeric/arena/durability limits remain; supervisor SIGKILL cannot run
  cleanup, matching the reference limitation. Next: carry forward the original
  example acceptance work: bounded queue waiting with safe retry/cancellation,
  then service identity/dependency inspection and request correlation/diagnostics.
  Do not disable automation yet: these explicitly planned acceptance gaps remain.

- **2026-12-30, bounded queue waiting:** shared STService now waits one second
  before atomically competing with its worker to cancel unstarted work. An
  explicit queue-expiry JSON 503 guarantees that call never invokes the receiver.
  Running work completes normally; canceled entries retain admission slots until
  drained, preventing unbounded tombstones. No new Rust primitive, dependency,
  journal format, protocol field or external reference was needed. Four new
  HTTP cases on both backends cover exact saturation, no late execution,
  disconnected queued callers, running completion, receiver errors and same-ID
  pending-order recovery. Capacity fixtures use a longer test-only queue policy;
  their three previous admission cases remain intact. Two new gated process cases
  bring differential mailbox/process coverage to 20. All 126 Rust tests, nine
  compatibility suites, all 54 wire cases on each backend, 21 focused/mixed
  server/persistence/cluster cases, both demos on each backend, formatting/Clippy
  and original-history verification pass. Corpus: 22 files / 7,991 spans / 284
  declarations. This intentionally extends the shared application on both Rust
  and Pharo; original business methods, remote envelopes and persisted records
  remain compatible. Queue cancellation is subject to scheduling and does not
  impose receiver execution deadlines; client timeouts still have unknown
  outcomes. Next: service identity/dependency inspection and request correlation/
  diagnostics, followed by the documented full acceptance scenario. Automation
  remains active until those planned checks pass.

- **2026-12-30, service and dependency inspection:** shared Smalltalk now serves
  read-only GET /status with name/role/URL, aggregate mailbox usage and direct-peer
  liveness. Both launchers pass configured ST_NAME; direct serve defaults to role.
  A one-second GET /health probe accepts only HTTP 200, never follows redirects or
  retries, and closes its client on every path. Status bypasses the mailbox and
  always returns 200 with a boolean result; local /health, business methods,
  message envelopes, journal state and config schema retain their behavior.
  Three new wire cases on both runtimes cover all roles, exact identity/defaults,
  method errors, read-only state, offline/recovered peers, four HTTP statuses and
  timeout. Existing tests check inspection at full admission and configured names;
  copied-binary native tests verify names override inherited ST_NAME without PATH
  or source files. Six new dispatcher comparisons bring that suite to 84. All
  126 Rust tests, nine compatibility suites, all 57 wire cases on each backend,
  21 focused/mixed server/persistence/cluster cases, both demos on each backend,
  formatting/Clippy and upstream-history verification pass. Corpus: 22 files /
  8,261 spans / 287 declarations. No new runtime primitive, dependency, external
  reference or persisted format was needed. Direct-peer liveness is not
  transitive readiness, mailbox capacity or a business/storage success promise;
  connection limits and scheduler latency apply. Next: request correlation and
  useful logs, then the final documented acceptance scenario. Keep automation
  active until those remaining planned checks pass.

- **2026-12-30, correlated request diagnostics:** shared Smalltalk accepts an
  optional 1..64-character ASCII requestId, forwards it through remote proxies,
  explicitly binds caller context in mailbox work and emits complete UTF-8 JSON
  records on stderr. Events connect receipt, execution, reply and remote calls
  with identity/selector/peer/status without payloads/results/error text. Legacy
  callers receive port/lifetime-scoped generated IDs; response bodies, business
  arguments, journals and configuration stay compatible. Rust adds original
  generic DynamicVariable class-side binding maps and byte-array stdio support,
  not Rust service logic. Bindings restore on return/error/nonlocal return/limits/
  termination; forks start unbound. Independent Pharo confirms handler timing
  and six binding cases; 13 request-ID comparisons bring dispatch coverage to 97.
  Two process tests and one exact stdio-byte test bring Rust tests to 129. Five
  shared wire cases plus one optional bidirectional mixed-runtime case cover
  forwarding, concurrent isolation, generation, validation, failure statuses and
  payload exclusion; queue-expiry tests audit missing worker-start events. All
  nine compatibility suites, 62 shared wire cases on each backend, the additional
  mixed correlation case, 21 focused/mixed server/persistence/cluster cases, both
  demos on both backends, offline build/formatting/Clippy and original history pass.
  Corpus: 22 files / 8,729 spans / 295 declarations. Public DynamicVariable API
  links and existing MIT notices are recorded; no implementation was copied and
  no third-party dependency was introduced. Generated IDs may repeat after
  restart; logs are best effort and reply events do not prove delivery. No broad
  process-specific API, inheritable bindings, timestamps, collector or rotation
  is claimed. Next: the final documented end-to-end acceptance scenario. Keep
  automation active until those final checks pass; do not extend the feature list.

- **2026-12-30, complete documented example acceptance:** added a release-build
  Make target and one copied-binary scenario outside the checkout with unusable
  PATH and no inherited application environment. It validates/orders startup,
  checks identity/readiness and traced order flow, handles invalid/insufficient
  stock, proves concurrent no-oversell/duplicate safety, pauses inventory to save
  a pending intent, and verifies bounded stop/reaping. Restart replays state
  without automatic retry; explicit same-ID recovery allocates once. A later
  service SIGKILL makes supervision fail/clean peers; restart preserves results
  and locks, SIGINT cleans processes/ports, and both embedded demos return their
  original results with no child groups left. The Make target also passed using
  a fresh temporary Cargo target with --offline --locked. Final checks: 129 Rust
  tests, nine independent compatibility suites, all 62 shared wire cases on each
  backend, extra bidirectional mixed correlation, 21 focused/mixed cases, both
  demos on both backends, formatting/Clippy, Python syntax and all 377 original
  refs / 38,664 commits pass. No app/runtime/protocol, dependency or history change
  was needed. [ACCEPTANCE.md](ACCEPTANCE.md) maps evidence and reproduction to
  explicit language/numeric/arena/transport/durability limits. The complete
  documented example is ready on the unmerged review stack; this is not full
  Pharo parity or a main-branch update. The planned scope is finished. Stop the
  automation after publishing this final PR; do not add features indefinitely.

- **2026-12-30, maintenance status refresh:** corrected the current instructions,
  READMEs and acceptance report after the user-authorized stack merge and resumed
  small business-hours schedule. Preserved the dated migration record and
  acceptance evidence. Checked the merge ancestry, local documentation links and
  whitespace; no runtime or test changes were needed.

- **2026-12-31, daily work-hours clarification:** updated current instructions,
  READMEs and acceptance guidance to match the user's every-day 09:00–17:00
  Asia/Tokyo window, including weekends. Preserved small changes, varied 40–50
  minute gaps and PR-only review. Verified schedule wording, relative links,
  whitespace and preserved upstream history; no runtime tests were needed.

- **2027-01-01, JSON byte-limit boundary coverage:** added a codec regression
  accepting strings exactly at the 4 MiB encoded-document limit and rejecting
  one extra byte. ASCII, escaped newlines, three-byte and four-byte Unicode
  fixtures check wire bytes rather than character count, for both parser and
  encoder. No runtime behavior or compatibility scope changed. Offline Rust
  tests, JSON/Pharo comparisons, formatting, Clippy and history verification pass.

The original migration acceptance is complete. Continue only the user-authorized
small maintenance schedule under the current business-hours and PR-review rules.

- **2027-01-02, JSON boundary PR integration:** normally merged current main
  into the existing test branch, resolving the README count conflict by retaining
  both the JSON-boundary and CLI-help tests (132 Rust tests total). The original
  JSON regression is unchanged. Offline Rust tests, JSON/Pharo comparisons,
  copied-release standalone acceptance with help and both demos, formatting,
  Clippy and preserved-history checks pass. No new PR or paired merge; no new
  runtime behavior or compatibility scope.
