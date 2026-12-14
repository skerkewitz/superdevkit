# dampfr-codegen

The crate of the command `dampfr`.

Rust port of dampf's LIR, 65816 instruction selector and SNES ROM builder (Track D of the
dampf → Rust port). Slice-1 shipped the LIR data model and a byte-identical LPrinter / LParser
with a round-trip harness. Slice-2 added dampf's own assembler, linker and the SNES ROM builder,
plus a very small MirCodeGen that only handles `store const to global` + `ret` — just enough to
drive the first byte-identical `.sfc` for `fixtures/tiny.c`. Slice-3a ports the `target::cycles65816`
+ `target::master_cycles` cost tables (so the LPrinter computes its cycle column from scratch,
matching Java) and the `Weights` block-weighting utility. The selector-side pieces of the Java
backend (MirCodeGen + Selection + RegisterChoice + FrameLayout + PlaceColouring + BranchSelection
+ ArithSelection + MemorySelection + Timing.of()) wait for the dampfr-mir optimizer-pipeline slice
that lands `Ranges` + `Narrow` + the other MIR passes the real selector consumes. See
`JOURNAL.md` for the honest log. The notes of slices from 3t on are in `journal/`, one file per
slice.

The dampf compiler has four tracks:

- **Track A** — the frontend (preprocessor, parser, type check); crate at `compiler/dampfr/frontend/`.
- **Track B** — the SNES emulator; crate at `compiler/dampfr/emu/`.
- **Track C** — the MIR, its lowering from the typed AST, and the interpreter; crate at
  `compiler/dampfr/mir/`.
- **Track D — this crate** — the LIR, the 65816 code generator and the ROM builder.

## What it does

```text
dampfr build <arguments>            what `dampf build` does: a program of several files to a ROM
dampfr lir-text <file.s>            parse the file as LIR, print it back
dampfr compile <file.c> -o <sfc>    full pipeline: C → MIR → asm → link → ROM
                                    (--entry <name>: defaults to test_main); the
                                    assembly goes next to the ROM
dampfr link <file.s>... -o <sfc>    assemble and link dampf's assembly to a ROM
dampfr lir-dump <file.c>            print the LIR dampf's pipeline gives (optimised MIR);
                                    --raw-mir: with the MIR optimizer off
dampfr weights <file.c>             lower to MIR and dump Weights.of() per function
```

The commands that read C take `-I dir` and `-D name[=value]` for the preprocessor, as dampf does.

Exit codes mirror `dampfr-mir`: `0` success; `2` skip (the program needs something that is not
ported; `skip:` on stderr says what); `1` hard failure, also for a program dampf refuses.

A function written in assembly (DAMPF_ASM, `--replace`) is checked as dampf checks it: its analysis, and
after the ROM is written its run against its C body, in `dampfr-emu` (`src/asm_check/`). One that starts the
sound processor cannot run there: "not ported". `src/program.rs` has the steps from the checked program to
its assembly, for every command that compiles C.

`compile` and `build` write the timing report (`.timing.txt`) beside the ROM, as dampf does. They refuse a
function over its DAMPF_BUDGET and an IRQ handler whose PPU writes come too late after its wait for the
horizontal blank, with dampf's messages; the report is there then, the ROM is not. With `--opt-limit` both
are warnings, as in dampf.

`build` (`src/driver/`) has the arguments of `dampf build`: source files and folders, `@file`, `-I`,
`-D`, `--lib`, `--entry`, `--replace`, `--sram`, `--slowrom`, `--opt-limit` (and `DAMPF_OPT_LIMIT`), `-o`,
with the same defaults, messages and exit codes. The limit counts the same applications of the passes as
dampf's (`dampfr_mir::pass_limit`), so at every limit both compilers should write the same ROM; where they do
not, the last application it names is the place to look.
The argument file of an example's build works as it is:

```text
dampfr build @examples/hello/build/snes/hello.args -o /tmp/hello.sfc
```

It writes what dampf writes next to the ROM (the assembly, `.timing.txt`, `.lbl`, `.dbg`,
`dampf_runtime.s`). `--block-counts`, `--assembler` and `--backend` are refused by name (exit 2). A program
that needs a part of dampf that is not ported is refused with exit 3. `--headers-dir dir` is an option of
its own: the folder the debug file names for `stdint.h`, `string.h` and `dampf.h`.

## Cross-check: the Gradle tasks

The repository's root `build.gradle.kts` registers, among others, these tasks:

- `dampfrLirTextDiff` — for every `.s` sample in `compiler/dampfr/codegen/samples/`, runs
  `dampfr lir-text <file>` and the Java-side helper `java-side/LirRoundtrip.java`
  (which calls `dampf.lir.LParser` + `dampf.lir.LPrinter`), and diffs the output
  byte-for-byte. Covers the cycle-column recomputation ported in slice-3a.
- `dampfrRomDiff` — for every `.c` file in `compiler/dampfr/codegen/fixtures/` (with `rom/` and `interrupts/`) and in
  `compiler/dampf/src/test/resources/exec/`, builds the file with both `dampfr compile`
  and `java dampf.Main build` and diffs the `.sfc` bytes. Where they differ it says whether
  only the code of functions differs; a difference in data, layout, header or linking fails
  the task. Where the ROMs are the same, the timing reports must be too.
- `dampfrExamplesDiff` — builds every example (`examples/`) with dampf and with `dampfr build`
  from the same argument file. Where the ROMs are the same, the timing report and the assembly, label
  and debug files must be too. Where they differ, only the functions' code may, and the example's
  `check.txt` is played with both ROMs in dampf's emulator: a tick that differs fails the task.
  `java-side/ExampleDiff.java` does the work, and prints how long each compiler took (`-PexampleJobs=1` for times that mean something).
- `dampfrLirDiff` — for every `.c` file of the same two folders, diffs the LIR of
  `dampfr lir-dump` with dampf's (`java-side/LirDump.java`), both from optimised MIR, as
  dampf compiles. **This is the count that says how far the port is.**
- `dampfrLirRawMirDiff` — the same with the MIR optimizer off on both sides. dampf never generates
  that code; the task only keeps more shapes of MIR covered.
- `dampfrLirRunDiff` — runs dampfr's code. For every exec test it puts the functions of
  `dampfr lir-dump` (optimised MIR) into dampf's ROM, links it again, runs it in dampf's
  emulator and compares the globals with the PC's values (clang, as the execution tests do). The
  same exchange with Java's LIR is the control. `java-side/LirRun.java` does the work. The other
  tasks say whether code differs; **this one says whether it is wrong.** A program with interrupt
  handlers also runs under `java-side/InterruptCheck.java`: an interrupt may not touch what the main
  code holds. `fixtures/interrupts/` is for that.
- `dampfrRefusedDiff` — what dampf refuses or warns about, `dampfr build` does as well: the same
  text, places included, and the same exit code. The cases are in `compiler/dampfr/codegen/fixtures/refused/`:
  `every-error.txt` has one for each place in dampf that gives an error or a warning, `java-tests.txt`
  the programs of Java's own tests. The `.c` files (handlers, budgets, the IRQ's window, assembly that
  does not do what its C body does) also go through `compile`, and their timing reports are compared.
  `java-side/RefusedDump.java` describes the format. Where dampf itself is wrong, `java-faults.txt` has the
  program and `expected-differences.txt` names each case in which dampfr does something else. The execution
  tests and random programs (`-PrefusedSeeds=N`) go through as well: dampfr may not refuse what dampf
  accepts. Where a file is no C at all only the line and the exit code are compared, for ANTLR words those
  messages.
- `dampfrArgumentsDiff` — runs every command line of `compiler/dampfr/codegen/fixtures/arguments/cases.txt`
  (`--replace`, `--opt-limit`, assembly against its C body) with both compilers: what they print, the
  exit code and the ROM must be the same.
- `dampfrEmuDiff` — runs the ROMs `dampfrRomDiff` wrote with dampf in dampf's emulator and in `dampfr-emu`: they
  must end at the same clock, with the same cycles, registers and RAM.
- `dampfrTimingDiff` — the best and worst case of every function of every exec test, computed by dampfr from
  dampf's code (`java-side/TimingDump.java`), so without dampfr's code generator.
- `dampfrLirRawMirRunDiff` — the same with the MIR optimizer off. It only reports and is not part
  of `check`.
- `dampfrWeightsDiff` — for every `.c` in the exec corpus, dumps the block weights with
  `dampfr weights <file>` and with `java-side/WeightsDump.java` (which calls
  `dampf.backend.Weights.of`) and diffs them byte-for-byte. Covers the `Weights` port
  landed in slice-3a.

`dampfrLirTextDiff` and `dampfrRomDiff` are gated on `compiler/dampfr/codegen/known-passing.txt` (disjoint
namespaces: `.s` sample names vs. `.c` test names). `dampfrWeightsDiff` uses its own gate at
`compiler/dampfr/codegen/weights-known-passing.txt`, `dampfrLirDiff` the one at
`compiler/dampfr/codegen/lir-known-passing.txt` and `dampfrLirRawMirDiff` the one at
`compiler/dampfr/codegen/lir-raw-mir-known-passing.txt`, `dampfrExamplesDiff` the one at
`compiler/dampfr/codegen/examples-known-passing.txt` and `dampfrTimingDiff` the one at
`compiler/dampfr/codegen/timing-known-passing.txt`. The tests that must compute the right values in
`dampfrLirRunDiff` are in `compiler/dampfr/codegen/lir-run-known-passing.txt`. A listed entry that fails is a regression and
fails the build; one not yet listed is reported informationally. All of them except
`dampfrLirRawMirRunDiff` are wired into `check`, so `./gradlew build` catches drift.

## Scope that is ported

Slice-1:

- `dampf.lir.LItem` / `LInstr` / `LLabel` / `LDirective` / `LSourceLine` / `LFunction` /
  `LBlock` / `LUnit` → `src/lir/mod.rs`, `LInstr` in `src/lir/instr.rs` (read once when it is made and
  shared by its copies) with the interned names of `src/lir/name.rs`
- `dampf.lir.LPrinter` → `src/lir/printer.rs`
- `dampf.lir.LParser` → `src/lir/parser.rs`

Slice-2:

- `dampf.asm.Expr` → `src/asm/expr.rs`
- `dampf.asm.ObjectFile` → `src/asm/obj.rs`
- `dampf.target.Cycles65816` opcode table only → `src/asm/opcodes.rs` (slice-3a folds this
  into `src/target/cycles65816.rs`)
- `dampf.asm.Assembler` → `src/asm/assembler.rs`
- `dampf.asm.Linker` → `src/asm/linker.rs`
- `dampf.snes.RomBuilder.buildNative` + `pack` + `fixHeader` → `src/rom/mod.rs`
  (runtime.s bundled via `include_str!`)
- The assembly modules of a program → `src/codegen/mod.rs`, its globals → `src/codegen/globals.rs`
  (slice-3t-rom; slice-2 had a tiny generator for `store const to global` there)
- CLI `compile` subcommand → `src/main.rs`

Slice-3v-asm (functions written in assembly, DAMPF_ASM):

- `dampf.asm.AsmFunction` → `src/asm/asm_function.rs`
- `dampf.AsmFunctions` → `src/asm_functions.rs`
- `dampf.emu.AsmCheck` → `src/asm_check/`, and `Compiler.checkAsm` → `src/asm_check/of_program.rs`
- `dampf.util.PassLimit` → `compiler/dampfr/mir/src/pass_limit.rs`
- `dampf.backend.MirCodeGen.asmFrames` → `src/codegen/asm_frames.rs`
- `java-side/AsmPrograms.java` gives `LirDump` what `dampf.Compiler` takes from the assembly

Slice-3a:

- `dampf.target.Cycles65816` (full table + cycles/length/mode/opcode/name/flags) →
  `src/target/cycles65816.rs`
- `dampf.target.MasterCycles` (speed, speeds, accesses, cost, of, Range, Accesses, Code) →
  `src/target/master_cycles.rs`
- The `SnesTarget` constants the cost model needs (DATA_BANK, WRMPYA, WRMPYB, RDMPY) →
  `src/target/snes_target.rs`
- `dampf.backend.Weights` (of/estimated/estimate) → `src/weights.rs`
- `LPrinter` now recomputes the cycle column from the opcode via these tables (matches Java,
  not the slice-1 pass-through)
- CLI `weights` subcommand + `java-side/WeightsDump.java` driver + Gradle `dampfrWeightsDiff`

## Scope deferred to later slices

- `dampf.backend.MirCodeGen` + `Selection` + `SelectionPlan` + `RegisterChoice` +
  `ArithSelection` + `BranchSelection` + `CallSelection` + `MemorySelection` +
  `SwitchSelection` + `FrameLayout` + `PlaceColouring` + `Timing.of()` (whole-function bounds).
  These consume a post-optimizer MIR (with `Ranges` + `Narrow` + the other MIR passes) that
  dampfr-mir does not produce yet; the coordinator is scheduling a separate dampfr-mir
  optimizer-pipeline slice to land that first.
- `dampf.lir` passes (`Peephole`, `LLayout`, `BranchRelax`, `Widths`, …) — only land when
  the selector needs them to byte-identify.
- The SPC700 in `dampfr-emu`, which the check of an assembly function needs if the function starts it.

## Build

```sh
cargo build --release
cargo test
```

`./gradlew build` at the repository root runs `cargo build`, the unit tests, clippy and the diff
harnesses. Skipped on machines without `cargo` on `PATH` so Java-only builds stay green; in CI a
missing `cargo` is an error.

## Samples

`samples/` holds hand-crafted LIR text files. Each one was authored as raw ca65 source, then
piped once through the Java `LirRoundtrip` helper to produce its canonical LPrinter form;
the canonical form is what is checked in. Any sample added later follows the same workflow.
