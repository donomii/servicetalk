# ServiceTalk example acceptance

The documented example migration is complete on **main**, validated on Linux
x86-64 with Rust/Cargo 1.101.0. At the user's explicit request, PRs #2–#17 were
merged in dependency order with merge commits, ending at
[363c4c0eaf](https://github.com/donomii/servicetalk/commit/363c4c0eafe4804480cb06b11d8dcbb0a5619a13).
The example's acceptance result remains the baseline for resumed small maintenance
PRs every day, 09:00–17:00 Asia/Tokyo. This is not full Pharo-language parity
or production readiness.

## Reproduce the standalone scenario

After installing the Rust toolchain, use an offline, locked release build:

```sh
make test-rust-acceptance CARGO=cargo
```

For a clean build, choose a new target directory:

```sh
make test-rust-acceptance CARGO=cargo RUST_ACCEPTANCE_TARGET=.run/fresh-acceptance-target
```

The only package in Cargo.lock is smalltalk-rs. The acceptance driver uses Python
3's standard library as **test tooling**, not as a runtime/service dependency.
It copies the release executable into a temporary directory outside the checkout,
sets PATH to `/nonexistent`, and launches native commands with no inherited
application configuration. The binary embeds its Smalltalk sources; only the
explicit configuration, journal files and host OS are needed while running.
All test state is temporary; checked-in examples and user state are untouched.

`tests/rust_acceptance.py` runs one cohesive persistent-shop scenario:

1. Validate a reverse-ordered configuration without creating state, then launch
   inventory and orders in dependency order with correct identities and readiness.
2. Place an order, repeat it safely, reject insufficient stock, reject invalid
   messages, and connect the incoming order to its outgoing inventory call using
   structured logs with the same request ID.
3. Submit concurrent orders without overselling and concurrent repeats without
   allocating the same business request twice.
4. Pause inventory, observe dependency unavailability while local health stays
   live, time out a request after persisting its pending intent, then stop the
   cluster. The stopped peer is force-killed within the supervisor's bound and
   every owned process group and service port is released.
5. Restart from the same journals without automatically retrying pending work.
   Recover explicitly with the saved ID; repeated recovery and resubmission do
   not allocate again. Stock reaches notebook 0 / pen 20 as expected.
6. Kill inventory after acknowledged updates. The supervisor fails and cleans
   its peer. Restart, verify the same outcomes and stock, then stop via SIGINT.
   Journal locks are reacquired across all restarts.
7. Run both embedded counter and shop demos from the copied executable. Their
   original result shapes pass and every demo child group has exited on return.

The driver requires no Pharo runtime or launcher. Native supervision currently
supports Linux x86-64; other targets are explicitly unsupported for this scenario.

## Final verification

All checks below passed on the acceptance branch. The merged `main` tree exactly
matched that branch; history verification and standalone acceptance also passed
after the merge:

| Check | Result |
| --- | --- |
| Clean offline/locked release build and copied-binary scenario | Pass; fresh temporary Cargo target and temporary runtime directory |
| Rust unit/integration tests | 129 passed |
| Independent compatibility suites | Nine passed; 22 Smalltalk files / 8,729 token spans / 295 declarations, 97 dispatcher and 26 process/mailbox comparisons |
| Shared HTTP/configuration/domain/persistence/admission/deadline/inspection/diagnostics cases | 62 passed on Rust and 62 on Pharo |
| Additional mixed-runtime correlation | Both Rust→Pharo and Pharo→Rust directions passed |
| Focused/mixed server, persistence and native-supervisor cases | 21 passed |
| Counter and shop demos | Both passed on each backend, plus copied release-binary acceptance |
| Formatting, Clippy with warnings denied, Python syntax | Pass |
| Unsquashed upstream history | All 377 original refs and 38,664 original commits verified; vendor tree and provenance intact |

Full verification commands (Pharo is required only for development comparisons
and reference-backend tests):

```sh
make test-rust CARGO=cargo
ST_MIXED_TESTS=1 make test-rust-server CARGO=cargo
make test
make test-rust-acceptance CARGO=cargo
cargo fmt --manifest-path smalltalk-rs/Cargo.toml --check
cargo clippy --offline --locked --manifest-path smalltalk-rs/Cargo.toml --all-targets -- -D warnings
```

The combined scenario complements the focused suites rather than replacing
them. They additionally cover overload at exactly 32 entries, safe queue expiry,
disconnected callers, storage faults/corrupt journals, pending crash windows,
bidirectional Pharo/Rust journal replay and lock interoperability, invalid startup,
partial launch cleanup, readiness timeouts and signal races. Both demos and all
prior application scripts remain supported by the documented runtime subset.

## Runtime and review boundaries

Core service behavior, protocol policy, configuration validation, readiness,
journal transitions and diagnostics execute as Smalltalk. Rust supplies original
parsing/execution, bounded HTTP/JSON, processes/synchronization, files and native
supervision using only core/alloc/std. Python/Bash/Pharo are retained as optional
reference/development tooling; the standalone native commands do not call them.
Public API/specification references and required notices are in
[UPSTREAM.md](../UPSTREAM.md); no third-party crate or copied interpreter is used.

This is the promised local example, with explicit limits: static loopback peers,
no TLS/authentication or automatic retries, bounded supported syntax/numerics,
an arena without garbage collection, queue cancellation without receiver execution
deadlines, and bounded transport/process resources. Journal sync-before-rename
matches the reference behavior, but parent directories are not synced: process
crash tests do not establish power-loss durability. Trace IDs generated locally
can repeat after restart and logs are best effort. Supervisor SIGKILL cannot
run cleanup. See [README.md](README.md) for detailed limits and the main
[recovery instructions](../README.md#retain-the-shop-across-restarts).

The [roadmap](ROADMAP.md#review-and-delivery) records the original stack and its
user-authorized ordered merge. No published history was rewritten, and all
`pharo/*` tags/provenance remain. The user resumed small maintenance after
acceptance and later authorized one verified PR merge per newly opened PR.
That does not authorize a large new project or rewriting published history.
Current scheduling and review rules are in [AGENTS.md](../AGENTS.md).
