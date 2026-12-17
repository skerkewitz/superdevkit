# dampfr-mir

Rust port of dampf's MIR text printer and interpreter (Track C of the Java→Rust port).

The dampf compiler has three independent trackable layers:

- **Track A** — the frontend (preprocessor, parser, type check); crate at `compiler/dampfr/frontend/`.
- **Track B** — the SNES emulator; crate at `compiler/dampfr/emu/`.
- **Track C — this crate** — the MIR, its lowering from the typed AST, its text printer, and
  the interpreter that runs it on the host. The execution tests (`codegen/tests/exec.rs`, through
  `codegen/tests/runner/mir.rs`) run every program in it before and after the passes, against clang. It stops
  on an access outside its object, and the optimised run on a value outside its range (ADR-6HGKHPAH).

## What it does

Reads a C file through `dampfr-frontend` (the Track A frontend crate, pulled in via a path
dependency), lowers the typed AST to MIR, and either prints the MIR as text (same format as
`dampf mir`) or the optimised MIR.

```text
dampfr-mir mir <file.c>       print the MIR text
dampfr-mir mir-opt <file.c>   print the MIR after the passes
                              (each takes -I dir and -D name[=value], as dampf does)
```

Exit codes: `0` success (output on stdout); `2` skip (frontend/lowering can't handle this file
yet or the program has no `test_main`); `1` hard failure.

## The tests

Without dampf there is nothing to compare the text with, so the MIR is held to what it does. Every execution test
is lowered, printed, parsed back, verified and printed again to the same text (`tests/mir_text.rs`), and runs in
the interpreter before and after the passes against clang (`codegen/tests/exec.rs`), with the verifier after every
pass. The passes and analyses have tests of their own in `tests/`, most of them ported from `dampf.mir`. The two
commands above stay for looking at the MIR by hand; `dampfrCoverage` runs them on every execution test.

## Scope that is ported

From `compiler/dampf/src/main/java/dampf/mir/`:

- `MType`, `Value`, `Instr`, `Block`, `MFunction`, `MModule` → `src/mir.rs`
- `Lower` → `src/lower.rs` (slice-2 shape: integer globals, scalar locals, control flow)
- `Printer` → `src/printer.rs` (byte-for-byte on every file both sides can lower)
- `MirParser` → `src/parser.rs` (text → module; round-trips through the printer)
- `Verifier` → `src/verifier.rs` (block structure + dominance + per-instruction type rules)
- `Interpreter` → `src/interpret.rs` (slice-1 host-side subset)
- Pass helpers → `src/cfg.rs`, `src/dead_code.rs`, `src/loops.rs`, `src/snes_target.rs`
- Passes → `src/passes/`: `sink_compares`, `returns`, `strength_reduce`, `split_words`,
  `licm` (no-load variant), `schedule`, `simplify`. See `JOURNAL.md` for the slice-3 scope
  and the frontend-blocked exec-coverage gap.

Deferred to later slices: Rust frontend growth (the current AST is intentionally lossy —
`Expr::Call` carries no arguments, `Expr::Unsupported` collapses Index/Member/Deref/etc.),
`Gvn` (and so Licm's load-hoisting variant), interpreter growth, and the exec-test coverage
growth that depends on the frontend.

## Build

```sh
cargo build --release
cargo test
```

`./gradlew build` at the repository root runs `cargo build` and the two diff harnesses
indirectly. Skipped on machines without `cargo` on PATH so Java-only builds stay green.
