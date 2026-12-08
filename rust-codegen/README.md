# rust-codegen

Rust port of dampf's LIR, 65816 instruction selector and SNES ROM builder (Track D of the
dampf → Rust port). Slice-1 ships the LIR data model, a byte-identical LPrinter and LParser,
and a round-trip diff harness on hand-crafted samples. The MIR → LIR selector, dampf's own
assembler and linker, and the ROM builder itself land in later slices; see `JOURNAL.md`.

The dampf compiler has four tracks:

- **Track A** — the frontend (preprocessor, parser, type check); crate at `rust/`.
- **Track B** — the SNES emulator; crate at `rust-emu/`.
- **Track C** — the MIR, its lowering from the typed AST, and the interpreter; crate at
  `rust-mir/`.
- **Track D — this crate** — the LIR, the 65816 code generator and the ROM builder.

## What it does

Slice-1: reads an LIR text file (ca65 source as `dampf.lir.LPrinter` writes it), parses it
into an `LUnit`, and prints it back. The output matches the Java pipeline byte-for-byte on
input that is already in LPrinter form.

```text
rust-codegen lir-text <file.s>   parse the file as LIR, print it back
rust-codegen rom <file.c>        not yet implemented (exits 2)
```

Exit codes mirror `rust-mir`: `0` success (text on stdout); `2` skip (the subcommand or file
is outside the current slice); `1` hard failure.

## Cross-check: `./gradlew rustLirTextDiff` and `rustRomDiff`

The repository's root `build.gradle.kts` registers two Gradle tasks:

- `rustLirTextDiff` — for every `.s` sample in `rust-codegen/samples/`, runs
  `rust-codegen lir-text <file>` and the Java-side helper
  `java-side/LirRoundtrip.java` (which calls `dampf.lir.LParser` + `dampf.lir.LPrinter`),
  and diffs the output byte-for-byte.
- `rustRomDiff` — the same shape, iterating over `compiler/src/test/resources/exec/*.c`.
  Slice-1 `rust-codegen rom` always exits `2`, so the task reports every exec test as
  skipped and no entry in `known-passing.txt` matches an exec-test name.

Both tasks are gated on `rust-codegen/known-passing.txt`. A listed sample must match or the
task fails; a sample not yet listed is reported informationally. For `rustRomDiff` only
entries whose names appear in the exec corpus are its gate — the sample-only names of
`rustLirTextDiff` share the file with a disjoint namespace. Both tasks are wired into
`check`, so `./gradlew build` catches drift.

## Scope that is ported

From `compiler/src/main/java/dampf/lir/`:

- `LItem` / `LInstr` / `LLabel` / `LDirective` / `LSourceLine` / `LFunction` / `LBlock` /
  `LUnit` → `src/lir/mod.rs`
- `LPrinter` → `src/lir/printer.rs`
- `LParser` → `src/lir/parser.rs`

`LMark` and `LCopy` are not modelled: the Java pipeline removes both before any text is
printed, so no printed line maps to them.

## Scope deferred to slice-2+

See `JOURNAL.md`. Short list: `LVerifier` and the LIR passes (`Peephole`, `LLayout`,
`BranchRelax`, `Widths`, …); `dampf.target` (`Cycles65816`, `MasterCycles`, `SnesTarget`,
`ContextAreas`); the whole MIR → LIR selector (`dampf.backend`, ~10 KLOC); `dampf.asm`
(`Assembler`, `Linker`, `ObjectFile`, `DbgWriter`, `Expr`); `dampf.snes.RomBuilder`.

## Build

```sh
cargo build --release
cargo test
```

`./gradlew build` at the repository root runs `cargo build` and both diff harnesses
indirectly. Skipped on machines without `cargo` on `PATH` so Java-only builds stay green.

## Samples

`samples/` holds hand-crafted LIR text files. Each one was authored as raw ca65 source, then
piped once through the Java `LirRoundtrip` helper to produce its canonical LPrinter form;
the canonical form is what is checked in. Any sample added later follows the same workflow.
