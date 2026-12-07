# rust-mir

Rust port of dampf's MIR interpreter (Track C of the Java→Rust port).

The dampf compiler has three independent trackable layers:

- **Track A** — the frontend (preprocessor, parser, type check)
- **Track B** — the SNES emulator
- **Track C — this crate** — the MIR, its lowering from the typed AST, and the interpreter
  that runs it on the host as a cross-check against gcc.

## What it does

Reads a C file, parses and type-checks it, lowers the typed AST to MIR, interprets the MIR,
and reports every scalar global's final bytes. The same work Java's `dampf.mir.Interpreter`
does for Java dampf's tests.

```text
rust-mir run <file.c>
```

Exit codes: `0` success (globals on stdout), `2` skip (frontend/lowering can't handle this file
yet; the spike-level subset is intentionally small), `1` hard failure.

## Cross-check: `./gradlew rustMirDiff`

The project's root `build.gradle.kts` registers `rustMirDiff`. The task runs this crate's CLI
and a small Java driver (`java-side/MirGlobals.java`, using `dampf.mir.{Lower,Interpreter}`) on
every `.c` file in `compiler/src/test/resources/exec/`, and compares their final global values
bit-for-bit. Any divergence fails the build. `rustMirDiff` is wired into `check`, so
`./gradlew build` catches drift.

A file either side cannot parse or lower exits `2`; such files are counted as "skipped" rather
than failed. A skip by only one side is still a failure — it would mean one implementation
silently accepts a file the other rejects.

## Frontend status

For now the frontend is **vendored from the throwaway `rust-spike` crate**
(`spike-rust-frontend` branch), under `src/frontend/`. It covers only the subset the spike
measured: top-level integer globals, a single `void test_main(void)` function, integer
arithmetic, bitwise, shift, comparison, logical and conditional expressions, explicit casts.
Three exec tests pass end-to-end with it (`wrap8.c`, `bitops.c`, `compare.c`); the other 89 are
skipped by both sides because the frontend can't parse them.

When Track A's real frontend lands on `develop`, swap `src/frontend/` for a dependency on that
crate and raise the test coverage.

## Scope that is ported

From `compiler/src/main/java/dampf/mir/`:

- `MType`, `Value`, `Instr`, `Block`, `MFunction`, `MModule` → `src/mir.rs`
- `Lower` → `src/lower.rs` (for the spike-subset shape)
- `Interpreter` → `src/interpret.rs`

Not ported (not needed to cross-check with Java's `MirRunner`, which is what the diff harness
does):

- The MIR passes (`Licm`, `Gvn`, `DeadCode`, etc.) — these are optimisations; the Rust side
  runs on unoptimised MIR, Java's `MirRunner` runs on the optimiser's output, and both must
  still agree because both are correctness-preserving.
- `MirParser`, `Printer` — the Rust side never reads or writes the MIR text format.

## Build

```sh
cargo build --release
cargo test
```

`./gradlew build` at the repository root runs `cargo build` and `cargo test` indirectly via
`rustMirDiff`, which calls `cargo build --release` itself.
