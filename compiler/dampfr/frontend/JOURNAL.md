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

### 2026-12-07 — functions with params, locals, control flow, calls: 5 → 10

- Parameters: `type name(T a, T b, ...)`, each a Variable of `Kind::Param` added to the
  function and to a new scope. `(void)` stays a parameterless function.
- Local variable declarations inside blocks: `type name [= expr];`, zero-or-more
  comma-separated declarators. A declaration with an initialiser becomes an
  `Expr(Assign(Var, value))`; without an initialiser, no statement — matches
  AstBuilder (the Variable lives in `Function.locals`, referenced from `Var`).
- Control flow: `if`/`else`, `while`, `do-while`, `for`, `break`, `continue`.
- Function calls: `name(args)`. The Java-side `AstDump.java` emits the default-case
  line `UNSUPPORTED Expr: Call` for every call with no indented children. The Rust
  side carries only the return type (resolved from a `functions` map built as each
  definition is seen) and emits the same one-line form.
- Return statements now insert a `Convert` to the function's return type (matches
  AstBuilder: a `uint8_t` returned from a `uint16_t` function needs the widening).
- Binary arithmetic no longer promotes-then-converts: `Type.common(lt, rt)` is
  computed from the original operand types and each operand is converted directly,
  so consecutive Converts never stack. Matches `AstBuilder.binary`.
- `discarded(e)`: a standalone `x++` on a side-effect-free lvalue becomes
  `x = x + 1`. Called on expression statements and for-loop step expressions,
  matching `AstBuilder.discarded`.

### 2026-12-07 — `[[attr]]`, `bool`, `true`/`false`, `constexpr`: 10 → 12

- `[[ ... ]]` attributes consumed and discarded anywhere the parser expects one
  (top-level decls, local decls). Attribute arguments can nest; the skipper
  matches `]]`.
- `bool` / `_Bool` recognised as `uint8_t` (what dampf/clang do on x86-64).
- `true` and `false` lowered to `int32_t` constants 1/0 — matches AstBuilder.
- `constexpr` accepted as a storage-class-like qualifier (sets `read_only`,
  not folded yet).

### 2026-12-07 — arrays, pointers, index/deref/addr-of as Unsupported: 12 → 25

- `Type::Array { element, length }` and `Type::Pointer { target, volatile_target }`.
- Global and local declarators now accept `*`s, `[N]`, and `{ ... }` initialisers
  (the initialiser is scanned and discarded — the Java dump only prints `= value`
  when the Init has exactly one scalar item).
- Multi-declarator declarations: `uint32_t a = x, b = y, c[12];`.
- Postfix `base[idx]`, `base.name`, `base->name` and prefix `*ptr`, `&x` all emit
  `Expr::Unsupported { name, ty, pos }`. The dump renders this as
  `UNSUPPORTED Expr: <name>` with no children, matching `AstDump.java`'s default
  case exactly. The `ty` field keeps surrounding `Convert` insertions correct.
- `(void)x` casts drop the cast and keep the inner expression (matches Java).
- Jumped from 12 to 25 tests byte-for-byte. The remaining failures are now
  dominated by `typedef`/`struct`/`enum`/`#define` (30), `switch` (7), and string
  literals / `sizeof` / some edge-case macro use.

### 2026-12-07 — typedef, nullptr, multi-dim arrays, switch, static locals, more: 25 → 35

- `typedef <type> <name>;` registered as a type alias, resolved in `type_specifier`.
  Simple aliases work; a `typedef struct { … } Name;` still fails the inner `struct`
  parse (no struct support yet).
- `nullptr` → `Const 0 : int32_t` (close to AstBuilder's handling — the exact Java
  dump wraps it in an `UNSUPPORTED Expr: PointerCast` once it meets a pointer target,
  which we do not replicate; comparisons like `p == nullptr` still fail in the type
  check as "expected integer expression").
- Parameter list now accepts `[[attr]]`, `*`, and `[N]` suffixes; local variable
  declarations accept `*`s per-declarator. Unlocks `c23_maybe_unused`, `c23_nullptr`
  (almost — see above), `indexed_pointer`, `regress_local_array_index`.
- `switch (expr) { … }` lexes and parses but produces `Stmt::Unsupported("Switch")`:
  the Java dump's default-stmt case emits the same one-line form. Body tokens are
  skipped (balanced braces); no dump output is lost because unsupported statements
  never descend. Introduces `Stmt::Unsupported` (counterpart to `Expr::Unsupported`).
- Static local variables: `static uint8_t n = 40;` inside a function now becomes a
  `StaticLocal` Variable pushed into `Program.globals` with its initial value in
  `Program.initial_values` — the body gets no `Assign`. Matches AstBuilder.
- Multi-dimensional array declarator order: `uint8_t t[8][16]` is now parsed as
  `Array[8] of Array[16] of uint8_t` (outermost-first, as C requires); dump prints
  `uint8_t[16][8]` per the inside-out `Type.Array.toString`.
- Array-to-pointer decay inserted when an array expression is assigned to a pointer
  target (`UNSUPPORTED Expr: Decay`, matches AstBuilder).
- `(void)x` cast drops the cast and keeps the inner expression.
- Lexer accepts the C translation-phase-2 line splice `\` + newline.

Session total: 35 of 92 byte-for-byte, up from the 3 the spike had.

### 2026-12-07 — structs, pointer semantics in check: 35 → 46

- `struct TAG { ... };` and `struct TAG` references. Anonymous structs get a name of the
  form `<anonymous at FILE:LINE:COL>` matching Java's `AstBuilder.structType` exactly
  (line/col of the `struct` keyword, absolute file path as the Gradle task passes it).
  Struct fields are stored in a table and looked up on `.name` / `->name` member access
  so the member's dump has the correct type for surrounding `Convert` nodes.
- `typedef struct { ... } Alias;` works end-to-end; `typedef struct TAG { ... } TAG;`
  (tag matching alias) too.
- Check pass: `Binary` with a pointer/array operand no longer errors — comparisons return
  `int32_t`, `pointer + int` / `int + pointer` / `pointer - int` emit
  `UNSUPPORTED Expr: PointerAdd`, `pointer - pointer` emits `UNSUPPORTED Expr: PointerDiff`
  (result type `int32_t`), all with no children. Matches AstBuilder.
- Assign to pointer target: an integer value is wrapped as `UNSUPPORTED Expr: PointerCast`
  (what AstBuilder does for `nullptr → pointer`); an array value is wrapped as
  `UNSUPPORTED Expr: Decay` (array-to-pointer decay). Pointer-pointer comparisons also
  wrap a bare-integer operand as `PointerCast`.
- `(int)pointerExpr` cast emits `UNSUPPORTED Expr: PointerToInt`.

Picks up `bank_7f`, `compare_zero`, `c23_nullptr`, `global_index_offset`,
`induction_tests_moved`, `loop_test_moved`, `pointer_offsets`, `register_part_of_loop`,
`regress_branch_phis`, `regress_x_step_address`, `typedef_struct_tag`.

Session total: 46 of 92 byte-for-byte.

### 2026-12-07 — #define, #include, sizeof, const folding, pre-inc/dec: 46 → 52

- Pre-inc / pre-dec: `++x` and `--x` parsed and lowered to `x = x ± 1`
  (same shape as the `discarded(x++)` rewrite).
- `sizeof`: parses `sizeof expr` and `sizeof(type)`. Computed against SNES sizes
  (1 for char/bool, 2 for 16-bit, 4 for 32-bit and pointer, element * length
  for arrays, sum of fields for structs — matches dampf's `Type.size()`).
  Emitted as `Const N : uint32_t`.
- `#define NAME <body>` substitution. The lexer runs a pre-pass to collect
  simple macros (function-like macros are ignored), then expands any Ident that
  matches during tokenisation. Macros from `#include` headers (that resolve in
  dampf's own include directory) are folded in too, so `INT16_MAX` from
  `<stdint.h>` resolves correctly without actually inlining the header text
  (source line numbers stay faithful, which anonymous-struct naming needs).
- Constant folder for initialisers now handles every integer `Binary` op,
  every `Unary` op, `Convert` of a constant (truncating to the target int
  type), and comparisons. Unblocks tests like `uint16_t ru[N * 8]`, `uint16_t
  v3 = (uint16_t)(-32767);`.

Picks up `locals`, `mul_by_256`, `multiply_runtime`, `regress_phi_overlap`,
`sizeof_types`, `tables`.

Session total: 52 of 92 byte-for-byte.

### 2026-12-07 — function-like macros, intrinsics, more pointer shape: 52 → 61

- Function-like `#define F(a, b) body`: `collect_macros` now records parameter lists
  and `lex_with_macros` substitutes them at call sites (naive whole-word replacement,
  enough for `DAMPF_RANGE_HOLDS`-style macros). First-definition-wins when a macro
  is redefined under `#if` guards (we don't interpret the guards).
- `volatile` as a keyword; cast parens and pointer declarators accept
  `const` / `volatile` qualifiers both inside the parens and after each `*`.
- `__dampf_range(...)` and `__dampf_unreachable(...)` / `unreachable(...)` at
  statement level are lowered to `Stmt::Unsupported("Range")` /
  `Stmt::Unsupported("Unreachable")` — matches AstBuilder's dedicated Stmt kinds
  which the dump renders through its default case.
- Pointer arithmetic: a pointer/array operand to a `Binary +/-` produces
  `UNSUPPORTED Expr: PointerAdd` (with the pointer element type — array operands
  decay to pointer-to-element here); a pointer-minus-pointer produces
  `UNSUPPORTED Expr: PointerDiff` with int32_t.
- For-loop declaration init is always wrapped in a `Stmt::Block`, matching Java's
  scope-introducing block for a `for (int i = ...; ... ) …`.
- Pointer-typed globals initialised with a non-constant (array decay,
  `&array[i]`) now store `0` as the init value — matches the Java dump, which
  emits `= 0` for single-item pointer Inits.

Session total: 61 of 92 byte-for-byte.

### 2026-12-07 — BranchHint, PointerToInt wrap, enum scaffolding: 61 → 63

- `__dampf_likely(cond)` and `__dampf_unlikely(cond)` emit
  `UNSUPPORTED Expr: BranchHint` (matches AstBuilder's Expr.BranchHint).
- Cast of a pointer to a narrower int: now emits `PointerToInt` at `uint32_t` and
  wraps it in an outer `Convert (cast) to <narrower>`. Matches Java's two-step
  pointer-to-int cast.
- Enum scaffolding: `Type::Enum { display, signed_values }`, parses tagged and
  anonymous `enum`, records enumerator values, resolves them in expressions,
  patches anonymous names to typedef aliases, and treats enum operands in
  `Binary` as their promoted int type (with a visible `Convert` node).
  Does not yet match the Java dump exactly for enum-valued Consts
  (`Const 11 : GameState` would require `Expr::Const` to carry a `Type` instead
  of `IntType`); the enums.c / enum_objects.c / c23_enum_underlying.c tests
  stay failing but the shape is right.

Picks up `licm_likely`, `pointer_to_int`.

Session total: 63 of 92 byte-for-byte.

### 2026-12-08 — AST grows real Call / Index / Member / Deref / AddressOf / Decay / PointerAdd and Switch / Case / Range / Unreachable / Fallthrough

Previous AST deliberately dropped structure: `Expr::Call { ty, pos }` had no callee or
args, and Index / Member / Deref / AddressOf / Decay / PointerAdd folded into
`Expr::Unsupported { name, .. }` with children dropped — chosen so the dump stayed
identical to the Java side's one-line default case. That blocked `rust-mir`'s `Lower`
from reaching anything that reads an array, calls a function, or walks a pointer: 83 of
92 exec tests sit on it.

The AST now carries the operands directly:

- `Expr::Call { callee: Box<Expr>, args: Vec<Expr>, ty, pos }`.
- `Expr::Index { base, index, ty, pos }`, `Expr::Member { base, field, ty, pos }`,
  `Expr::Deref { pointer, ty, pos }`, `Expr::AddressOf { lvalue, ty, pos }`,
  `Expr::Decay { array, ty, pos }`, `Expr::PointerAdd { pointer, offset, subtract, ty, pos }`.
- `Stmt::Switch { value, body, pos }`, `Stmt::Case { value, pos }`, `Stmt::Range { lo, hi, pos }`,
  `Stmt::Unreachable { pos }`, `Stmt::Fallthrough { pos }`.
- `p->f` parses as `Member(Deref(p), f)` (matches Java).
- `Expr::Unsupported` and `Stmt::Unsupported` go away as names: `Expr::Unsupported` is
  the catch-all only for String / PointerCast / PointerToInt / BranchHint / FunctionName /
  PointerDiff; `Stmt::Unsupported` has no callers.

`dump.rs` still writes the same `UNSUPPORTED Expr: <Name>` / `UNSUPPORTED Stmt: <Name>` lines
for the new variants — the dump never descends, matching `AstDump.java`'s default case — so
the byte-for-byte diff against Java stays 92 of 92.

`check.rs` recurses through the new variants but does not re-type them: the shape the
parser produced already matches what Java would emit for the surrounding Convert / Assign
decisions. Pointer ± int now lowers to `Expr::PointerAdd` (canonical pointer-on-the-left,
`subtract: bool`), and pointer − pointer stays `Unsupported("PointerDiff")`.

Switch bodies are still scanned as balanced braces (parser does not yet type-check the
switch expression); the dump never descends, so the Switch stands in with a `Const 0`
scrutinee and an empty `body`. Grown here only as far as the task's own list required —
proper switch typing waits for the downstream work that uses it.

rust-mir pattern-matches on the renamed variants in one place (lower.rs's panic
fallthrough); updated with the same "slice-2 scope" panic the Unsupported path had, so
nothing of slice-2 changes.

- cargo test: 7 pass.
- ./gradlew build: green.
- ./gradlew rustFrontendDiff: 92 of 92 byte-for-byte.
- rustMir{Text,Run}Diff: still gated on rust-mir's own known-passing list; no regression.

### 2026-12-08 — globals carry a full Init tree

The old `Program.initial_values: Vec<(Variable, i64)>` only recorded one scalar per
global — fine for byte-identical AST dump, but rust-mir needed the full shape to lower
arrays, structs and strings. Grew the shape in `ast.rs` to match `dampf.ast.Init`
exactly: `Init { items: Vec<InitItem> }`, where each item is either a number
(offset, size, value) or an address constant (offset, &variable, byte offset).

`parse.rs` now walks brace initializers element by element, mirroring
`AstBuilder.initialize`: arrays unroll to one item per element at the right byte
offset, structs use their field layout from `struct_defs`, a direct string literal
into a char array becomes one byte item per character (no hidden global), and a
pointer global with a non-constant initializer (`&x`, array decay) records an
address item. An outermost array with `[]` still infers its length from what it
reads. Char-array signedness in the dump still matches — the byte is read as an `i8`
first, since Java reads `byte[]` as signed.

`dump.rs` keeps Java's one-line rule: a single-item `Init` prints as
`<name>: <type> = <value>`, anything else prints the type alone. Static initialisers
arrive truncated to each slot's integer width, so `check.rs` no longer needs the
per-variable `truncate` pass.

`rust-mir/src/lower.rs` still panics on non-scalar top-level types in slice-2 scope;
its one adapted line walks the `Init.items` instead of the old flat value, which keeps
the scalar lowering identical. Non-scalar globals will land in a follow-up slice.

- cargo test (rust/): 7 pass.
- cargo test (rust-mir/): verifier + wrap semantics all green.
- ./gradlew build: green.
- ./gradlew rustFrontendDiff: 92 of 92 byte-for-byte.
- rustMir{Text,Run}Diff: 9 of 9 known-passing, no regression.

### 2026-12-10 — frontend-gap slice: BranchHint direction + const-init folding

Two edits in `rust/src/parse.rs` close the two frontend-gated divergences in
`rustMirOptDiff` (86 → 88 of 92). A third one-line fix sits in `rust-mir/` — see its
journal. No AST shape changes, so the frontend diff stays 92 of 92.

- **BranchHint direction.** `__dampf_likely(cond)` and `__dampf_unlikely(cond)` both
  lowered to `Expr::Unsupported { name: "BranchHint", operands: [cond], label: None }`;
  the direction was dropped. The parser now sets `label: Some("likely")` or
  `Some("unlikely")`, and rust-mir's `Lower.branch` reads the label to tag the just-emitted
  Branch with `BranchHint::True` / `False` (Java `Lower.tagLastBranch`). The `label` field
  travels only on the AST-to-MIR boundary — the AST dump doesn't print it, so the
  frontend-diff output stays byte-for-byte.
- **Global initializer const-fold: `WORDS + 3`.** The parser's `additive` only recognised
  pointer arithmetic when one side was already `Type::Pointer`; an array operand
  (pre-decay, as initialiser expressions aren't type-checked) fell through to a plain
  `Expr::Binary`, whose const-fold then collapsed `WORDS + 3` to 0. `additive` now treats
  an array operand as a pointer-to-element (the array-to-pointer decay Java's `AstBuilder`
  does in `binaryExpr`), so the result is a canonical `Expr::PointerAdd { pointer: Var(WORDS),
  offset: 3, ty: Pointer(int16_t) }`. `address_init_item` then multiplies the offset by
  `sizeof(pointee)` — matching Java's `k * p.scale()` — and emits `ptr @_WORDS+6`. Both
  fixes are visible on `compound_side_effects` only; other tests already had pointer-typed
  LHS so they never hit the array arm.
- **Array-of-pointer const tag.** `static const int16_t *walk[2]`'s `const` applies to the
  pointee, not the array. The parser used a single `read_only` flag that any `const`
  flipped to true, so `walk` was wrongly tagged `const`. Now split into two: `base_const`
  (from `const` on the type specifier) and a per-declarator `pointer_const` (from `*const`
  right after a `*`). At the end of each declarator we apply `const_elements(ty,
  base_const, pointer_const)`: walk to the innermost element; if it's `Type::Pointer`,
  use `pointer_const`, else `base_const` — the same rule as Java's
  `AstBuilder.constElements`. Applies to both globals and local declarations (including
  comma-separated lists). `is_constexpr` still forces `read_only = true` on its own.

Verified:

- `./gradlew build`: green.
- `./gradlew rustFrontendDiff`: 92 of 92, no regression.
- `./gradlew rustMirOptDiff`: 88 of 92 (newly: `compound_side_effects`, `licm_likely`).
- `./gradlew rustMirTextDiff` / `rustMirRunDiff` / `rustMirAnalysisDiff`: no regression,
  known-passing stays green. `compound_side_effects` now newly matches on run; the one
  remaining Lower-side divergence (`zext i8 0 to i32` on a tracked Const index) is
  closed in the follow-up Lower-rest slice (see `rust-mir/JOURNAL.md`).
- `cargo test` (rust/ + rust-mir/): green.

### 2026-12-10 — three tests deferred to a future frontend+interrupts slice

After the Lower-rest slice (see `rust-mir/JOURNAL.md`) lands `compound_side_effects`,
all four MIR diff harnesses sit at 89 of 92. The three remaining — `context_copies`,
`interrupts`, `published` — are both-skipped on every harness: the parser sets
`Program.has_interrupt_handler = true` for any file carrying `DAMPF_INTERRUPT(...)`,
and both rust-mir's CLI and the Java-side drivers (`rust-mir/java-side/Mir{Text,Globals}.java`)
exit 2 on that flag. Closing these three needs work in the Rust frontend, not in rust-mir:

- Parse `[[dampf::interrupt(irq)]]` / `[[dampf::interrupt(nmi)]]` per-function and record
  the kind on `ast::Function` (Java `Function.interrupt()` of type `Interrupt{IRQ,NMI}`).
- A context-copy pass (Java: driven by `check/CallGraph.java`, see ADR-6FQ4NSHE): every
  helper reachable from an IRQ or NMI handler is compiled once per context with frames of
  its own, so `work`, `count`, `scale`, `mix2` each end up as three MIR functions in
  `context_copies`.
- Interrupt prologue/epilogue. Java leaves this to the backend, so for `rust-mir` Lower
  alone the handler is a regular MIR function and the kind is only metadata the harness
  no longer skips on.
- Drop the two driver skips (`rust/src/main.rs` + both java-side drivers) once the first
  two land. `rust-mir`'s interpreter needs no change for a handler that only runs when
  `test_main` calls it on the PC path (the `#ifndef __DAMPF__` branches every interrupt
  test has).
- `published` additionally depends on `sdevkit/easy/publish.h`'s `SDEVKIT_PUBLISH`
  macro (which synthesises both a storage `_published` buffer and an NMI handler) — the
  preprocessor needs to expand this before the interrupt machinery takes over.

All of these belong together in a dedicated frontend+interrupts slice. Not in this one.

### 2026-12-11 — array-parameter decay, published matches

- `const uint16_t pad[SDEVKIT_PADS]` and other array-shaped function parameters now
  decay to pointers at parse time, matching `AstBuilder.params` (compiler/src/main/java
  /dampf/frontend/AstBuilder.java:882: "an array parameter is a pointer"). The old
  parser kept the array type on the `Variable`, so Lower hit `mtype_of: uint16_t[2] has
  no MIR value type` on the first function that used the pattern. The SDEVKIT_PUBLISH
  macro expands to `game_tick(const uint16_t pad[SDEVKIT_PADS])` and to a `tick`
  prototype of the same shape, which is why `published.c` was the one test left over
  after the interrupts slice.
- No AST-dump regression: the parameter type was already `uint16_t *` in the Java
  dump (array-to-pointer decay happens in `AstBuilder.params` before dump time), so
  the Rust side matches byte-for-byte on all 92 tests.
- `rustFrontendDiff` stays at 92 of 92; `published` was already in
  `rust/known-passing.txt` from the frontend slice.

### 2026-12-11 — interrupt attribute per-function, pointer-cast volatile

- `ast::Function` grew `interrupt: Option<Interrupt>`; `ast::Interrupt` matches
  `dampf.ast.Interrupt` (NMI, IRQ with the same `key()` strings). The program-level
  `has_interrupt_handler` flag stays — downstream code still finds it useful.
- The parser records the attribute per-function: `skip_attributes` stashes the parsed
  kind in `pending_interrupt`, `function_def` picks it up before building the
  `Function` and clears it so later `skip_attributes` calls (inside the body,
  on-param) do not reattach it. New `rust/tests/interrupt_attr.rs` covers the three
  cases (irq handler, nmi handler, nothing).
- Fixed the `(volatile uint8_t *)addr` pattern in casts: the leading `volatile` keyword
  used to be consumed before the type specifier and then discarded. Now it threads
  through to `maybe_pointer_level_with_quals_initial` and marks the first pointer's
  `volatile_target = true`, which Lower reads for volatile loads/stores (ADR-6FPV1EQV).
  No AST-dump regression — matches Java byte-for-byte on every exec test.
- The ContextCopies pass itself lives in `rust-mir/src/context_copies.rs` (the
  equivalent of `dampf.check.ContextCopies`); see `rust-mir/JOURNAL.md`.

### Stopping point

Each remaining C feature needs its own chunk and some of them are large:

- **Structs** (29 failing tests): struct bodies, tag resolution, member access
  (`.name` / `->name`), the dump's tricky anonymous naming (`<anonymous at
  <file>:<line>:<col>>`). Day-ish of focused work.
- **`#define`** (at least 6 tests through `N` / `N16` identifiers): a mini
  preprocessor. Many more tests gated on this indirectly.
- **Strings** (6 tests): string literals in the lexer, dump as a string Const.
- **Specific features**: `sizeof`, `_Generic`, `typeof`, `DAMPF_RANGE` macro,
  `static_assert`, enums with/without underlying type, complex non-constant
  initialisers.
- **Pointer compare in check** (c23_nullptr + a few others): the check still
  insists on integer operands in `Binary`.

Next worker picks one chunk, commits, moves tests into `known-passing.txt`.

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
