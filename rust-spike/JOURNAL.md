# Spike journal

The honest log of what took how long, what was easy, what hurt. The point is the numbers,
not the code.

Format: one entry per working chunk. Each entry says what was done, rough time, and
observations worth keeping.

## Baseline numbers

- Java dampf frontend to port: ~6,700 lines
  - `ast/*.java`: ~1,000 lines (data classes, straight port)
  - `frontend/pp/*.java`: 1,515 lines (preprocessor)
  - `frontend/AstBuilder.java`: 3,159 lines (ANTLR visitor + type check + const fold)
  - `frontend/Parser.java`: 72 lines (ANTLR wrapper; will be replaced by hand-written parser)
  - `parser/*.java`: small (ANTLR support classes)
- Grammar: 1,666 lines of ANTLR `.g4` (vendored from grammars-v4, unchanged). In Rust
  this becomes a hand-written recursive-descent parser.

Exec tests to pass as coverage milestones: 94 total, picking subset that avoids
structs, C23 features and inline asm first.

## Log

### 2026-12-07 — scaffolding + lexer

- Created worktree, installed Rust 1.100.1 via pacman (needed a full `pacman -Syu`).
- Picked `wrap8.c` as first target (27 lines, plain arithmetic, no control flow).
- Scaffolded crate: `Cargo.toml`, `src/`, README, this journal.
- Hand-wrote C lexer covering the spike subset: integer literals (dec/hex/bin/oct, with
  `u`/`l` suffixes and C23 digit separators), char literals with simple escapes,
  identifiers and keywords, 1- to 3-char punctuators and operators, `//` and `/* */`
  comments, column-1 `#` lines skipped (placeholder for the real preprocessor).
- Not yet: string literals, floating literals, universal character names.
- 5 unit tests green. `tokens ../compiler/src/test/resources/exec/wrap8.c` produces 115
  reasonable tokens.
- Time so far: ~1 h total (incl. ~15 min pacman -Syu detour).

Observations:

- Translating the Java sealed-record AST to Rust enums + structs will be nearly
  mechanical — the shape is identical.
- Hand-written lexer in Rust is less code than I expected (~300 lines) and reads cleanly.
- The thing that will dominate the port is not the lexer or parser but `AstBuilder.java`
  (3,159 lines of type check + implicit conversion insertion + const fold). That's the
  real measurement to make.

### 2026-12-07 — AST + parser + minimal type check

- `ast.rs` (~130 lines): Rust mirror of `dampf.ast.*`. Integer types, expressions,
  statements, variables, functions, programs. Sealed-interface-with-records in Java maps
  directly to `enum` + `struct` in Rust. Took < 20 min.
- `parse.rs` (~270 lines): hand-written recursive-descent parser for the wrap8 subset.
  Top-level var/func decls, void-only funcs, block/expr/return statements, the full C
  expression ladder from assignment down to primary (with explicit casts and
  postinc/dec). Precedence-climbing done once via a `left_assoc` helper.
- `check.rs` (~150 lines): minimal type check. C integer promotions to i32, usual
  arithmetic conversions, explicit-cast handling, truncation on assignment. Inserts
  `Convert` nodes wherever an implicit conversion happens. Does NOT yet: pointers,
  arrays, structs, calls, logical operators' short-circuit typing.
- `dump.rs` (~100 lines): indent-based AST dump. Deterministic, position-free, type-rich
  — designed for byte-level diffing against a matching Java dump.
- 7 unit tests green (lexer + truncation + arithmetic conversion).
- `cargo run -- ast-dump exec/wrap8.c` produces a dump covering every statement, with
  the expected Convert nodes around every binary op and every assignment.
- Time for this chunk: ~1.25 h. **Total time so far: ~2.25 h**.

Observations:

- The parser is small and boring — exactly what hand-written RD looks like. ANTLR's
  value here was the grammar file, not the generated code; translating a grammar to RD
  by hand is a straightforward chore.
- Type check is where it gets interesting. The spike's version is ~150 lines for a
  narrow subset; the Java `AstBuilder` is 3,159 lines. The gap is where the real time
  will be spent: pointer arithmetic with array decay, struct field access, const fold
  across every operator, implicit conversion of function arguments, enum constants,
  the subset diagnostics ("short/int/long/signed/unsigned not allowed in game code"),
  nodiscard, initialiser lists for arrays and structs. None of this is hard — it is
  just volume.
- Rust's borrow checker was not a problem for this shape: AST nodes are built once and
  never mutated, which is the easy case. Mutation on IR passes later would need more
  care.
- Rough extrapolation: if 150 lines of Rust covers maybe 5% of `AstBuilder`'s surface,
  the full port is ~3,000 lines of Rust. At the current pace (~1 h per 100 lines
  including thinking, not just typing), that is on the order of 30 h of focused work
  for AstBuilder alone. Plus the preprocessor (~1,500 lines Java → probably ~1,500
  lines Rust, ~15 h). Plus tests. Call it 60–80 h for a believable Rust frontend
  excluding full debugging against the 94 exec tests.
