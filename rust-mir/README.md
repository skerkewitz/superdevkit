# rust-mir

Rust port of dampf's MIR text printer and interpreter (Track C of the Java→Rust port).

The dampf compiler has three independent trackable layers:

- **Track A** — the frontend (preprocessor, parser, type check); crate at `rust/`.
- **Track B** — the SNES emulator; crate at `rust-emu/`.
- **Track C — this crate** — the MIR, its lowering from the typed AST, its text printer, and
  the interpreter that runs it on the host as a cross-check against gcc.

## What it does

Reads a C file through `dampf-rs` (the Track A frontend crate, pulled in via a path
dependency), lowers the typed AST to MIR, and either prints the MIR as text (same format as
`dampf mir`) or runs it in the interpreter and reports every scalar global's final bytes.

```text
rust-mir mir <file.c>    print the MIR text
rust-mir run <file.c>    run the MIR interpreter and print the final globals
```

Exit codes: `0` success (output on stdout); `2` skip (frontend/lowering can't handle this file
yet or the program has no `test_main`); `1` hard failure.

## Cross-check: `./gradlew rustMirTextDiff` and `rustMirRunDiff`

The project's root `build.gradle.kts` registers two Gradle tasks:

- `rustMirTextDiff` — for every `.c` file in `compiler/src/test/resources/exec/`, runs
  `rust-mir mir` and the Java-side driver `java-side/MirText.java` (which calls
  `dampf.mir.Lower` + `dampf.mir.Printer`), and diffs the MIR text byte-for-byte.
- `rustMirRunDiff` — for every `.c` file, runs `rust-mir run` and `java-side/MirGlobals.java`
  (which calls `dampf.mir.Lower` + `dampf.mir.Interpreter`), and diffs the final globals
  byte-for-byte.

Both tasks are gated on `known-passing.txt`. A listed test must match or the task fails; a
test not yet listed is reported but does not fail (so coverage can grow without breaking CI).
A file either side cannot handle exits `2`; such files are counted as "skipped" rather than
failed. Both tasks are wired into `check`, so `./gradlew build` catches drift.

## Scope that is ported

From `compiler/src/main/java/dampf/mir/`:

- `MType`, `Value`, `Instr`, `Block`, `MFunction`, `MModule` → `src/mir.rs`
- `Lower` → `src/lower.rs` (for the slice-1 shape: integer globals, scalar locals, control
  flow, no pointers/arrays/structs/calls)
- `Printer` → `src/printer.rs` (matches the Java text byte-for-byte on every file both sides
  can lower)
- `Interpreter` → `src/interpret.rs` (slice-1: host-side only, no port writes, no block-count
  map variant)

Deferred to slice-3: the eight MIR passes (`Verifier`, `Simplify`, `SplitWords`,
`StrengthReduce`, `Schedule`, `SinkCompares`, `Returns`, `Licm`), `MirParser`, interpreter
growth, and Lower coverage of pointers/arrays/structs/calls. See `JOURNAL.md`.

## Build

```sh
cargo build --release
cargo test
```

`./gradlew build` at the repository root runs `cargo build` and the two diff harnesses
indirectly. Skipped on machines without `cargo` on PATH so Java-only builds stay green.
