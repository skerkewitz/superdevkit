# rust-mir journal

The honest log of what took how long and what hurt. Successor of `rust-spike/JOURNAL.md` for
the MIR track (Track C of the Java→Rust rewrite). Slice-1 ran under the slice-1 branch and is
captured in PR #177; this file starts with slice-2.

## What slice-2 ships

- **rust/ crate as the frontend.** The vendored copy under `rust-mir/src/frontend/` is gone;
  `rust-mir` now depends on `dampf-rs` at `../rust` through a path dependency. The old slice-1
  `rustMirDiff` shell harness and `scripts/diff.sh` are gone with it — replaced by two typed
  Gradle tasks.
- **MIR text printer.** `rust-mir/src/printer.rs` is a direct port of `dampf.mir.Printer` and
  matches its output byte-for-byte on every file both sides can lower.
- **`rust-mir mir <file.c>` CLI subcommand.** Prints the MIR text (no passes). The `run`
  subcommand is unchanged in intent; its skip conditions now mirror `MirGlobals.java` more
  closely (requires a defined `test_main`).
- **Two Gradle diff harnesses** under the `rustFrontendDiff` pattern:
  - `rustMirTextDiff` — diffs `rust-mir mir` output against `MirText` (a tiny Java helper
    using `dampf.mir.Lower` + `dampf.mir.Printer`) byte-for-byte on every exec test.
  - `rustMirRunDiff` — diffs `rust-mir run` output against the slice-1 `MirGlobals` helper on
    every exec test.
  - Both are gated on `rust-mir/known-passing.txt`: a listed test must match, a test not yet
    listed is reported informationally. Wired into `check` so a regression on a known-passing
    test fails CI.
- **Label translation.** Java's `AstBuilder` labels every definition as `_<name>`; dampf-rs
  uses kind-tagged prefixes (`_g_`, `_f_`, `_l_`, `_sl_`). `rust_mir::lower::mir_label`
  normalises to the Java shape before MIR sees a label; the same helper is used by the `run`
  CLI so the printed names match.
- **Cargo tests.** `tests/printer_format.rs` asserts the printer's output exactly on a tiny
  hand-built module (so `cargo test` catches a printer regression even when the Java side is
  unavailable). `tests/wrap_semantics.rs` was updated to the new dampf-rs AST.

9 of 92 exec tests are now in `known-passing.txt` for both harnesses:
`bitops`, `c23_binary_literals`, `c23_digit_separators`, `c23_static_assert`, `c23_typeof`,
`compare`, `regress_phi_overlap`, `regress_phi_through_cast`, `wrap8`.

## What slice-3 ships

Slice-3's original brief asked for Verifier, MirParser, Lower growth, interpreter growth, and
seven passes, with the diff harnesses covering every exec test the Rust frontend accepts. On
the first inspection the coordinator and I agreed that exec-coverage growth is blocked at a
different layer (see below), so slice-3 scopes down to: port the pass machinery and the
non-growing bits.

- **Verifier** — `src/verifier.rs`. Port of `dampf.mir.Verifier` with the same four checks:
  block structure (phis first, one terminator at the end), predecessor/phi-operand coherence,
  reachability and dominance, and per-instruction type rules + SSA dominance. `verify()` panics
  on a violation (mirrors Java's `throw IllegalStateException`); `check()` returns the error
  list. Dominators sit next to the verifier as `verifier::dominators`.
- **MirParser** — `src/parser.rs`. Port of `dampf.mir.MirParser`. Reads what `printer::print`
  writes. Forward references are placeheld as `Value::Undef` and patched at end of function.
  `tests/parser.rs` round-trips every slice-2 known-passing exec test through
  `print → parse → print` and asserts byte-for-byte identity.
- **Pass helpers** — `src/cfg.rs` (edge/dominator helpers from Java `Cfg`), `src/dead_code.rs`
  (`DeadCode`), `src/loops.rs` (`Loops`), `src/snes_target.rs` (just `isPlainRegister` for
  Schedule). Extra `Function` mutators (`insert_before`, `remove_from_block`,
  `replace_terminator`, `position`) added to `src/mir.rs`.
- **Seven MIR passes**, in `src/passes/`:
  - `sink_compares` — direct port, trivial. 10 LOC of real logic.
  - `returns` — direct port with the shim-block case for Branch/Switch predecessors.
  - `strength_reduce` — mul/div/rem by constants, NAF multiplication.
  - `split_words` — 32-bit AND/OR/XOR + loads/stores into two 16-bit halves.
  - `licm` — no-load variant only. The `run(m, f, writes)` form that also hoists loads depends
    on Gvn (alias analysis) and is deferred — Gvn itself is 217 LOC and brings a separate pipe.
  - `schedule` — single-use reorder, phi-only-to-end, store/load adjacency. Uses
    `snes_target::is_plain_register` for the PPU/CPU-register volatile-store case.
  - `simplify` — the big one. Constant folding, algebraic identities (C1/C2/C10), canonical
    comparisons (C3), ptradd canonicalisation (C9), pointer-offset comparisons (C6), branch
    and switch folding, switch narrowing, block merging, jump threading, phi-constant
    threading, trivial-phi cleanup.

Pass tests sit in `tests/passes.rs` (28 tests across the seven passes) and exercise each on
hand-authored MIR text. The parser's own round-trip test also indirectly exercises the
printer-parser pair on the nine known-passing exec tests.

## Why MIR coverage didn't grow in slice-3

The brief asked to grow `known-passing.txt` to cover every exec test the Rust frontend
accepts. On inspection the Rust frontend (crate at `rust/`, pulled in as a path dep) emits a
deliberately lossy AST: `Expr::Call` carries only `{ty, pos}` — no callee label, no argument
list; `Expr::Unsupported {name, ty, pos, side_effects}` collapses every other advanced
construct (Index, Member, Deref, AddressOf, Decay, PointerAdd, PointerDiff, PointerCast,
PointerToInt, BranchHint) with children dropped; `Stmt::Unsupported {name, pos}` does the
same for Switch, Case, Range, Fallthrough, and Unreachable. That is by design — the Rust
frontend's purpose is to reproduce Java's `AstDump` output byte-for-byte, not to feed a real
lowerer. So `rust_mir::lower::lower` has no AST nodes to lower a call's arguments or a
`t[i]` from, and growing the Rust `Lower` alone cannot pass more exec tests.

The coordinator confirmed the scope split: slice-3 ports Verifier + MirParser + the seven
passes (what the brief listed), exercising them on hand-authored MIR text and on Java-produced
MIR text round-tripped through MirParser. Exec-test coverage growth waits on a separate
slice that grows the Rust frontend to emit real Call/Index/Member/Deref/PointerAdd/etc.
nodes.

## What slice-2 did NOT port (deferred to slice-3)

The slice-2 brief originally listed eight MIR passes plus interpreter growth plus full
coverage. After reviewing scale, the coordinator agreed to split: this slice establishes the
plumbing (text printer, dependency on `rust/`, both diff harnesses on a known-passing gate)
with a tiny coverage; slice-3 grows coverage by porting passes and expanding Lower/interpret
for the remaining shapes.

Specifically deferred:

- `dampf.mir.Verifier` (324 LOC Java) — unported.
- `dampf.mir.Simplify` (634 LOC) — unported.
- `dampf.mir.SplitWords` (230 LOC) — unported.
- `dampf.mir.StrengthReduce` (149 LOC) — unported.
- `dampf.mir.Schedule` (194 LOC) — unported.
- `dampf.mir.SinkCompares` (36 LOC) — unported.
- `dampf.mir.Returns` (67 LOC) — unported.
- `dampf.mir.Licm` (161 LOC) — unported.
- `dampf.mir.MirParser` (488 LOC) — unported. (MIR text in → MIR tree; Lower already produces
  the same tree, so the parser is only needed for golden tests that take MIR text as input.)
- `dampf.mir.Interpreter` features beyond slice-1: `observe`, port writes, the `--check-ranges`
  path, block-count map variant used by `ExecutionTest`.
- Lower growth: anything beyond slice-1's integer/scalar subset — pointers, arrays, structs,
  enums, calls, string literals, static locals (`_sl_`), lvalue compound assignment, etc.
  The unsupported branches panic with a `slice-2 scope` message, `main.rs` catches and
  reports a skip.

## Log

### 2026-12-08 — slice-3

- Asked the coordinator up front: the task's "grow Lower across pointers/arrays/structs/
  calls/enums" bullet collided with the Rust frontend's lossy AST. Decision was to port
  Verifier, MirParser and the seven passes, exercise them on hand-authored MIR and on
  Java-produced MIR round-tripped through the parser, and leave coverage growth to a later
  slice that grows the frontend.
- Ported Verifier first: shortest file, gave me a reliable "did I break the invariants?"
  check I could call from every subsequent pass test. Then MirParser.
- Helper ports (Cfg, DeadCode, Loops, SnesTarget::isPlainRegister) came in with the first
  pass that needed them. Added `Function::insert_before`/`remove_from_block`/
  `replace_terminator`/`position` so pass code could manipulate blocks without reaching into
  internal state.
- Passes ported in increasing order of complexity: SinkCompares (36 LOC in Java), Returns,
  StrengthReduce, SplitWords, Licm (no-load variant), Schedule, Simplify (634 LOC — biggest).
  28 pass unit tests cover identities, folds, canonical forms, cfg transformations, phi
  cleanup.
- Licm ships only the no-load variant. The full `run(m, f, writes)` form depends on Gvn
  (alias analysis via `Gvn.locate` + `Gvn.mayOverlap`), which is 217 LOC on its own and lands
  in slice-4.
- One pass test caught a merge-and-fold interaction: a constant-fed branch gets folded to a
  Jump, then `merge_blocks` dissolves the single-successor target into its predecessor. The
  test had to assert the final shape (one block with a Ret) rather than the intermediate
  Jump — the intermediate form is gone by the time `simplify::run` returns.

### 2026-12-08 — slice-2

- Rebased the slice-2 branch onto `origin/develop` (which already carries slice-1).
- Swapped vendored `rust-mir/src/frontend/*` for `dampf-rs = { path = "../rust" }`. One
  unexpected cleanup: dampf-rs' `Variable` has an extra `const_value` field; the hand-built
  test module in `tests/wrap_semantics.rs` had to add it.
- Added catch-all arms to lower.rs matches on `Type` / `Stmt` / `Expr` so the new AST shapes
  compile (they panic cleanly, which `main.rs` turns into an exit-2 skip).
- Wrote `printer.rs` (260 lines) matching `dampf.mir.Printer`'s logic point-for-point; the
  trickiest part was the padding rule (`max(1, 44 - text.length())`) because Java measures
  the instruction's *rendered* text (not including the 4-space indent) and I miscounted on
  the first draft of the printer_format test.
- Ran a one-shot shell loop over all 92 exec tests: 9 passed byte-for-byte at the MIR text
  level on first try, none failed, 83 were skipped by one or both sides. That set became
  `known-passing.txt`.
- `MirText.java` (slice-2) and `MirGlobals.java` (unchanged from slice-1) are both compiled
  on demand by the Gradle harness; they report exit 2 for the skip conditions that mirror
  Rust's side (interrupt handler, no `test_main`).
- Wrote `registerRustMirDiff` in the root `build.gradle.kts` as the shared harness for both
  tasks. The pattern mirrors `rustFrontendDiff` (same known-passing semantics, same build
  flow, same output tree under `build/<task>/`).
- `cargo test` green (4 tests). `./gradlew rustMirTextDiff` green (9/9 known-passing).
  `./gradlew rustMirRunDiff` was initially red because `cmd_run` printed `g.label`
  (`_g_u8a`) while the interpreter's symbol table keyed on `_u8a`; fixed by routing the
  label through `mir_label` in both places and re-using it for the printed name.
