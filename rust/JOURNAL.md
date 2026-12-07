# Rust frontend journal

The honest log of what took how long and what hurt. Successor of `rust-spike/JOURNAL.md`;
starts where that one ended (3 tests passing, ~1,580 lines of Rust, byte-for-byte).

## Baseline (inherited from the spike)

- Java dampf frontend to port: ~6,700 lines.
  - `ast/*.java`: ~1,000 lines (data classes, straight port).
  - `frontend/pp/*.java`: 1,515 lines (preprocessor).
  - `frontend/AstBuilder.java`: 3,159 lines (ANTLR visitor + type check + const fold).
  - `frontend/Parser.java`: 72 lines (ANTLR wrapper; replaced by hand-written parser).
  - `parser/*.java`: small (ANTLR support classes).
- Grammar: 1,666 lines of ANTLR `.g4` (vendored from grammars-v4). In Rust it becomes a
  hand-written recursive-descent parser.
- 92 `.c` files under `compiler/src/test/resources/exec/` are the correctness target
  (the spike brief says 94; `ls -1 *.c | wc -l` shows 92, plus one `.bin` data file and
  an `asm/` subdir).
- Spike budget was 80–120 h focused work for the frontend-only port to byte-for-byte on
  all 94 tests. Call it 3–4 weeks dedicated.

## Log

### 2026-12-07 — crate at rust/, Gradle wiring, baseline 3 tests pass

- Moved the spike's proven code into a proper crate at `rust/`. Same six source files
  (`lex.rs`, `parse.rs`, `check.rs`, `dump.rs`, `ast.rs`, `source.rs`) plus `main.rs`
  and `lib.rs`. Changed nothing semantic.
- Copied the spike's Java dump helper to `rust/java-side/AstDump.java`; fixed `run.sh`
  so it resolves paths before `cd` (the spike's version broke when called from the
  repo root).
- Verified byte-for-byte against the Java frontend on the three tests the spike
  passed: `wrap8.c`, `bitops.c`, `compare.c`.
- 7 Rust unit tests still green.
- Wrote the `rustFrontendDiff` Gradle task in the root `build.gradle.kts`: compiles
  Rust (release) and the Java helper, runs both on every `.c`, diffs, prints a summary.
  Wired into `check` via `subprojects`. Uses `rust/known-passing.txt` as the gate:
  listed tests must match, others are informational. This lets coverage grow without
  breaking CI.
- First `./gradlew rustFrontendDiff` run: 3 of 92 pass, 3 of 3 known-passing green.

### 2026-12-07 — storage/qualifier keywords: +2 tests

- Parser: accept `static`, `extern`, `const` before a type in a top-level declaration
  (and `const` after the type). None of them appear in the AST dump — storage class
  and `readOnly` are not printed — so this is pure syntax acceptance.
- New known-passing: `c23_binary_literals` (uses `static const uint8_t MASK_HI =
  0b11110000;`) and `c23_digit_separators` (same pattern plus digit separators in
  integer literals). Both pass byte-for-byte on first try.
- 5 of 92 now. Remaining failures by the first error the Rust parser raises:
  35 "expected ;, got LBracket" (global array declarations),
  25 "expected a type specifier" (struct/enum/typedef/attribute lines),
  the rest a mix of string literals, line continuations, C23 attributes
  (`typeof`, `[[nodiscard]]`, `[[fallthrough]]`), and compound initialisers.

### Stopping point for this session

Each remaining class of test needs a chain of new features in the Rust frontend:
globals with arrays and brace-initialisers; function definitions with parameters;
local variable declarations; control flow (if/while/for/do/switch); function calls
(the Java side emits `UNSUPPORTED Expr: Call` for every call, which is useful — but
to keep type check correct around a call the Rust side still needs the function's
return type). Each is a self-contained commit, together many days of work. The
spike's 80–120 h estimate still stands.

Session end: 5 of 92 tests byte-for-byte, the `rustFrontendDiff` harness wired into
`check`, PR #175 open for review. Next worker (me or another) picks up from
"stopping point" above, commits each feature as its own step, moves tests into
`known-passing.txt` as they match.

Observations:

- The port's hard parts are untouched: the preprocessor (1,515 lines of Java) and
  `AstBuilder` beyond the integer-arithmetic subset (3,000+ lines of Java).
- The Java helper needs the compiler module compiled and its resources processed
  (because `SystemHeaders` looks for `/dampf/include/stdint.h` on the classpath).
  The Gradle task wires both.

## What remains

Rough map of what each new test will require.

| Area                            | Tests touched (sample)                 | Rough cost |
|---------------------------------|----------------------------------------|------------|
| Preprocessor: real `#include`   | all 94                                 | 15–20 h    |
| Function calls, prototypes      | calls.c, context_copies.c, many others | 4–6 h      |
| Local variables, locals frame   | locals.c, most control-flow tests      | 3–4 h      |
| if / while / for / do / switch  | control.c, byte_loops.c, dead_loops.c  | 4–6 h      |
| Pointers (basic), array decay   | pointers.c, pointer_offsets.c, ...     | 8–12 h     |
| Arrays, indexed access          | tables.c, local arrays, ...            | 4–6 h      |
| Structs, member access          | regress_*, typedef_struct_tag.c        | 6–8 h      |
| Enums (with/without underlying) | enums.c, enum_objects.c                | 3–4 h      |
| `sizeof`                        | sizeof_types.c                         | 1–2 h      |
| C23 subset (bool, literals,     | c23_*.c (a dozen files)                | 6–8 h      |
|   nullptr, nodiscard, typeof,   |                                        |            |
|   generic, static_assert, ...)  |                                        |            |
| strings.h / string literals     | strings.c, string_h.c                  | 2–3 h      |
| `const`, ROM placement, inits   | const_elements.c, constexpr_objects.c  | 2–3 h      |
| Fixed-point helpers             | fixed_point.c                          | 1–2 h      |
| Inline asm, interrupts          | asm/, interrupts.c                     | 3–4 h      |

Sum: 60–90 h focused; matches the spike's 80–120 h estimate with debugging slack.

## Running the diff harness

    ./gradlew rustFrontendDiff             # all 94 .c files
    ./gradlew rustFrontendDiff -Ptest=wrap8.c    # single test (if pattern wired)

Behind the scenes:

    ./rust/target/release/dampf-rs ast-dump FILE     # Rust dump
    ./rust/java-side/run.sh FILE                     # Java dump
    diff -u <java> <rust>                            # must match byte-for-byte
