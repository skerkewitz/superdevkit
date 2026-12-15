# dampfr-codegen

The crate of the command `dampfr`.

The code generator of dampfr, the Rust port of dampf: from MIR over the choice of instructions, registers and
frames to assembly. The crate `dampfr-asm` (`compiler/dampfr/asm/`) makes the SNES ROM of that. dampfr writes the same files as dampf, byte for byte, for
every example and every test of the two compilers. A game builds with it through `superdevkit build snes` when its
`superdevkit.toml` says `compiler = "dampfr"` (ADR-6HB5FPXW): the command calls `dampfr build` with the argument file
it writes. `JOURNAL.md` is the log of the port, `journal/` has the notes of
its later slices, one file each.

dampfr has four parts; the journals call them tracks:

- **Track A** — the frontend (preprocessor, parser, type check); crate at `compiler/dampfr/frontend/`.
- **Track B** — the SNES emulator; crate at `compiler/dampfr/emu/`.
- **Track C** — the MIR, its lowering from the typed AST, and the interpreter; crate at
  `compiler/dampfr/mir/`.
- **Track D** — the LIR and the 65816 code generator, this crate; the assembler, the linker and the ROM
  builder, `compiler/dampfr/asm/`.

## What it does

```text
dampfr --version                    the kit's version, as `dampf --version` prints it
dampfr build <arguments>            what `dampf build` does: a program of several files to a ROM
dampfr check <arguments>            what `dampf check` does: the front end over each file, then all together
dampfr compile <file.c> -o <sfc>    full pipeline: C → MIR → asm → link → ROM
                                    (--entry <name>: defaults to test_main); the
                                    assembly goes next to the ROM
dampfr link <file.s>... -o <sfc>    assemble and link dampf's assembly to a ROM
```

A second program of the crate, `dampfr-dump`, prints what the tasks below compare with dampf of the steps in
between. Nobody needs it to compile a game:

```text
dampfr-dump lir-text <file.s>       parse the file as LIR, print it back
dampfr-dump lir-dump <file.c>       print the LIR dampf's pipeline gives (optimised MIR);
                                    --raw-mir: with the MIR optimizer off
dampfr-dump weights <file.c>        the weight of every block
dampfr-dump frame-layout <file.c>   the frame of every function
dampfr-dump timing <bundle.txt>     the bounds of the functions in a bundle java-side/TimingDump wrote
```

The commands that read C take `-I dir` and `-D name[=value]` for the preprocessor, as dampf does.

Exit codes mirror `dampfr-mir`: `0` success; `2` skip (the program needs something that is not
ported; `skip:` on stderr says what); `1` hard failure, also for a program dampf refuses.

dampfr compiles the functions of a program on all processors, callees first where a function needs what its
callees have, to the same files for any number of threads (`src/backend/in_parallel.rs`, ADR-6H9BENVV).
`DAMPFR_THREADS=n` sets the number; with `--opt-limit` there is one.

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

`compiler/dampfr/gates.gradle.kts` registers, among others, these tasks:

- `dampfrLirTextDiff` — for every `.s` sample in `compiler/dampfr/codegen/samples/`, runs
  `dampfr-dump lir-text <file>` and the Java-side helper `java-side/LirRoundtrip.java`
  (which calls `dampf.lir.LParser` + `dampf.lir.LPrinter`), and diffs the output
  byte-for-byte. Covers the parser, the printer and its column of cycles.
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
  `dampfr-dump lir-dump` with dampf's (`java-side/LirDump.java`), both from optimised MIR, as
  dampf compiles. Where two ROMs differ, this shows the function and the line.
- `dampfrLirRawMirDiff` — the same with the MIR optimizer off on both sides. dampf never generates
  that code; the task only keeps more shapes of MIR covered.
- `dampfrLirRunDiff` — runs dampfr's code. For every exec test it puts the functions of
  `dampfr-dump lir-dump` (optimised MIR) into dampf's ROM, links it again, runs it in dampf's
  emulator and compares the globals with the PC's values (clang, as the execution tests do). The
  same exchange with Java's LIR is the control. `java-side/LirRun.java` does the work. The other
  tasks say whether code differs; **this one says whether it is wrong.** A program with interrupt
  handlers also runs under `java-side/InterruptCheck.java`: an interrupt may not touch what the main
  code holds. `fixtures/interrupts/` is for that.
- `dampfrRefusedDiff` — what dampf refuses or warns about, `dampfr build` does as well: the same
  text, places included, and the same exit code; and `dampfr check` prints for every case what `dampf check`
  prints. The cases are in `compiler/dampfr/codegen/fixtures/refused/`:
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
  `dampfr-dump weights <file>` and with `java-side/WeightsDump.java` (which calls
  `dampf.backend.Weights.of`) and diffs them byte-for-byte.

Each task has a list in this folder of the programs that must come out the same in both compilers:
`known-passing.txt` (`dampfrRomDiff`), `lir-text-known-passing.txt`, `weights-known-passing.txt`,
`frame-layout-known-passing.txt`, `timing-known-passing.txt`, `lir-known-passing.txt`, `lir-raw-mir-known-passing.txt`,
`examples-known-passing.txt`, and `lir-run-known-passing.txt` for those whose code must compute the right values. A
listed program that does not is a regression and fails the build; one not yet listed is only reported, and so is
every program a task skips, with the reason. `mutants-programs.txt` is the short list that `./gradlew
dampfrMutants` compares with dampf for each mutant (the test `tests/against_dampf.rs`). All tasks except `dampfrLirRawMirRunDiff` are part of `check`, so
`./gradlew build` runs them.

## Where each part of dampf is

Every module names the Java class it follows in its first lines. In short:

| dampf | dampfr |
|---|---|
| `dampf.Compiler`, `dampf.Main` | `src/program.rs`, `src/driver/`, `src/main.rs` |
| `dampf.backend` | `src/backend/`, `src/codegen/` (modules, variables, prelude), `src/weights.rs`, `src/timing_report.rs` |
| `dampf.lir` | `compiler/dampfr/asm/src/lir/`, its passes in `src/lir/passes/` |
| `dampf.asm`, `dampf.AsmFunctions` | `compiler/dampfr/asm/src/asm/`, `src/asm_functions.rs` |
| `dampf.snes.RomBuilder` | `compiler/dampfr/asm/src/rom/` |
| `dampf.target` | `compiler/dampfr/asm/src/target/` and `snes.rs`, `src/backend/contexts.rs` |
| `dampf.emu.AsmCheck` | `src/asm_check/`, on the emulator in `compiler/dampfr/emu/` |
| `dampf.util.PassLimit` | `compiler/dampfr/mir/src/pass_limit.rs` |

Not ported:

- `dampf.lir.LVerifier`, dampf's check of its own LIR before it is printed.
- `NaiveCodeGen`, dampf's first code generator (`--backend`), and the options `--block-counts` and `--assembler`.
- The SPC700 in `dampfr-emu`: a function in assembly that starts the sound processor cannot be checked against its
  C body.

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
