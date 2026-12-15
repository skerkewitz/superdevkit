# dampfr-frontend

A Rust port of dampf's frontend: preprocess a C file, parse it, type-check it, print the
typed AST in a dump format that matches what `compiler/dampfr/frontend/java-side/AstDump.java` emits from Java
dampf. A byte-level `diff` of the two outputs is the correctness test (see the Gradle task
`dampfrFrontendDiff`).

Not a product on its own. The port's goal is bit-for-bit parity with Java dampf on every
`.c` file under `compiler/dampf/src/test/resources/exec/`.

## Build

    cargo build --release

The binary lands at `target/release/dampfr-frontend`.

## Use

    dampfr-frontend preprocess <file.c>    # print the preprocessed text, as dampf's preprocessor writes it
    dampfr-frontend ast-dump <file.c>      # print typed AST in diff-ready format
    dampfr-frontend tokens  <file.c>       # debug: print token stream

Each takes `-I dir` and `-D name[=value]` like dampf, and `--headers-dir dir`: the folder that line
markers and messages name for dampf's own headers, which are built into the binary (`<dampf>`
without it). A test that includes the kit's headers needs `-I lib/include`.

## Layout

- `src/ast.rs` — typed AST, mirrors `dampf.ast.*`.
- `src/pp/` — dampf's preprocessor, a port of `dampf.frontend.pp`. `pp::preprocess` is the one
  function a driver calls: source file, include folders and definitions in, text or error out.
- `src/lex.rs` — hand-written C lexer; reads the preprocessed text and its line markers.
  `lex/literal.rs`: constants and strings.
- `src/parse.rs` — hand-written recursive-descent parser: declarations and statements. It types, checks,
  converts and folds as it reads, as dampf's `AstBuilder` does, so it finds dampf's errors in dampf's
  order. `parse/expr.rs`: the expressions; `parse/value.rs`: the conversions and their errors and warnings.
- `src/check.rs` — the types of operations, constant folding, and the check for recursion.
- `src/dump.rs` — AST dump in the format that matches `compiler/dampfr/frontend/java-side/AstDump.java`.
- `src/source.rs` — source positions.
- `src/paths.rs` — paths as Java's `Path` writes them, by `UnixPath`'s rules or `WindowsPath`'s
  (ADR-6HBAH9FZ): messages, markers, `__FILE__` and the debug file name files as dampf does on either system.
- `src/main.rs` — CLI entry point.
- `java-side/AstDump.java` — standalone Java helper that invokes dampf's own frontend and
  prints the same dump. Not part of `dampf.Main`; invoked only by the diff harness.
- `fixtures/preprocess/` — the cases of the Gradle task `dampfrPreprocessDiff`, which compares the
  preprocessor's text and errors with Java's, also on the tests, the examples and random macros.

## Journal

See [JOURNAL.md](JOURNAL.md); newer notes are in `journal/`, one file per branch.
