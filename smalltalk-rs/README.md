# smalltalk-rs

An original Smalltalk implementation written from scratch in Rust for ServiceTalk.
Only Rust's standard libraries are allowed: no third-party crates, interpreter
projects, parser generators, HTTP frameworks, or JSON packages. The existing
Smalltalk service programs remain the application; Rust will implement the
language, object model, and runtime facilities they need.

**Current stage: tokenizer only. It cannot execute ServiceTalk yet.** The existing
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
identifiers, syntax validation, escape decoding, parsing, and execution are not
implemented. The lexer deliberately rejects unsupported number forms rather
than silently treating them as supported integers.

## Compatibility oracle

With the existing pinned Pharo runtime installed (`./scripts/setup`), run:

```sh
python3 tests/rust_lex.py
# Or run both Rust unit tests and the oracle: make test-rust
```

The test finds every `.st` file under `src`, `scripts`, and `tests/fixtures`, scans
it independently with Rust and Pharo, and compares every token boundary after
converting Pharo character positions to UTF-8 offsets. It also checks CLI failure
reporting. Rust unit tests independently check token kinds and edge cases.
This checks lexical agreement, not literal values, grammar, message dispatch,
runtime compatibility, or the whole Pharo language.

The oracle calls the existing Pharo
[`OCScanner scanTokens:` API](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/AST-Core/OCScanner.class.st); no scanner
implementation was copied or ported. Its existing project provenance is in
[UPSTREAM.md](../UPSTREAM.md). Tests use only Python's standard library and the
already-installed comparison VM. The new Rust implementation uses this repository's
[MIT license](../LICENSE).

See [ROADMAP.md](ROADMAP.md) for review order, compatibility status, and completion criteria.
