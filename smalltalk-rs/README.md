# smalltalk-rs

An original Smalltalk implementation written from scratch in Rust for ServiceTalk.
Only Rust's standard libraries are allowed: no third-party crates, interpreter
projects, parser generators, HTTP frameworks, or JSON packages. The existing
Smalltalk service programs remain the application; Rust will implement the
language, object model, and runtime facilities they need.

**Current stage: tokenizer and parser. It cannot execute ServiceTalk yet.** The existing
Pharo commands remain the runnable implementation during migration. Pharo is a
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
The library exposes borrowed token text and source spans for the upcoming parser.

The current subset includes ASCII identifiers, keyword and binary selectors,
assignment, decimal integers (including negative values), quoted strings and
symbols, characters, literal/byte-array openings, block/dynamic-array punctuation,
returns, cascades, and file-in separators. Strings support doubled single quotes
and Unicode content. Integer text is not restricted to machine integer size;
numeric evaluation is not implemented. Floats, radix/exponent numbers, Unicode
identifiers, and execution are not implemented. The lexer deliberately rejects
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

The public `parser` module exposes owned syntax-tree types for the future
interpreter. Errors report UTF-8 byte offsets; file-in errors refer to the decoded
chunk, not a global file position. Recursive expression/literal nesting is capped
at 128 parser levels. This is a local development parser, not a hardened resource
boundary for arbitrary untrusted source.

Syntax and semantic checks are separate. Like Pharo's parser, it can represent
duplicate declarations, assignments to `self`, and statements following a return;
the future semantic checker/runtime must handle those appropriately. There is no
class loading, binding resolution, exception execution, or method dispatch yet.
Pragmas, stamped/other file-in section formats, and the broader Pharo grammar are
unsupported; the scope is the unchanged ServiceTalk source corpus.

## Compatibility oracle

With the existing pinned Pharo runtime installed (`./scripts/setup`), run:

```sh
python3 tests/rust_lex.py
python3 tests/rust_parse.py
# Or run Rust unit tests and both comparison suites: make test-rust
```

The test finds every `.st` file under `src`, `scripts`, and `tests/fixtures`, scans
it independently with Rust and Pharo, and compares every token boundary after
converting Pharo character positions to UTF-8 offsets. It also checks CLI failure
reporting. Rust unit tests independently check token kinds and edge cases.
That suite checks lexical agreement. The parser suite independently uses
Pharo's parser and chunk importer to compare canonical trees for all seven
project-owned `.st` files (70 declarations), plus 63 focused valid/invalid cases.
Comparisons include method signatures, receiver/argument structure, cascade
receivers, nested scope declarations, decoded literal values, and file-in
class-side/category metadata. Fourteen parser unit tests also check explicit
expected trees, malformed input, byte offsets, and excessive nesting. These are
syntax checks; they do not establish execution compatibility.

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

See [ROADMAP.md](ROADMAP.md) for review order, compatibility status, and completion criteria.
