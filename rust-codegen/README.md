# rust-codegen

Rust port of dampf's LIR, 65816 instruction selector and SNES ROM builder (Track D of the
dampf → Rust port). Slice-1 shipped the LIR data model and a byte-identical LPrinter / LParser
with a round-trip harness. Slice-2 adds dampf's own assembler, linker and the SNES ROM builder,
plus a very small MirCodeGen that only handles `store const to global` + `ret` — just enough
to drive the first byte-identical `.sfc` for `fixtures/tiny.c`. The real MirCodeGen + Selection
+ RegisterChoice + PlaceColouring + Weights + BranchSelection + ArithSelection +
MemorySelection + Timing (the ~9 KLOC of real instruction selection) lands in slice-3. See
`JOURNAL.md` for the honest log.

The dampf compiler has four tracks:

- **Track A** — the frontend (preprocessor, parser, type check); crate at `rust/`.
- **Track B** — the SNES emulator; crate at `rust-emu/`.
- **Track C** — the MIR, its lowering from the typed AST, and the interpreter; crate at
  `rust-mir/`.
- **Track D — this crate** — the LIR, the 65816 code generator and the ROM builder.

## What it does

```text
rust-codegen lir-text <file.s>            parse the file as LIR, print it back
rust-codegen compile <file.c> -o <sfc>    full pipeline: C → MIR → asm → link → ROM
                                           (--entry <name>: defaults to test_main)
```

Exit codes mirror `rust-mir`: `0` success; `2` skip (outside this slice's scope — most
inputs for `compile`); `1` hard failure.

## Cross-check: `./gradlew rustLirTextDiff` and `rustRomDiff`

The repository's root `build.gradle.kts` registers two Gradle tasks:

- `rustLirTextDiff` — for every `.s` sample in `rust-codegen/samples/`, runs
  `rust-codegen lir-text <file>` and the Java-side helper `java-side/LirRoundtrip.java`
  (which calls `dampf.lir.LParser` + `dampf.lir.LPrinter`), and diffs the output
  byte-for-byte.
- `rustRomDiff` — for every `.c` file in `rust-codegen/fixtures/` and in
  `compiler/src/test/resources/exec/`, builds the file with both `rust-codegen compile`
  and `java dampf.Main build` and diffs the `.sfc` bytes.

Both tasks are gated on `rust-codegen/known-passing.txt` with disjoint namespaces: entries
that match `.s` sample names gate `rustLirTextDiff`, entries that match `.c` test names gate
`rustRomDiff`. A listed entry that fails is a regression and fails the build; one not yet
listed is reported informationally. Both tasks are wired into `check`, so `./gradlew build`
catches drift.

## Scope that is ported

Slice-1:

- `dampf.lir.LItem` / `LInstr` / `LLabel` / `LDirective` / `LSourceLine` / `LFunction` /
  `LBlock` / `LUnit` → `src/lir/mod.rs`
- `dampf.lir.LPrinter` → `src/lir/printer.rs`
- `dampf.lir.LParser` → `src/lir/parser.rs`

Slice-2:

- `dampf.asm.Expr` → `src/asm/expr.rs`
- `dampf.asm.ObjectFile` → `src/asm/obj.rs`
- `dampf.target.Cycles65816` opcode table only → `src/asm/opcodes.rs`
- `dampf.asm.Assembler` → `src/asm/assembler.rs`
- `dampf.asm.Linker` → `src/asm/linker.rs`
- `dampf.snes.RomBuilder.buildNative` + `pack` + `fixHeader` → `src/rom/mod.rs`
  (runtime.s bundled via `include_str!`)
- Tiny MirCodeGen (store i8/i16 const to global + ret) → `src/codegen/mod.rs`
- CLI `compile` subcommand → `src/main.rs`

## Scope deferred to slice-3+

- The real `dampf.backend` selector (~9 KLOC): `MirCodeGen`, `ArithSelection`,
  `BranchSelection`, `CallSelection`, `MemorySelection`, `FrameLayout`, `RegisterChoice`,
  `Selection`, `SelectionPlan`, `PlaceColouring`, `Weights`, `Timing`, `SwitchSelection`.
- `dampf.target.Cycles65816` cycle counts, `MasterCycles`, `ContextAreas`.
- `dampf.lir` passes (`Peephole`, `LLayout`, `BranchRelax`, `Widths`, …) — not needed for
  the slice-2 tiny test.
- `dampf.asm.AsmFunction` for DAMPF_ASM hand-written functions and `dampf.asm.DbgWriter`
  for the `.dbg` debug file. Neither affects `.sfc` byte-identity.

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
