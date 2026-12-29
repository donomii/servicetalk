# smalltalk-rs

An original Smalltalk implementation written from scratch in Rust for ServiceTalk.
Only Rust's standard libraries are allowed: no third-party crates, interpreter
projects, parser generators, HTTP frameworks, or JSON packages. The existing
Smalltalk service programs remain the application; Rust will implement the
language, object model, and runtime facilities they need.

**Current stage: tokenizer, parser, and an execution foundation.** It runs the
original `STCounter` Smalltalk methods locally. HTTP services, inventory/orders,
and persistence are not executable on Rust yet. The existing Pharo commands
remain the runnable cluster implementation during migration. Pharo is a
development comparison oracle, not linked to or invoked by the Rust binary.
Its vendored history and notices remain intact.

## Build and check

Install a Rust toolchain using the [official Rust instructions](https://rust-lang.org/tools/install/).
This increment was tested with Rust/Cargo 1.101.0 on Linux x86_64. After toolchain
installation, the Rust build and tests run offline and download no dependencies:

```sh
cargo test --offline --locked --manifest-path smalltalk-rs/Cargo.toml
cargo build --offline --locked --manifest-path smalltalk-rs/Cargo.toml
./smalltalk-rs/target/debug/smalltalk-rs lex src/ServiceTalk.st
./smalltalk-rs/target/debug/smalltalk-rs parse-file src/ServiceTalk.st
./smalltalk-rs/target/debug/smalltalk-rs parse scripts/client.st
```

`lex FILE` prints one tab-separated row per token: zero-based UTF-8 byte start,
exclusive byte end, and token kind. Comments and whitespace are skipped. Invalid
input produces a located error and a nonzero exit without a partial token stream.
The library exposes borrowed token text and source spans for the parser.

The current subset includes ASCII identifiers, keyword and binary selectors,
assignment, decimal integers (including negative values), quoted strings and
symbols, characters, literal/byte-array openings, block/dynamic-array punctuation,
returns, cascades, and file-in separators. Strings support doubled single quotes
and Unicode content. Integer text is not restricted to machine integer size;
execution currently accepts only checked signed 64-bit integers. Floats,
radix/exponent numbers, and Unicode identifiers are not implemented. The lexer rejects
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
`run FILE...` installs/evaluates each traditional file-in in order in one runtime.
`eval FILE` evaluates one script without file-in chunk decoding. The final result
must be a literal value (including nested arrays); classes, ordinary instances,
blocks, and cyclic results cannot yet be encoded. These inspection values are
not the ServiceTalk HTTP/JSON envelope. Errors exit nonzero without partial output.

The original execution layer compiles syntax trees to internal node/code indices
and interprets actual Smalltalk messages. It supports declared instance fields,
instance/class-side methods, inherited lookup, lexical `super`, `self`, dynamic
`perform:withArguments:`, and `doesNotUnderstand:` message objects. Ordinary methods
implicitly return their receiver; explicit returns carry a home activation.
Closures capture shared lexical cells and their receiver, keep block-local scopes
separate, and can escape. A nonlocal return unwinds to its active defining home;
returning after that home exits fails with `BlockCannotReturn`. `ensure:` cleanup
runs on normal completion, nonlocal return, and interpreter error.

The initial native core operations cover checked integer arithmetic/comparison,
booleans and lazy conditionals, nil conditionals, block invocation/loops, strings
and symbols, array/byte-array allocation and indexing, array iteration/collection,
copying, identity, and equality. Equal literals within one compiled unit share
constant objects; literal arrays/byte arrays are read-only and copies are writable.
Dynamic arrays allocate each time. Cascades evaluate their receiver once.

This is still a partial runtime:

- Integers are checked signed 64-bit values. Overflow and larger parsed literals
  fail explicitly; arbitrary-precision integers, fractions, and numeric class/identity
  parity outside the normal small-integer range remain to be implemented.
- The core class hierarchy is a bootstrap subset. Full metaclasses, class variables,
  class redefinition, dictionaries, full collections, mutable string operations,
  and Smalltalk `on:do:`/exception objects are pending. Unsupported sends fail.
- Bindings resolve when used; there is no complete Pharo semantic-analysis pass.
  Locals start at nil, arguments are read-only, and undeclared writes fail.
- The arena retains objects, frames, and compiled code until the runtime is dropped;
  garbage collection is pending. File-in installation is incremental, not atomic.
- Each external evaluation/send defaults to 100,000 execution steps, with 256 nested
  expression activations. Indexed allocations are capped at 1,000,000 elements.
  These development limits report errors; they are not a hardened resource sandbox.

The embedding API is `runtime::Runtime::{eval, load_file, send_message, value_json}`.
Values and arena handles must be used only with the runtime that produced them.
No code path calls another interpreter or embeds hardcoded counter/shop behavior.

## Compatibility oracle

With the existing pinned Pharo runtime installed (`./scripts/setup`), run:

```sh
python3 tests/rust_lex.py
python3 tests/rust_parse.py
python3 tests/rust_exec.py
# Or run Rust unit tests and all three comparison suites: make test-rust
```

The lexical test finds every `.st` file under `src`, `scripts`, `examples`, and `tests/fixtures`, scans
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

The execution suite loads the unchanged service definitions and original test
objects in independent Rust and Pharo runtimes. It compares 72 results and 15
failures, covering local counter state/validation, inheritance, class-side lookup,
closures, nonlocal returns, `ensure:`, literal identity, mutable array iteration,
and dynamic dispatch. Failures are compared as failures, not as equivalent
exception classes/messages. Fourteen Rust runtime tests also verify cleanup after
errors, runtime reuse after limits, independent instances/scopes, and cyclic-result
rejection. A CLI check runs with an empty environment and no executable search path
to check the Rust binary's independence from the Pharo comparison tooling.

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

See [ROADMAP.md](ROADMAP.md) for review order, compatibility status, and completion criteria.
