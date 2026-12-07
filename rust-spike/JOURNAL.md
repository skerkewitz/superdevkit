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
