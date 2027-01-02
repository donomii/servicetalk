# smalltalk-rs

An original Smalltalk implementation written from scratch in Rust for ServiceTalk.
Only Rust's standard libraries are allowed: no third-party crates, interpreter
projects, parser generators, HTTP frameworks, or JSON packages. The existing
Smalltalk service programs remain the application; Rust provides the language,
object model and runtime facilities they need.

**Documented example acceptance complete on Linux x86-64.** The shared service,
proxy, counter/facade and inventory/orders programs run with original HTTP/JSON,
processes, mailbox admission/deadlines, journal recovery, inspection and request
correlation. Native cluster/demo/serve/client commands embed the Smalltalk source
and use no third-party crate, interpreter, launcher or runtime executable.
Existing wrappers select Rust with `ST_BACKEND=rust`; Pharo remains their default
reference backend and is not linked to or invoked by the native binary.

The [acceptance report](ACCEPTANCE.md) contains reproduction commands, coverage
and explicit limits. The user authorized merging the migration stack into `main`
in dependency order, preserving the original commits. Small maintenance changes
continue through reviewable PRs every day, 09:00–17:00 Asia/Tokyo; see
[AGENTS.md](../AGENTS.md) for the current workflow. Completion is example
compatibility, not full Pharo-language parity. Pharo history and notices remain intact.

## Build and check

Install a Rust toolchain using the [official Rust instructions](https://rust-lang.org/tools/install/).
This increment was tested with Rust/Cargo 1.101.0 on Linux x86_64. After toolchain
installation, the Rust build and tests run offline and download no dependencies:

```sh
cargo test --offline --locked --manifest-path smalltalk-rs/Cargo.toml
cargo build --offline --locked --manifest-path smalltalk-rs/Cargo.toml
./smalltalk-rs/target/debug/smalltalk-rs --help
./smalltalk-rs/target/debug/smalltalk-rs lex src/ServiceTalk.st
./smalltalk-rs/target/debug/smalltalk-rs parse-file src/ServiceTalk.st
./smalltalk-rs/target/debug/smalltalk-rs parse scripts/client.st
```

`lex FILE` prints one tab-separated row per token: zero-based UTF-8 byte start,
exclusive byte end, and token kind. Comments and whitespace are skipped. Invalid
input produces a located error and a nonzero exit without a partial token stream.
The library exposes borrowed token text and source spans for the parser.

`--help` (or `-h`) lists native service and Smalltalk source-tool commands on
stdout and exits successfully. Help works from a copied binary without a source
checkout, runtime configuration or executable search path. Missing/invalid
command invocations still report errors on stderr and exit unsuccessfully.
Unknown commands and malformed help invocations report usage before attempting
to read a source file; valid source-tool commands retain file I/O diagnostics.

The current subset includes ASCII identifiers, keyword and binary selectors,
assignment, decimal integers (including negative values), quoted strings and
symbols, characters, literal/byte-array openings, block/dynamic-array punctuation,
returns, cascades, and file-in separators. Strings support doubled single quotes
and Unicode content. Integer text is not restricted to machine integer size;
execution currently accepts only checked signed 64-bit integer literals. Floating-point
source syntax, radix/exponent source numbers, and Unicode identifiers are not implemented.
JSON can introduce finite binary64 values, as described below. The lexer rejects
unsupported number forms rather than silently treating them as supported integers.

## Parse Smalltalk

`parse FILE` parses a script (a sequence of expressions and optional temporaries).
`parse-method FILE` parses a unary, binary, or keyword method signature and body.
`parse-file FILE` reads traditional file-in chunks, including class-side and
instance-side `methodsFor:` sections, and decodes doubled `!!` chunk escapes.
These commands print a canonical JSON syntax tree without executing any source.

The original parser handles unary-before-binary-before-keyword precedence,
left-associative binary sends, right-associative assignment, blocks with arguments
and temporaries, explicit returns, shared-receiver cascades, dynamic arrays,
nested literal arrays, and checked byte arrays. Strings and symbols are decoded;
integer values are normalized as decimal text without machine-size truncation.
Pharo's subtraction syntax (`1-2`) and contiguous keyword selector symbols inside
literal arrays (`#(at:put:)`) are covered. Parentheses govern grouping and cannot
by themselves supply an initial cascade message.

The public `parser` module exposes owned syntax-tree types consumed by the
interpreter. Errors report UTF-8 byte offsets; file-in errors refer to the decoded
chunk, not a global file position. Recursive expression/literal nesting is capped
at 128 parser levels. This is a local development parser, not a hardened resource
boundary for arbitrary untrusted source.

Syntax and semantic checks are separate. Like Pharo's parser, it can represent
duplicate declarations, assignments to `self`, and statements following a return;
the execution layer applies binding checks separately. Duplicate local bindings
are rejected by this initial runtime (Pharo can tolerate them in some do-its).
Pragmas, stamped/other file-in section formats, and the broader Pharo grammar are
unsupported; the scope is the unchanged ServiceTalk source corpus.

## Execute Smalltalk locally

After building, run the unchanged counter class using an ordinary Smalltalk client:

```sh
./smalltalk-rs/target/debug/smalltalk-rs run src/ServiceTalk.st examples/counter-local.st
```

The client creates a counter, sends `add: 3` twice, and returns `{0. 6. 6}`.
The CLI prints that result using tagged JSON:

```json
["literal-array",[["integer","0"],["integer","6"],["integer","6"]]]
```

Only the Rust binary and the Smalltalk source files are needed for this command;
it does not start Pharo, Python, or another process. There is no HTTP call yet.

The inventory example also uses the unchanged domain methods:

```sh
./smalltalk-rs/target/debug/smalltalk-rs run src/ServiceTalk.st examples/inventory-local.st
```

It returns the initial catalog (`notebook: 10`, `pen: 25`), a `reserved` receipt,
`true` for an equal repeated receipt, an `outOfStock` receipt, the final catalog
(`notebook: 8`, `pen: 25`), and nil for an unknown reservation. Results use nested
literal arrays for tagged inspection; wire JSON also supports dictionaries below.
This demonstrates local inventory behavior, without HTTP, journals, or a cluster.

The error example exercises inventory validation plus typed handlers, `pass`, and
cleanup ordering:

```sh
./smalltalk-rs/target/debug/smalltalk-rs run src/ServiceTalk.st examples/errors-local.st
```

It returns the validation message, `Offline`, and trace `IOC`: the inner handler
and outer handler run before cleanup. The original `STService invoke:arguments:`
also runs in compatibility tests; its success/validation/remote/storage branches
select 200/422/502/503. The newer request suite uses the original response
serialization too, as described below. This is local dispatch coverage.

`run FILE...` installs/evaluates each traditional file-in in order in one runtime.
`eval FILE` evaluates one script without file-in chunk decoding. The final result
must be a literal value (including nested arrays); classes, ordinary instances,
blocks, and cyclic results cannot yet be encoded. These inspection values are
not the ServiceTalk HTTP/JSON envelope. Errors exit nonzero without partial output.
JSON floats use a `float-bits` tag containing the unsigned decimal IEEE-754 word;
floating-point Smalltalk source literals are still unsupported.

## Wire JSON

The original parser/encoder implements the data calls already present in the
services: `STONJSON fromString:` creates real mutable Smalltalk arrays/dictionaries,
and `STONJSON toString:` serializes them. `STONJSON` is a compatibility class name,
not an imported implementation. Business methods still execute as Smalltalk.
`run-json FILE...` installs/evaluates files like `run`, then writes the final
result as ordinary wire JSON, allowing dictionary results:

```sh
./smalltalk-rs/target/debug/smalltalk-rs run-json src/ServiceTalk.st examples/json-local.st
```

The example parses a message, invokes unchanged inventory methods, round-trips the
receipt and returns `result`, `catalog`, and a journal-shaped `version: 1` record.
Stock ends at notebook 8 / pen 25. It copies the receipt for the journal field
because Pharo JSON rejects shared container references. This is local data
interchange; it does not open a socket or write a journal.

Supported wire values are nil/null, booleans, signed 64-bit integers, finite
binary64 decimals/exponents, strings/symbols, arrays, and dictionaries with
string/symbol keys. Duplicate object keys use the last value. Shared arrays/maps
and cycles fail, matching the Pharo oracle; repeated strings are allowed.
Byte arrays, characters, classes, blocks and arbitrary objects are unsupported.
Key order and numeric/escape spelling need not match Pharo byte for byte.

JSON numbers with a decimal point remain floats, even `1.0`. Exponent forms
without a decimal point become integers when exactly integral (`1e2`, `100e-2`),
matching Pharo's quantity-validation behavior. Nonintegral exponents use binary64;
Pharo uses exact Fractions for some such forms, an unsupported numeric distinction.
`isFloat`, equality, class and string
inspection are available; float arithmetic, full numeric hierarchy/identity and
source syntax remain pending. Integers outside i64 and nonfinite floats fail;
binary64 rounding and underflow apply. No arbitrary-precision JSON numbers yet.

The parser consumes the complete input, with JSON whitespace/number rules,
UTF-8 strings, escapes and paired UTF-16 surrogate decoding. It rejects unescaped
controls, invalid/unpaired surrogates, invalid escapes and trailing data. Errors
from the Smalltalk API are catchable `Error` instances; parse locations use UTF-8
byte offsets. Parsing/encoding are capped at 4 MiB, 64 nested child levels and
100,000 value nodes. Runtime steps may impose a lower limit, especially with
linear dictionaries. Intermediate string copies are also bounded before encoding.
These are development limits, not a hardened network boundary or full Pharo
parser-extension parity. The future HTTP layer must retain its own request limit.

The public `json::{parse, stringify, Value}` module is independent of execution.
`Runtime::json_parse` / `json_stringify` map to/from runtime values, resetting the
external-call budget. All implementations are original and use only std, following
the public [RFC 8259](https://www.rfc-editor.org/rfc/rfc8259) behavior specification.
No specification code or third-party JSON implementation was copied.

## Outbound HTTP

The original `STRemoteObject` methods now execute on Rust against live services.
For a mixed-runtime counter example, start the existing Pharo server in one terminal:

```sh
./scripts/serve counter 19081
```

Then run the original Smalltalk proxy through smalltalk-rs in another terminal:

```sh
./smalltalk-rs/target/debug/smalltalk-rs run-json src/ServiceTalk.st examples/remote-counter.st
```

The example sends two `add: 3` messages and returns `before`, `after` and `value`.
`after` is six greater than `before`. Change its URL when using another port.
The Rust client never starts another interpreter; this example deliberately uses
the retained Pharo server as a protocol peer. It is not a Rust-only cluster yet.

Original Smalltalk compatibility methods provide the subset of `ZnClient`,
`ZnEntity` and outbound `ZnResponse` used by the proxy: URL, timeout, JSON entity,
POST, status/contents and close. Those names preserve the existing API; no Zinc
code/library was imported. `STHttpTransport` delegates socket/framing work to
the original `http::post` implementation over `std::net`. The selector/arguments
envelope, DNU forwarding, JSON parsing, remote errors and facade/order business
behavior remain the unchanged Smalltalk source.

Each POST owns one connection, closed on success or failure. No retries or
redirects occur; options accept only `numberOfRetries: 0` and `followRedirects:
false`. Timeout defaults to two seconds; Smalltalk accepts integer seconds 1..300.
One deadline covers connection establishment, writes and all response reads,
including slow progress. Network/framing/UTF-8 errors are caught by the original
proxy and become `STRemoteError`. Non-200 statuses remain available to its
existing Smalltalk error handling; fault text need not match Pharo's I/O messages.

The initial transport supports plain `http://` numeric IPv4/bracketed IPv6 URLs
and `localhost` (mapped directly to IPv4 loopback), ASCII URI encoding and headers,
HTTP/1.0 or 1.1 replies, content-length, HTTP/1.1 chunked and close-delimited bodies, and
up to five informational replies before the final response. It bounds request and
response bodies at 4 MiB, headers/trailers at 16 KiB, chunk lines at 16 KiB and
chunks at 100,000. Ambiguous/duplicate lengths, unsupported transfer/content
encodings, malformed framing and truncated bodies fail explicitly. The runtime
JSON client requires a UTF-8 body; the public `http::post` API returns body bytes.
HTTP/1.0 responses containing Transfer-Encoding are rejected, including bodyless
and informational responses, as required by
[RFC 9112 section 6.1](https://www.rfc-editor.org/rfc/rfc9112.html#section-6.1).
This malformed-input check is an explicit transport constraint, not a claim of
matching Pharo's handling of invalid messages.

The shared request/response chunk decoder accepts spaces and tabs between a
chunk size and an extension's semicolon, including the final zero chunk, per
[RFC 9112 section 7.1.1](https://www.rfc-editor.org/rfc/rfc9112.html#section-7.1.1).
It still rejects leading whitespace, spaces within the hexadecimal size and
trailing whitespace on size lines without an extension. Extensions are ignored;
this does not establish full extension-syntax validation or general HTTP parity.

DNS hostnames, TLS, proxies/authentication, redirects/retries, compression,
connection reuse and arbitrary Zinc APIs are unsupported.
These are development transport limits and a documented subset, not a complete
HTTP framework. Journal I/O remains a separate migration stage.
Successful placement/lookup/repeat/recover and retained pending
intent are tested locally on Rust with a Pharo inventory peer. Array filtering
now also enables the unchanged pending-order listing in local compatibility tests.

Behavioral references are the public [HTTP semantics](https://www.rfc-editor.org/rfc/rfc9110.html)
and [HTTP/1.1 framing](https://www.rfc-editor.org/rfc/rfc9112.html) specifications.
The implementation and fixtures are original; no specification code was copied.

## Request routing and dispatch

The unchanged `STService handleRequest:`, `capabilities`, `dispatch:`,
`invoke:arguments:`, `json:status:` and `error:status:` now execute on Rust.
Original embedded Smalltalk implements the required `ZnRequest`, `ZnMessage`,
`ZnResponse`, `ZnEntity`, `ZnStatusLine` and `ZnUrl` compatibility protocols.
Those names identify the API subset used by the service; no Zinc implementation
was copied or installed. `Array detect:ifNone:` and `select:` are also original
Smalltalk methods, enabling export lookup and sorted, defensive pending-order
listing. Predicates run once per visited element; detect stops at the first match
and evaluates its fallback only when absent. Selected arrays are new and mutable,
while their elements retain identity.

Run the focused comparison with the reference Pharo runtime installed:

```sh
python3 tests/rust_dispatch.py
```

The test-only `STDispatchService` overrides **only `enqueue:arguments:`**, calling
the inherited invocation directly instead of starting a mailbox. It does not
override request routing, export/arity checks, error handling or serialization.
The independent Pharo process loads the same fixture with its own Zinc objects
and standard collections; it never loads the new embedded core.
All 97 scenarios also have explicit expected outcomes. They cover health, service status and
capabilities, method/path precedence, missing versus empty entities, malformed
JSON and envelopes, unexported and wrong-arity messages, binary selectors,
4096/4097-character boundaries including Unicode, typed service failures,
serialization failure status, recovery after rejected calls, routed inventory
deduplication, and pending-order filtering/copies. Error text from native
serialization faults is not claimed identical; its 422 status is compared.
Each Rust process runs with an empty environment and unusable executable PATH.

`ZnRequest method:url:`, `get:` and `post:` accept a `ZnUrl` or an origin-form
string such as `/messages` or `/health?probe=1`. The original native
`http::request_path` bounds targets at 8192 ASCII bytes, removes the first slash
and query, and decodes percent-encoded UTF-8 once. Repeated/trailing slashes and
literal plus signs retain their meaning. Absolute URLs, fragments, raw non-ASCII,
controls, invalid escapes/UTF-8, and decoded dot segments are rejected explicitly;
full URL normalization and the broader Zinc URL/header API remain unsupported.
These objects are an embedding boundary, not a wire HTTP request parser.
The existing service body check remains **4096 Smalltalk characters**, including
Unicode; the transport's separate byte limits must not silently replace it.

This request-only suite opens no inbound socket and starts no service worker.
Mailbox/admission coverage is separate below. Listener lifecycle, wire headers/content types and journal coverage are
documented in the later inbound HTTP and persistence sections. The Pharo
backend remains available as the reference.
The public API references are the preserved upstream
[`ZnRequest`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Zinc-HTTP/ZnRequest.class.st),
[`ZnMessage`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Zinc-HTTP/ZnMessage.class.st),
[`ZnResponse`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Zinc-HTTP/ZnResponse.class.st),
and [`ZnUrl`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Zinc-Resource-Meta-Core/ZnUrl.class.st).

## Processes and the service mailbox

`BlockClosure fork` / `forkAt:`, `Processor activeProcess`, priorities and `yield`,
`Process terminate` / `isTerminated`, counting semaphores, timed waits, mutex
`critical:`, and blocking FIFO `SharedQueue` now execute on Rust. Process stacks
use original interpreter execution on standard-library threads. **Only one
process owns the shared heap at a time**; the complete arena moves between them
at waits/yields and interpreter safe points. There is no unsafe Rust, external
scheduler, or copied VM implementation. Captured cells and object identities stay
shared; handlers, return homes and execution stacks stay local to each process.
Nonlocal returns cannot jump into another process.

Ready processes run at the highest priority, FIFO within a priority. Equal-priority
processes rotate at explicit yields or 256-step safe points. A semaphore wait
suspends without polling, and signals wake FIFO waiters. `critical:` installs
native cleanup atomically with acquiring its permit, avoiding cancellation gaps.
Termination is synchronous for child processes: it unwinds the child's active
`ensure:` blocks, removes resource waiters and returns reserved mutex permits.
Unhandled child faults are retained by `Runtime::process_failures()` and do not
enter a parent's exception handlers. Outbound HTTP releases arena ownership while
the socket operation waits, so other Smalltalk processes can continue. It
reacquires ownership before constructing Smalltalk response/error objects.

Run the process/mailbox comparison:

```sh
python3 tests/rust_processes.py
```

Its fixture starts the mailbox setup from `STService startOn:` without opening a
listener. **`enqueue:arguments:`, admission, invocation/JSON and `stop` are inherited
from the shared application.** Twenty-six scenarios agree with independent Pharo and explicit outcomes.
Forty concurrent callers produce 32 successful calls and eight 503 busy replies.
A gated worker verifies that health/capabilities and invalid envelopes bypass
the mailbox; cancelling a caller retains its slot until its accepted work finishes.
Receiver errors release slots and subsequent calls succeed. Queued expiry skips
execution and retains a bounded tombstone until drained; running work outlives
the queue timer. This is in-process
service concurrency, not HTTP server/disconnection acceptance.

Sixteen Rust tests additionally cover safe-point progress, child fault diagnostics,
queue reuse after cancelling a reader, bounded shutdown, and continued execution
during a delayed HTTP reply. The pinned Pharo oracle did not reliably reuse the
queue after that reader cancellation; only its cleanup/termination and queued
item count are compared. Positive timeout waits avoid zero-deadline races in the
reference VM. `waitTimeoutMilliseconds:` returns true on timeout, false on signal;
Rust checks an immediately available permit before its zero-timeout deadline.

This is a bounded process subset: priorities 1..80, 128 live processes including
the embedding process, 8 MiB host stacks, queues up to 1,000,000 items, and integer
timeouts 0..300,000 ms. Negative timeouts are rejected, rather than Pharo's clamp.
The default 100,000-step budget applies per external call or blocked-process turn;
ordinary yields do not reset it. Dequeuing a work item or accepting a request also
starts a fresh turn, so a server is not limited by its lifetime request count.
Limits can prevent ensured Smalltalk cleanup.
Process records/heap allocations are retained until runtime drop; GC, general
suspend/resume, priority mutation, copying scheduler resources and the broader
process API remain pending; resource copies fail explicitly.
Completed host threads are joined as new processes are started, so their OS
stacks do not accumulate until runtime drop.
Background work requires a driven interpreter, not an idle embedding handle.
Dropping the root cancels and joins its workers; shutdown rejects cleanup that
would block again. Native HTTP cancellation waits for its existing I/O deadline
before unwinding, rather than interrupting an OS socket operation asynchronously.

Public behavioral API references are the preserved upstream
[`Semaphore`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Kernel/Semaphore.class.st),
[`Process`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Kernel/Process.class.st),
[`ProcessorScheduler`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Kernel/ProcessorScheduler.class.st)
and [`SharedQueue`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Collections-Sequenceable/SharedQueue.class.st).

## Inbound HTTP and Rust clusters

Build once, then select the Rust backend for the existing launchers and both
Smalltalk clients. The demo chooses free ports and cleans up its services:

```sh
cargo build --offline --locked --manifest-path smalltalk-rs/Cargo.toml
ST_BACKEND=rust ./scripts/demo
ST_BACKEND=rust ./scripts/demo --shop
ST_BACKEND=rust ./scripts/cluster cluster.json
ST_BACKEND=rust ./scripts/cluster examples/shop.json
```

The default backend remains Pharo; `ST_BACKEND=pharo` selects it explicitly.
`scripts/run-st` centralizes backend selection, and `scripts/serve` rejects Rust
`ST_DATA_DIR`/persistent configurations before creating or locking a directory.
The launchers are existing Python/shell tooling. The Rust runtime itself starts
no other program and requires neither Python nor Pharo; for example:

```sh
ST_ROLE=counter ST_PORT=19081 ./smalltalk-rs/target/debug/smalltalk-rs st src/ServiceTalk.st scripts/serve.st
# In a second terminal:
ST_ROLE=facade ST_PORT=19082 ST_PEER=http://127.0.0.1:19081 ./smalltalk-rs/target/debug/smalltalk-rs st src/ServiceTalk.st scripts/serve.st
# In a third terminal:
ST_URL=http://127.0.0.1:19082 ./smalltalk-rs/target/debug/smalltalk-rs st src/ServiceTalk.st scripts/client.st
```

`st FILE...` executes file-ins for their effects without printing a return value.
The original `serve.st`, `client.st`, `shop-client.st` and `src/ServiceTalk.st` are
unchanged. Original embedded Smalltalk implements the required `ZnServer`
configuration, acceptor/handler processes, delegates and stop. Rust supplies
bounded socket I/O and framing; application routing, exports, status selection,
message invocation, the 32-slot mailbox and all domain behavior remain Smalltalk.
The required host subset adds decimal-string `asInteger`, `caseOf:otherwise:`,
dictionary `at:ifPresent:`, environment snapshots, stdout, file existence and
bounded delays. The persistence section below adds binary files and recovery.

The listener binds only IPv4 loopback. It accepts HTTP/1.0 or 1.1 origin-form
requests, content-length or chunked bodies, and UTF-8 data. Each connection serves
one request and returns JSON with `Connection: close`. HEAD suppresses the body;
204/304 responses omit both body and Content-Length. HTTP/1.1 requires one Host
header. Duplicate/invalid lengths, ambiguous framing, folded/malformed headers,
invalid UTF-8, unsupported encodings and malformed/truncated chunks fail before
dispatch. There are 16 KiB of header/trailer allowance, 8192-byte request targets,
4 MiB transport bodies and at most 64 concurrent sockets. The original service
separately retains its 4096-character body limit. A full socket cap closes excess
connections; the distinct 32-slot service cap returns the existing 503 JSON error.
One two-second deadline covers accepted request headers/body, and a separate
two-second deadline bounds response writes after application work finishes.

Socket waits release heap ownership. Explicit stop and runtime drop close
listeners and accepted sockets before joining process cleanup. Closed sockets
release descriptors immediately even while their arena handles remain retained.
Ten Rust tests cover framing, byte lengths, HEAD/bodyless responses, one-deadline
slow reads, malformed input, resource capacity, start failure, stop and drop.
The live suite includes 350 sequential requests with bounded descriptor/thread
counts, 64 incomplete readers plus excess rejection/recovery, Unicode limits,
startup errors, pure Rust scripts with unusable PATH, and mixed Pharo/Rust peers
in both directions. Both complete in-memory demos pass on each backend.

Run the original wire suites, including persistence, against Rust:

```sh
make test-rust-server CARGO=cargo
# Optional independent Pharo peers (requires the reference runtime):
ST_MIXED_TESTS=1 python3 tests/rust_server.py
ST_MIXED_TESTS=1 python3 tests/rust_persistence.py
```

The target runs seven focused server cases, three direct persistence cases
and eight native cluster cases (three optional Pharo comparison cases are
skipped by default), plus all 50 original
integration/configuration/inventory/orders/persistence/admission tests and four
queue-deadline cases plus three inspection and five shared diagnostics cases on Rust. All 62 wire cases pass
on the default Pharo backend.
SIGINT/SIGTERM use normal OS process termination; the existing supervisor cleans
up its child processes. The native supervision section documents the Linux x86-64 supervisor and
signal adapter. TLS, keep-alive/pipelining, Expect/100-continue, compression,
absolute-form/proxy targets, general URL normalization, full Zinc APIs and
arbitrary filesystem/stream APIs remain unsupported. The runtime still retains
arena/process records and has the documented numeric/language limits.

Behavioral references are public [HTTP/1.1 framing](https://www.rfc-editor.org/rfc/rfc9112.html#section-6.3),
[HTTP content lengths](https://www.rfc-editor.org/rfc/rfc9110.html#section-8.6),
and the preserved [`ZnServer` API](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Zinc-HTTP/ZnServer.class.st).
The code is original and no reference implementation or specification code was copied.

The original execution layer compiles syntax trees to internal node/code indices
and interprets actual Smalltalk messages. It supports declared instance fields,
instance/class-side methods, inherited lookup, lexical `super`, `self`, dynamic
`perform:withArguments:`, and `doesNotUnderstand:` message objects. Ordinary methods
implicitly return their receiver; explicit returns carry a home activation.
Closures capture shared lexical cells and their receiver, keep block-local scopes
separate, and can escape. A nonlocal return unwinds to its active defining home;
returning after that home exits fails with `BlockCannotReturn`. `ensure:` cleanup
runs on normal completion, nonlocal return, and signaled errors. Development
execution limits can prevent cleanup; their behavior is described below.

The initial native core operations cover checked integer arithmetic/comparison,
booleans and lazy conditionals, nil conditionals, block invocation/loops, strings
and symbols, array/byte-array allocation and indexing, array iteration/collection,
copying, identity, and equality. Equal literals within one compiled unit share
constant objects; literal arrays/byte arrays are read-only and copies are writable.
Dynamic arrays allocate each time. Cascades evaluate their receiver once.

The original [embedded core](src/core.st) implements associations (`->`, key/value
access and equality), dictionary creation, lookup, replacement, presence/size,
enumeration, shallow copying and equality, plus array `includes:`, `detect:ifNone:`, `select:`, `asArray`,
`sorted` and `sorted:`. These are ordinary Smalltalk methods parsed and executed
by this runtime, embedded at build time with no separate installed library.
The collection methods use native string/symbol relational comparison with
Unicode scalar order. Sorting copies its input and uses stable insertion sort
when the comparison block orders equal elements with `<=`.

Dictionary storage is a linear array of associations, compared through Smalltalk
`=`, with no hashing. Replacement preserves the stored key; shallow copies own
new associations and share their keys/values. Missing keys and present nil values
remain distinct. Lookup is O(n), and adding a key copies the array; this is a
small-example implementation, not Pharo's full hashed collection library.
Iteration order is unspecified; comparisons deliberately sort keys where needed.
Hash APIs, key removal, the complete collection hierarchy/protocol, and guarantees
for mutating keys or dictionaries during enumeration are not implemented.

`Exception` and `Error` are original Smalltalk classes with ordinary inherited
message fields. Class/instance `signal` and `signal:`, `messageText`,
`messageText:`, and the class `name` protocol support the existing service error
subclasses. Block `on:do:` selects the nearest dynamically active matching class
or superclass handler; its result abandons the protected computation. Handlers
can take zero arguments or one exception argument. `pass` delegates to an outer
handler at the signal point; protected `ensure:` blocks run while unwinding after
the chosen handler returns. Handler failures are outside their own protection.
Nested handlers, explicit nonlocal returns and cleanup preserve their scopes.

The exception protocol is deliberately incomplete. Filters must be a single
`Exception` subclass, and `pass` is supported within an active handler. Exception
sets, `resume`, `retry`, explicit exception `return:`, `outer`, `resignalAs:`,
`ifCurtailed:`, context inspection, notifications and debugger integration are
pending. Native execution faults become generic `Error` instances; Pharo's
specific native fault classes/messages (such as `ZeroDivide`) are not equivalent.
Parse/compile failures are outside runtime handlers. Execution step/nesting limits
abort the evaluation and cannot be caught by application handlers; exhausted
limits can also prevent ensured cleanup. Each subsequent external call gets a
fresh budget, and handler frames are removed on every normal/exceptional exit.

This is still a partial runtime:

- Integers are checked signed 64-bit values. Overflow and larger parsed literals
  fail explicitly; arbitrary-precision integers, fractions, and numeric class/identity
  parity outside the normal small-integer range remain to be implemented.
- The core class hierarchy is a bootstrap subset. Full metaclasses, class variables,
  class redefinition, full collections, mutable string operations,
  and the full exception hierarchy/protocol are pending. Unsupported sends fail.
- Bindings resolve when used; there is no complete Pharo semantic-analysis pass.
  Locals start at nil, arguments are read-only, and undeclared writes fail.
- The arena retains objects, frames, and compiled code until the runtime is dropped;
  garbage collection is pending. File-in installation is incremental, not atomic.
- Each external evaluation/send defaults to 100,000 execution steps, with 256 nested
  expression activations. Indexed allocations are capped at 1,000,000 elements.
  These development limits report errors; they are not a hardened resource sandbox.

The embedding API is `runtime::Runtime::{eval, load_file, send_message, value_json,
json_parse, json_stringify, process_failures}`.
Values and arena handles must be used only with the runtime that produced them.
No code path calls another interpreter or embeds hardcoded counter/shop behavior.


## Service inspection

Shared Smalltalk implements `GET /status` with identity, mailbox usage and an
on-demand direct-dependency `/health` probe. See the [response and semantics](../README.md#inspect-a-service).
Both launchers propagate configured names with ST_NAME; direct native `serve`
uses the role by default. No Rust role-policy table or new runtime primitive
was added: the existing GET/JSON, process and semaphore APIs execute the policy.
Status always uses HTTP 200 with a boolean readiness result; wrong methods return
405. A bounded one-second probe accepts only peer HTTP 200, with no redirects or
retries, and closes the client on every path. It does not invoke the receiver,
change journal state, walk dependencies recursively or change `/health` behavior.

Three `tests/inspection.py` cases run unchanged against both backends and cover
all roles, custom/default names, exact snapshots, method errors, no state changes,
offline/recovered peers, 200/204/302/500 and a slow peer. Existing saturation tests
also inspect a full mailbox; launcher tests verify configured identities. The
copied-binary lifecycle test observes status with no usable PATH or source files.
Six inspection comparisons are included in the dispatcher suite; correlation
validation brings its total to 97 explicit/Pharo outcomes.
Direct peer liveness does not imply available mailbox capacity or successful
business/storage operations. Connection limits and scheduler latency apply.
Correlation and useful request logs are documented below.

## Request correlation and logs

Shared Smalltalk supports optional bounded `requestId` metadata in message JSON,
propagates it through remote proxies and writes structured UTF-8 JSON lines to
stderr. See [events, examples and limits](../README.md#correlate-a-request).
Response bodies, business arguments and journal formats remain compatible. The
caller and mailbox worker each bind one `STRequestContext` explicitly; proxies
forward its ID without translating service behavior into Rust.

The runtime adds only generic class-side `DynamicVariable value` and
`value:during:` support: original per-process maps keyed by subclass, nil defaults,
nested restoration on normal return, nonlocal return, errors, limits and termination.
Forked processes start unbound. Independent Pharo agrees on handler timing: a
handler sees the faulting binding while active; restoration follows unwind.
General ProcessSpecificVariable APIs, instance access, default hooks and custom
inheritable bindings are unsupported. Native stdout/stderr now accept byte arrays
as well as strings so Smalltalk can supply complete UTF-8 records in one write.
Public API references and original Pharo notices are linked in [UPSTREAM.md](../UPSTREAM.md#dynamic-binding-api-reference).

Two new process tests and six new differential cases check binding isolation and
cleanup; one stdio test checks exact Unicode and arbitrary bytes from a binary
with no inherited environment. Five shared HTTP cases test IDs, forwarding,
concurrent isolation, rejected IDs, unchanged responses, failure statuses and
payload exclusion. An optional sixth case checks both mixed-runtime directions.
Queue-deadline tests assert expired IDs have replies without worker-start records.
The dispatcher suite adds 13 ID boundary/validation cases. Local generated IDs
are lifetime/port scoped rather than globally unique; logs are best effort and
reply events do not establish network delivery. There are no timestamps, rotation,
collector, deduplication or implicit context inheritance. Correlation/diagnostics and the documented end-to-end [example acceptance](ACCEPTANCE.md)
are complete within the stated limits.

## Journal persistence and recovery

The unchanged `STJournal`, inventory replay, pending-order intents and recovery
methods now execute on Rust. The implementation adds generic std filesystem
operations and original Smalltalk `File`/`OrderedCollection` methods; Rust contains
no reservation, order or journal transition policy. No third-party dependency or
external executable is required by the binary. Rust 1.95 or newer is required
(the checks here use 1.101); native locking uses the standard library.

```sh
ST_BACKEND=rust ./scripts/cluster examples/shop-persistent.json
# Direct standalone inventory, with no Python launcher or Pharo:
ST_ROLE=inventory ST_PORT=19181 ST_DATA_DIR=.data/rust-inventory \
  ./smalltalk-rs/target/debug/smalltalk-rs st src/ServiceTalk.st scripts/serve.st
```

For `st` mode with `ST_DATA_DIR`, the Rust CLI validates an inventory/orders role
and nonempty path, creates the directory, then acquires a nonblocking exclusive
`.lock` file lock before executing any source. It retains the handle through
interpreter shutdown; the OS releases it after exit or SIGKILL. The Python
launcher delegates Rust ownership to this code and retains Pharo's inherited
`flock` path. On the tested Linux filesystem these locks interoperate. Direct
library users and other CLI modes must arrange their own ownership. Locks are
advisory coordination between cooperating writers; do not replace/remove `.lock`
or modify journals while a service owns the directory.

The existing version-1 numbered JSON files are preserved exactly in structure.
Smalltalk ignores unpublished `receipt.pending`, verifies contiguous sequences
and domain transitions, writes UTF-8 bytes, flushes and syncs the file, closes it
in `ensure:`, then publishes by same-directory rename. Errors retain the original
storage latch/503 behavior and prevent uncommitted in-memory state changes.
Renaming refuses an existing destination under the directory ownership contract.
Rust and Pharo can restart from each other's completed and pending records;
stop the current owner before switching. The 15 existing persistence tests pass
on Rust, including crashes, duplicate requests, failed writes, legacy completed
orders, corrupt records, pending recovery and single-writer locks. Focused tests
also exercise direct binary startup with unusable PATH, SIGKILL/reacquisition,
bidirectional Pharo/Rust journal replay and cross-backend locking.

The file subset includes path joining/name/extension, children, existence/type,
UTF-8 contents, delete, basename rename, binary write streams, `nextPutAll:`,
`flush`, `sync`, `close`, and `String>>utf8Encoded`. `File named: ... writeStreamDo:`
closes on errors, nonlocal returns and process termination. It is not Pharo's
complete filesystem library or a text-stream implementation. Contents are bounded
to 4 MiB and directories to 100,000 entries; non-UTF-8 filenames are unsupported.
Native file I/O releases interpreter heap ownership, but filesystem operations
have no cancellation/deadline guarantee. `st` programs have a bounded 10,000,000-step budget per file-in/turn so journal
replay can precede server startup; expressions/inspection and Runtime::new retain
the 100,000-step default. A 100-record replay test also verifies numbered files
are sorted numerically and no file descriptors leak. Budget and retained arena
still limit large journals; compaction/GC remain pending.

As in the original journal, the file is synced before rename; the parent directory
is not synced. These tests cover process crashes and replay, **not power-loss
or filesystem-failure durability**. Network filesystems, hostile concurrent
filesystem changes and non-Linux lock interoperability have not been validated.
No log format migration, compaction, encryption or automatic repair is added.

Public API references: [Rust file locking and sync](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock)
and [same-filesystem rename](https://doc.rust-lang.org/std/fs/fn.rename.html).
The implementation is original code using these standard-library APIs.


## Native configuration checking

The standalone binary validates the existing cluster JSON schema and prints a
normalized array of services in dependency order:

```sh
./smalltalk-rs/target/debug/smalltalk-rs check-config cluster.json
./smalltalk-rs/target/debug/smalltalk-rs check-config examples/shop-persistent.json
```

`check-config` takes exactly one file. Success prints JSON to stdout and returns
zero; invalid input prints a diagnostic to stderr, leaves stdout empty and returns
nonzero. It reads the configuration and resolves paths but does not bind ports,
probe health, create state directories, acquire state locks or start services.
An occupied service port does not invalidate this configuration-only check.
`ST_DATA_DIR`/`ST_ROLE` in the caller's environment do not affect the check.

The new original [STClusterConfiguration](../src/ServiceTalk-Cluster.st) class
performs the schema, role/field/name/port/peer validation and dependency ordering
through normal Smalltalk execution. The binary embeds this source along with its
existing core; a copied binary works from an empty directory with unusable PATH.
Rust provides bounded JSON loading, generic blank-string/path host calls and
command glue. It contains no configuration role table or dependency algorithm.
This policy can be reused by the future native supervisor. The native supervisor below reuses this policy. The Python launcher remains
the Pharo reference path.

The accepted schema matches `scripts/cluster`: a sole nonempty `services` array;
unique ASCII service names and integer ports in 1024..65535; exact per-role fields;
configured peers for facade/orders; optional nonblank data_dir for inventory/orders;
and no dependency cycles. Input order is retained within each available dependency
batch, matching the existing launcher's observable ordering. State paths resolve
relative to the real configuration file's parent, following symbolic links before
`..` and preserving nonblank leading/trailing spaces. Missing state directories
are normalized without creation. Duplicate JSON keys use the last value.
Configuration numbers preserve the integer/float token distinction: `18000` is
an integer port; `18000.0` and `18e3` are rejected. The existing STONJSON service
number behavior is unchanged.

Six Rust tests and `tests/rust_config.py` cover generated DAGs, all example files,
invalid fields/types/names/ports/peers/cycles, Unicode/blank paths, symlinks and
missing components, input paths with quotes/newlines, direct copied-binary use,
occupied ports without binding, invalid command arguments, and state left untouched.
The Python launcher supplies an independent configuration oracle. Sixteen policy
cases also execute on Pharo with its own collections and test-only host adapters;
the Rust core is not loaded into that oracle.

Limits: checks use the existing 4 MiB / 64-level / 100,000-node JSON bounds,
i64/finite-f64 numbers, a 10,000,000-step interpreter budget and retained arena.
Path resolution follows at most 40 symlinks and is tested on Linux; it is not a
filesystem permission, availability or security check. Resolution of nonexistent
or inaccessible components is best-effort; startup must still validate actual
resources. Native lifecycle coverage is described below; configuration checking itself
does not test resource availability. No runtime fallback or third-party dependency is added.

Public behavioral references: [Python JSON number decoding](https://docs.python.org/3/library/json.html#json-to-py-table),
[Path.resolve](https://docs.python.org/3/library/pathlib.html#pathlib.Path.resolve),
and Rust [path components](https://doc.rust-lang.org/std/path/enum.Component.html)
/ [symlink reading](https://doc.rust-lang.org/std/fs/fn.read_link.html).
Only API behavior was referenced; the implementation is original.


## Native cluster supervision

On Linux x86-64 the binary runs the complete existing programs without Python,
Bash, Pharo, a source checkout, or other executables in PATH:

```sh
./smalltalk-rs/target/debug/smalltalk-rs demo
./smalltalk-rs/target/debug/smalltalk-rs demo --shop
./smalltalk-rs/target/debug/smalltalk-rs cluster cluster.json
./smalltalk-rs/target/debug/smalltalk-rs cluster examples/shop-persistent.json
./smalltalk-rs/target/debug/smalltalk-rs client http://127.0.0.1:19082
./smalltalk-rs/target/debug/smalltalk-rs shop-client http://127.0.0.1:19182
# Standalone service, with the original environment inputs:
ST_ROLE=inventory ST_PORT=19181 ST_DATA_DIR=.data/rust-inventory \
  ./smalltalk-rs/target/debug/smalltalk-rs serve
```

`serve` embeds the shared ServiceTalk.st and original serve.st; client commands embed their
unchanged Smalltalk scripts. A client URL is supplied through an image-local
ST_URL override, shared with that image's Smalltalk processes and isolated from
the OS environment and other runtimes. `demo` selects free ports in the existing
example configuration, starts its services, runs the original Smalltalk client,
and cleans up on completion or failure. Its final line is the original JSON
result. `cluster` takes one configuration file, prints `ready NAME URL pid=PID`
for each service and `Cluster ready. Press Ctrl-C to stop.` after startup.

The supervisor uses the Smalltalk configuration policy to validate/order all
services, then reserves every configured loopback port before launching anything.
It never kills an occupied port's owner. Each child executes this same binary's
`serve` command in a separate process group, with explicit role/port/peer/state
inputs; ST_NAME is set to the configured name and inherited ST_DATA_DIR/ST_PEER
are cleared first. Configuration-relative
persistent paths and the existing process-owned journal locks remain compatible.
Smalltalk's `isHealthy:` method makes bounded GET /health requests through the
original ZnClient subset; readiness requires HTTP 200. Each service has a
20-second startup deadline, with one-second probes. All started children are
checked during startup and steady state. Child failure returns nonzero and
stops remaining children; failures to bind, spawn, replay or become ready also
release reservations and clean up already started services.

Ctrl-C/SIGTERM request orderly reverse-order cleanup and exit zero. Each live
child group receives SIGTERM, then SIGKILL if it has not exited in five seconds;
children are reaped before returning. Groups are never signaled after reaping
has made their IDs reusable. A signal during startup prevents final readiness
announcement. Repeated stop signals are safe during cleanup. Existing
`ST_BACKEND=rust` cluster/demo wrappers exec these native commands; the default
Pharo reference path and existing launcher APIs are retained.

Rust's core/std provide the interpreter, processes, networking and filesystem.
The new, small **original Linux x86-64 signal adapter** uses `core::arch` for the
kernel rt_sigaction/rt_sigreturn/kill ABI, without a C FFI library, dependency
crate, shell command or copied implementation. Its handler only stores to a
lock-free atomic flag; all I/O, locks, waiting, cleanup and Smalltalk run outside
signal context. SIGCHLD is normalized to its default while children are owned, preventing
automatic reaping from an inherited ignored disposition. All previous signal
dispositions are restored when supervision ends. This
adapter is architecture-specific; native supervision rejects other targets
before binding or launching. Existing non-supervisor runtime APIs retain their
documented platform subsets. Like the previous launcher, SIGKILL of the
supervisor cannot run cleanup and may leave services requiring manual cleanup.
No external process tree beyond the native service group model is supported.

Tests cover copied-binary counter/shop demos and clients with unusable PATH,
both stop signals, repeated signals, dependency ordering, child SIGKILL,
interrupted replay/startup, malformed journal rollback, lock reacquisition,
occupied ports, a stopped child's bounded escalation, and immediate port reuse.
Three internal lifecycle tests inject later spawn failure, shortened readiness
timeout and stop during startup; a test-only child helper uses only this crate.
Added Rust tests check HTTP GET and per-image environment isolation across forks.
Readiness status behavior is compared with Pharo. Signal/cleanup tests also pass
in an optimized release build; the resulting GNU_STACK is non-executable.

The native launch milestone forms part of the completed example; it does not
establish full language compatibility. Queue-wait cancellation is implemented
in shared `STService` Smalltalk with the existing timed semaphore primitive. The
one-second timer cancels only queued work; the atomic worker/caller transition
prevents late execution after an explicit queue-expiry 503. Canceled entries hold
slots until drained, so repeated retries remain bounded. Running work completes
without a queue execution deadline. Four `tests/queue_deadlines.py` HTTP cases on
each backend cover saturation, tombstones, disconnected queued callers, receiver
errors, completion before expiry, and same-ID order recovery. Capacity-only
fixtures use a longer test policy to isolate admission from expiration. Service
and direct-dependency inspection, request correlation and logs are implemented
above; the final documented [acceptance scenario](ACCEPTANCE.md) also passes;
existing HTTP/JSON/journal, arena, numeric and durability limits still apply.

Public ABI references: Linux [sigaction](https://man7.org/linux/man-pages/man2/sigaction.2.html),
[sigreturn](https://man7.org/linux/man-pages/man2/sigreturn.2.html),
[syscall registers](https://man7.org/linux/man-pages/man2/syscall.2.html),
[kill groups](https://man7.org/linux/man-pages/man2/kill.2.html), and the kernel's
[x86 signal ABI](https://github.com/torvalds/linux/blob/master/arch/x86/include/uapi/asm/signal.h)
/ [syscall numbers](https://github.com/torvalds/linux/blob/master/arch/x86/entry/syscalls/syscall_64.tbl).
Only ABI definitions were referenced; no kernel or third-party implementation
is embedded. Existing license/provenance notices remain unchanged.

## Compatibility oracle

With the existing pinned Pharo runtime installed (`./scripts/setup`), run:

```sh
python3 tests/rust_lex.py
python3 tests/rust_parse.py
python3 tests/rust_exec.py
python3 tests/rust_json.py
python3 tests/rust_http.py
python3 tests/rust_dispatch.py
python3 tests/rust_processes.py
# Or run Rust unit tests and all nine comparison suites: make test-rust
```

The lexical test finds every `.st` file under `src`, `smalltalk-rs/src`, `scripts`, `examples`, and `tests/fixtures`, scans
it independently with Rust and Pharo, and compares every token boundary after
converting Pharo character positions to UTF-8 offsets. It also checks CLI failure
reporting. Rust unit tests independently check token kinds and edge cases.
That suite checks lexical agreement. The parser suite independently uses
Pharo's parser and chunk importer to compare canonical trees for all current
project-owned `.st` files, plus 63 focused valid/invalid cases.
Comparisons include method signatures, receiver/argument structure, cascade
receivers, nested scope declarations, decoded literal values, and file-in
class-side/category metadata. Fourteen parser unit tests also check explicit
expected trees, malformed input, byte offsets, and excessive nesting. These are
syntax checks; they do not establish execution compatibility.

The execution suite loads the shared service definitions and original test
objects in independent Rust and Pharo runtimes. It compares 137 results and 29
failures, covering local counter and inventory state/validation, dictionary copies,
equal-key lookup, nil values, custom equality, sorting, reservation deduplication,
out-of-stock retries, defensive copies, inheritance, class-side lookup,
closures, nonlocal returns, `ensure:`, literal identity, mutable array iteration,
and dynamic dispatch. Typed handler cases also compare explicit exception names,
messages, handler/cleanup traces, and the original service status branches.
Unhandled failures are compared as failures, not as equivalent exception
classes/messages. Fourteen Rust runtime tests also verify cleanup after
errors, runtime reuse after limits, independent instances/scopes, and cyclic-result
rejection. Seven additional collection/inventory Rust tests check explicit expected
results, including stock and receipt preservation after rejected calls. Ten
exception tests check handler selection, state cleanup and explicit expected
service outcomes. All three local examples run in a CLI check with an empty environment and no executable search
path to check independence from Pharo tooling. The embedded core participates in
the lexical/parser comparisons (22 files, 8,729 spans and 295 declarations total).
The execution oracle uses Pharo's own core methods; it does not install the new
embedded core into Pharo, so result comparison remains independent.

Ten JSON Rust tests check syntax/Unicode, numeric boundaries, encoding, malformed
input, depth/node/byte limits, real mutable dictionaries, shared containers,
catchable errors, bounded intermediate copies and original inventory validation.
The separate wire suite compares 32 parsed documents, 13 encoded programs and
11 failures with Pharo, including configurations, journal-shaped records and
Unicode. Comparisons use decoded JSON meaning, not key order or byte spelling;
unit tests separately enforce stricter syntax and implementation limits. Its
JSON inventory example also runs with an empty environment and unusable PATH.
Fourteen HTTP Rust tests use local std-only TCP fixtures to check request bytes,
framing, limits, deadlines under slow progress, explicit options, error statuses,
UTF-8 failures and the unchanged proxy. Eight live interoperability tests exercise
counter/facade and order/inventory workflows, original facade/order methods on
Rust, downstream failures, duplicate IDs and unavailable peers. Five read/error
cases also compare an independent Pharo client. Every Rust client process runs
with an empty environment and unusable PATH. Both existing Pharo demos pass too;
neither demo is claimed as a Rust server acceptance test.
Eight request/core Rust tests check URI boundaries, request/response relationships,
original routing and JSON responses, export checks, status mapping, filter/search
semantics and pending-order defensive copies. The separate dispatcher suite
compares 97 scenarios with explicit expectations and independent Pharo objects;
it replaces only the mailbox handoff and opens no listener.
Nineteen process tests and twenty-six differential process/mailbox scenarios are
described above. Ten HTTP server tests, eight file/core tests, six configuration/path tests,
four native supervision tests and added GET/environment coverage bring the total
to 130 runtime tests, plus a CLI help/usage test (131 total). The separate Rust server target runs 62 shared wire tests plus optional mixed correlation.
`tests/rust_files.py` compares six file/collection results, four failures and
final file bytes with independent Pharo; mixed persistence tests replay each
backend's journals and check mutual exclusion in both directions.
Pharo remains comparison tooling/peer only for Rust execution.

The oracle calls the existing Pharo
[`OCScanner scanTokens:` API](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/AST-Core/OCScanner.class.st); no scanner
implementation was copied or ported. Its existing project provenance is in
[UPSTREAM.md](../UPSTREAM.md). Tests use only Python's standard library and the
already-installed comparison VM. The new Rust implementation uses this repository's
[MIT license](../LICENSE).

The parser comparison calls the existing public
[`OCParser`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/AST-Core/OCParser.class.st)
and [`CodeImporter`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/CodeImport/CodeImporter.class.st)
APIs without evaluating or installing the compared programs. Those APIs are only
used by the test oracle; the Rust parser is original code with no Pharo dependency.

The execution oracle uses the existing Pharo
[`OpalCompiler`](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/OpalCompiler-Core/OpalCompiler.class.st)
API to evaluate only project-authored trusted test snippets. No third-party
interpreter implementation or core-library implementation was copied or ported.

The public [Pharo exception guide](https://github.com/pharo-open-documentation/pharo-wiki/blob/master/General/Exceptions.md)
is a behavioral reference for signaling and handling. The runtime uses an original
dynamic handler stack and explicit control-flow results; no exception implementation
was copied. Differential tests establish the documented subset and cleanup order.

See [ROADMAP.md](ROADMAP.md) for review order, compatibility status, and completion criteria.
