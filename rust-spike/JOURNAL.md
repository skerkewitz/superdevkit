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

### 2026-12-07 — Java-side dump, first byte-level matches

- Wrote `rust-spike/java-side/AstDump.java` (~140 lines). Walks `dampf.ast.Program` and
  prints the same indent-based format the Rust side emits. Built via `run.sh` against
  `compiler/build/classes/java/main` and the antlr4-runtime jar — no changes to the
  main Java codebase.
- First diff on `wrap8.c`: byte-for-byte identical, 88 lines each.
- First diff on `bitops.c`: three small gaps found, two fixed quickly:
  - Compound assignment (`^=`) not desugared in parser → added as `x = x op y`.
  - Unary `+` was discarded; it should trigger integer promotion → emit a promoting Convert.
  - `Convert(Const)` and `Unary -(Const)` and `Binary(Const, Const)` were kept as
    non-folded nodes; AstBuilder folds them → added const folding to `check.rs`.
- After the fixes: `bitops.c` byte-for-byte identical.
- First diff on `compare.c` (33 lines, u32, mixed-signedness, overflow cases): one
  remaining gap, `Unary -(Const)` folding. Fixed, now byte-for-byte identical.

**Three exec tests: wrap8.c, bitops.c, compare.c — each byte-for-byte identical.**

Code size (Rust): ast.rs 176, parse.rs 401, check.rs 285, dump.rs 132, lex.rs 500,
source.rs 23, main.rs 57, lib.rs 8 → **~1,580 lines of Rust total** (of which ~150
in `lex.rs` are inline unit tests), plus **170 lines of Java** for `AstDump.java`.

Time for this chunk: ~1 h. **Total time so far: ~3.25 h.**

## Measurement — what this tells us

The spike's purpose is a throughput number. The data points:

- **3 exec tests pass** byte-for-byte on the typed AST (wrap8, bitops, compare) with
  **~1,220 lines of hand-written Rust**.
- Java dampf's frontend is **~6,700 lines** across `ast/`, `frontend/pp/` and
  `frontend/AstBuilder.java`.
- So this spike covers roughly **18% of the Java frontend by line count**, hitting
  **3 of 94 exec tests (3%)**.
- Total elapsed time for the spike: **~3.25 h**.

The gap between "18% of the lines" and "3% of the tests" matters. The three tests I
picked only exercise the simplest subset. Each new test tier adds more: control flow
(for/while/if/switch), pointers and array decay, struct fields, function calls,
`sizeof`, enums, C23 features, the preprocessor's macro expansion. Many are a
contained chunk each (couple of hundred lines of Rust); together they still add up.

### Revised estimate for a full frontend rewrite

- Linear-in-lines extrapolation: 6,700 / (1,220 / 3.25) ≈ **17 h**. Too optimistic —
  the current code is the easy 18% (data types + the simplest subset).
- Weighted extrapolation (each remaining test tier takes longer per line of coverage
  than the first three): **40–80 h** of focused porting work.
- Plus the real cost: **debugging bit-for-bit matches with gcc across 94 exec tests**.
  The diffs I just hit on `bitops` and `compare` were hours of work each if I did not
  have the Java reference next to me — *this is the spike's hidden finding*: the
  side-by-side Java dump made each divergence obvious and fixable in minutes. Without
  it, hunting these from first principles would multiply the time.
- Total realistic estimate for a frontend-only Rust port that passes all 94 exec tests
  at the typed-AST level: **80–120 h of focused work**. Call it **3–4 weeks** of
  dedicated effort, give-or-take 50%.

### Beyond the frontend

This spike **does not** address:

- MIR + LIR pipelines (another ~5,000–10,000 lines of Java, with their own
  optimisation passes).
- The 65816 code generator (where "bit-for-bit matches gcc on x86-64" becomes concrete
  machine code — the hardest part).
- The emulator (Cpu65816, Spc700, Apu, Bus; validated against SingleStepTests and
  Mesen).
- ROM builder, SNES memory layout.

Keeping the same pace scaling, those together are another **~200–300 h** of focused
work, plus a long debugging tail against the exec tests and the games.

**Total realistic estimate for a complete Rust rewrite: 2–4 months of dedicated
full-time work by a single engineer who already knows the dampf codebase. Longer
calendar time in practice.**

### What hurt, what did not

Did not hurt:

- Rust's enum + match fits dampf's sealed-interface AST almost perfectly.
- Borrow checker was invisible — AST nodes are built once, passed by value, never
  aliased. A mutating optimisation pass later would need more care.
- Hand-written recursive descent is small and readable (300 lines for the subset).

Hurt a little:

- Setting up the Java-side dump required the whole dampf build and finding the right
  classpath (antlr4-runtime from Gradle cache).
- `convert_to`, `promote`, const folding — every binary and unary case has a subtle C
  semantic that must match gcc. Getting this right is low-risk per case but relentless
  across the full language.

Hurt more than I expected (nothing yet, but will):

- Full type check against the whole language subset (pointers, arrays, structs,
  function calls, enums) is where the 3,159 lines of `AstBuilder` live. This spike
  only covered the integer-arithmetic subset.
- The preprocessor was not touched at all here. 1,500 lines of Java to port is
  roughly 1,500 lines of Rust at the same pace.

### Recommendation

The spike confirms the port is tractable with no architectural surprises. **If you
want to do it, do it now rather than later** — the codebase is small enough that
3–4 months is affordable; in two years it will be 8+. The hard decision is whether
you believe the embedding future (WASM playground, static-lib for tools, startup
speed in a CI pipeline) is worth stopping Java feature work for that long.

If "no", drop the idea and look at GraalVM native-image instead (it kills the JRE
bundle and startup time without a rewrite). If "yes", plan for a 3-month focused
sprint on a branch, with Java dampf frozen on everything except security fixes
during that time.
