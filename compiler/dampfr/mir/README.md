# dampfr-mir

Rust port of dampf's MIR text printer and interpreter (Track C of the Java→Rust port).

The dampf compiler has three independent trackable layers:

- **Track A** — the frontend (preprocessor, parser, type check); crate at `compiler/dampfr/frontend/`.
- **Track B** — the SNES emulator; crate at `compiler/dampfr/emu/`.
- **Track C — this crate** — the MIR, its lowering from the typed AST, its text printer, and
  the interpreter that runs it on the host as a cross-check against gcc.

## What it does

Reads a C file through `dampfr-frontend` (the Track A frontend crate, pulled in via a path
dependency), lowers the typed AST to MIR, and either prints the MIR as text (same format as
`dampf mir`) or runs it in the interpreter and reports every scalar global's final bytes.

```text
dampfr-mir mir <file.c>    print the MIR text
dampfr-mir run <file.c>    run the MIR interpreter and print the final globals
                         (each takes -I dir and -D name[=value], as dampf does)
```

Exit codes: `0` success (output on stdout); `2` skip (frontend/lowering can't handle this file
yet or the program has no `test_main`); `1` hard failure.

## Cross-check: `./gradlew dampfrMirTextDiff` and `dampfrMirRunDiff`

`compiler/dampfr/gates.gradle.kts` registers these Gradle tasks, among others:

- `dampfrMirTextDiff` — for every `.c` file in `compiler/dampf/src/test/resources/exec/`, runs
  `dampfr-mir mir` and the Java-side driver `java-side/MirText.java` (which calls
  `dampf.mir.Lower` + `dampf.mir.Printer`), and diffs the MIR text byte-for-byte.
- `dampfrMirRunDiff` — for every `.c` file, runs `dampfr-mir run` and `java-side/MirGlobals.java`
  (which calls `dampf.mir.Lower` + `dampf.mir.Interpreter`), and diffs the final globals
  byte-for-byte.

`dampfrMirTextDiff` is gated on `known-passing.txt`, `dampfrMirRunDiff` on `run-known-passing.txt`; the
optimised MIR (`dampfrMirOptDiff`) and the analyses (`dampfrMirAnalysisDiff`) have lists of their own. A listed
test must match or the task fails; a test not yet listed is reported but does not fail. A file either side cannot
handle exits `2` and is listed as skipped, with the reason. All are part of `check`, so `./gradlew build` runs
them.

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
