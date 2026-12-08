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
