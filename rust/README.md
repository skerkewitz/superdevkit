# dampf-rs

A Rust port of dampf's frontend: preprocess a C file, parse it, type-check it, print the
typed AST in a dump format that matches what `rust/java-side/AstDump.java` emits from Java
dampf. A byte-level `diff` of the two outputs is the correctness test (see the Gradle task
`rustFrontendDiff`).

Not a product on its own. The port's goal is bit-for-bit parity with Java dampf on every
`.c` file under `compiler/src/test/resources/exec/`.

## Build

    cargo build --release

The binary lands at `target/release/dampf-rs`.

## Use

    dampf-rs ast-dump <file.c>      # print typed AST in diff-ready format
    dampf-rs tokens  <file.c>       # debug: print token stream

## Layout

- `src/ast.rs` — typed AST, mirrors `dampf.ast.*`.
- `src/lex.rs` — hand-written C lexer.
- `src/parse.rs` — hand-written recursive-descent parser.
- `src/check.rs` — type check, integer promotions, implicit conversion insertion, const fold.
- `src/dump.rs` — AST dump in the format that matches `rust/java-side/AstDump.java`.
- `src/source.rs` — source positions.
- `src/main.rs` — CLI entry point.
- `java-side/AstDump.java` — standalone Java helper that invokes dampf's own frontend and
  prints the same dump. Not part of `dampf.Main`; invoked only by the diff harness.

## Journal

See [JOURNAL.md](JOURNAL.md).
