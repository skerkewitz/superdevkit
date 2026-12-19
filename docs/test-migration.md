# Moving dampf's tests to dampfr

Java leaves the kit, and dampf, the compiler in Java, goes only once its tests are moved to dampfr, the
same compiler in Rust (ADR-6HBNK8N7). This file is the list that says, for every Java test class, what
happens to it, and the order in which the work is done. A pull request that moves a class changes its row
here, to "covered".

The facts below were measured on develop at `d27f2528` (2026-12-15): counts with `grep` and `wc`, the
coverage with `./gradlew dampfrCoverage` and with the same report over dampfr's own tests alone. Where
something could not be settled from the code, the row says "unclear".

## What dampfr has today

- **Its own tests.** 584 `#[test]` functions: 465 unit tests in the crates' sources and 119 in their
  `tests/` folders. `dampfrTest` runs them with the checks of a debug build, and `dampfrClippy` checks the code. Neither
  needs dampf. `dampfrVersion` checks that dampfr's version is the kit's.
- **The gates.** 12 tasks `dampfr...Diff` in [gates.gradle.kts](../compiler/dampfr/gates.gradle.kts) run
  both compilers on the execution tests, the fixtures, the examples and the refused programs, and compare.
  They are part of every build, and they all lose their reference when dampf goes (table under "The gates").
- **What is covered.** Of dampfr's 37,510 lines, its own tests run 78.9 %. With the programs of the gates
  it is 94.6 %. Running a line is not checking it, though: what the gates add is checked only by
  comparing with dampf.

  | Crate | Lines | Own tests | With the gates' programs |
  |---|---:|---:|---:|
  | frontend | 4,822 | 75.3 % | 97.8 % |
  | mir | 10,549 | 64.1 % | 92.5 % |
  | asm | 4,766 | 89.2 % | 90.9 % |
  | codegen | 15,361 | 86.3 % | 96.1 % |
  | emu | 2,012 | 84.1 % | 96.6 % |
  | all | 37,510 | 78.9 % | 94.6 % |

  Since then, `dampfrOwnCoverage` holds each crate to a floor that starts at its share in the column "Own
  tests", rounded down to a tenth, and that only rises (ADR-6HBRXJ9A). Those shares counted the test modules
  inside the source files as code. Since 2026-12-16 every test module is a file of its own, the files of the
  tests count no longer, and the floors dropped once (ADR-6HDA8QTS): not because anything got less tested, but
  because the test lines left the count. On that day, with the batch 1 ports merged so far:

  | Crate | Lines | Own tests (the floor) | With the gates' programs (the aim) |
  |---|---:|---:|---:|
  | frontend | 4,648 | 74.4 % | 97.6 % |
  | mir | 10,491 | 77.8 % | 92.7 % |
  | asm | 4,198 | 88.7 % | 90.4 % |
  | codegen | 11,772 | 83.9 % | 95.2 % |
  | emu | 1,907 | 33.0 % | 96.8 % |
  | all | 33,016 | 78.3 % | 94.3 % |

  The aim is the last column. emu's 84.1 % in the first table came from a machine that had the single-step
  suites of the 65816 and the SPC700 in its cache, which no build downloads yet (batch 2): without their two
  tests it was 31.2 %, and all of dampfr 76.0 %. That is where emu's floor started. Since the build downloads
  the suites at fixed commits (ADR-6HED5ARN), their tests count, and emu's floor was 94.4 %; with
  `emu/tests/registers.rs` and `codegen/tests/asm_sound.rs` it is 97.2 %, above its aim.

- **The Java side.** 140 classes in `compiler/dampf/src/test/java` (128) and `cli/src/test/java` (12),
  21,213 lines, with 590 methods marked `@Test`, `@ParameterizedTest` or `@TestFactory`. Together they ran
  1,601 tests in the last full build (16 skipped).

## The decisions

- **covered**: a Rust test of dampfr already checks the same, and does not compare with dampf. The row
  names it.
- **port**: needs a Rust test. The row says where it goes and what it needs first.
- **reference**: the check needs dampf's answer. It is recorded once as a file, and dampfr must keep
  matching it.
- **obsolete**: tests something that goes with Java and has no counterpart in dampfr.
- **kit**: tests the `superdevkit` command or the kit's library, books and records, not the compiler. It
  moves with the rewrite of the command in Rust, not with this work. "Calls dampf" in such a row means it
  cannot stay as it is once dampf is deleted (see "Before dampf can be deleted").

A class counts as covered only if the coverage does not go with dampf. A test that checks part of what a
class checks makes the class "port", and the row says which part is missing. Some classes are helpers or
generators without a test of their own; they get a row because the port needs them. "Tests" in the tables
is the number of test methods.

## Totals

| Package | Classes | covered | port | reference | obsolete | kit |
|---|---:|---:|---:|---:|---:|---:|
| `dampf` (top level) | 16 | 4 | 5 | | | 7 |
| `dampf.frontend` | 7 | 6 | 1 | | | |
| `dampf.frontend.pp` | 5 | 4 | | | 1 | |
| `dampf.exec` | 24 | 16 | 7 | 1 | | |
| `dampf.mir` | 28 | 27 | 1 | | | |
| `dampf.lir` | 10 | 7 | 3 | | | |
| `dampf.backend` | 8 | 5 | 3 | | | |
| `dampf.target` | 4 | 4 | | | | |
| `dampf.asm` | 2 | 2 | | | | |
| `dampf.emu` | 11 | 6 | 2 | | | 3 |
| `dampf.lib` | 9 | | 2 | | | 7 |
| `dampf.snes` | 1 | | 1 | | | |
| `dampf.book` | 2 | | | | | 2 |
| `dampf.docs` | 1 | | | | | 1 |
| `superdevkit` (cli) | 12 | | | | | 12 |
| **all** | **140** | **81** | **25** | **1** | **1** | **32** |

Many "port" rows were partly covered already: of the 99 when this plan was written, 42 add Java's missing cases to a Rust test module
that exists.

Besides the classes, parts of some classes are obsolete:
- the naive code generator's half of InterruptContextsTest, VariableBanksTest and AsmDeclarationTest,
  unless open question 1 keeps that code generator;
- the ANTLR error text in ParserTest;
- `oneObjectTwiceInTheCodeIsAnError` in RegisterChoiceTest, which tests Java's object identity;
- `withInlinedCode`, a flag of dampf's API that dampfr does not have.

## The test classes

### `dampf.exec`: execution, random programs, the PC reference

These are the tests that run programs. ExecutionTest, RandomProgramTest, SpellingTest and StyleGuideTest
compare dampf's ROMs in dampf's emulator with the same program built by clang on the PC. clang is the
reference, not dampf, so they are ports, not references. They need one Rust runner (see "What has to come
first").

| Class | Tests | Checks | dampfr today | Decision |
|---|---:|---|---|---|
| ExecutionTest | 1 | every `exec/*.c` (108) gives the PC's globals: naive ROM, MIR ROM, ROM with an arbitrary block layout, MIR interpreter before and after the passes; timing bounds hold against measured cycles | `codegen/tests/exec.rs`: dampfr's ROM of all 108 in dampfr-emu against clang, and every call within its bounds; the MIR interpreter before and after the passes against clang (105, not the 3 with interrupt handlers), with the object check, and the ranges checker on the optimised run (ADR-6HGKHPAH). The naive and the layout builds are dropped (ADR-6HFM8VQA) | covered |
| EmulatorRunner | 0 | helper: runs a ROM to `$21FB` and reads the globals; measures every call against its bounds and `DAMPF_BUDGET` | `codegen/tests/runner/snes.rs`: `dampfr build`, the run to `$21FB`, the globals by the `.lbl` file; `runner/timing.rs`: every call measured through `Snes::run_with` | covered |
| MesenRunner | 0 | helper: runs a ROM headless in Mesen with a Lua script (only where `.mesen/` exists, not in CI) | nothing | port: optional part of the runner; `withPpuCheck` is unused |
| PcReference | 0 | helper: the C program with a harness, built by clang with UBSan at -O0 and again at -O1; batches | `codegen/tests/runner/pc.rs`: `run`, `run_all`, and `Batch`, which runs alone what fails in a batch | covered |
| PcReferenceTest | 7 | the PC harness itself: UBSan stops a run and a batch, a bad program is named, refused programs are left out | `codegen/tests/pc_reference.rs`: the 7 | covered |
| Observed | 0 | helper: every writable global flattened into path, type, label and initial value | `codegen/tests/runner/observed.rs`, from dampfr-frontend's AST | covered |
| MirRunner | 0 | helper: MIR interpreter before and after the optimizer, with `Ranges.checker` | `codegen/tests/runner/mir.rs`: before and after dampfr's passes, `ranges::checker` on the optimised run; the interpreter has the object check | covered |
| Timing | 0 | helper: measured cycles within the static bounds and the budgets | `codegen/tests/runner/timing.rs`, in every execution test; `codegen/tests/call_timing.rs` checks that a call over its budget or outside its bounds is reported | covered |
| RandomProgramTest | 4 | 170 generated programs a build (four generators; one gets new seeds every day) against the PC, the MIR interpreter, both ROMs and the timing | `codegen/tests/random.rs`: the four generators' 170 programs a build, generator 2 on the seeds of the day (UTC), against the PC, the MIR interpreter before and after the passes, dampfr's ROM and the timing; HoistedLoad's known loads in the counting programs are reported; every generator held to dampf's programs by `random-programs.txt` (ADR-6HH0NE0Y). The naive ROM has no counterpart, as in the execution tests | covered |
| RandomReference | 0 | helper: batches of 25 programs for clang | `codegen/tests/runner/random/mod.rs` (`reference`), on `pc::Batch` | covered |
| RandomSoak | 0 | the program behind `dev/random_soak.sh` | `codegen/tests/random.rs` itself, with `DAMPFR_RANDOM`, `DAMPFR_RANDOM_SEED` and `DAMPFR_RANDOM_JOBS`, which the script runs in release; the class is deleted | covered |
| RandomProgram | 0 | generator 1 (141 lines) | `codegen/tests/runner/random/program.rs`, the same programs; its Java source is still compiled into dampfrRefusedDiff | covered |
| RandomLoopProgram | 0 | generator 2 (621 lines) | `codegen/tests/runner/random/loop_program.rs`, the same programs; its Java source is still compiled into dampfrRefusedDiff | covered |
| RandomCountingProgram | 0 | generator 3, with its own interpreter (491 lines) | `codegen/tests/runner/random/counting_program.rs`, the same programs, with the interpreter | covered |
| RandomCopyProgram | 0 | generator 4 (194 lines) | `codegen/tests/runner/random/copy_program.rs`, the same programs | covered |
| HoistedLoad | 0 | helper: tells the one known false alarm of the object check (Licm) from a real one, by bisecting with the pass limit | `codegen/tests/runner/hoisted_load.rs`, and `codegen/tests/hoisted_load.rs`: the Licm load counts, a load whose value is used or that the program makes does not. `codegen/tests/random.rs` uses it on the counting programs | covered |
| SpellingTest | 1 | 14 families of equivalent spellings: same values, cycles within a tolerance of the cheapest, gaps listed | dampfrPreprocessDiff preprocesses them, nothing compiles them | port: `codegen/tests/spelling.rs`; the expectations are in the files |
| StyleGuideTest | 1 | 24 rules of the C guide: the claim holds on the worst cases, the values are the PC's, the guide's table equals what is measured | preprocessed only | port: reads `style/*.c` and `lib/C_STYLE.md`, which is already the stored answer |
| BackendOutputTest | 1 | frozen hashes of the assembly and timing of every exec test, 20 random programs and the examples (`backend-output.txt`, 661 lines, 35,434 bytes); every module reads back as LIR and passes the verifier; dampf's own assembler and linker against ca65 and ld65; worst cases against `cost-baseline.txt` (1,093 lines, 30,030 bytes) | dampfrRomDiff, dampfrExamplesDiff, dampfrLirTextDiff (with dampf) | reference: the hashes of dampfr's output for the MIR code generator (288 lines, about 15 KB) and `cost-baseline.txt`, kept as dampfr's files. The LIR read-back is a port (needs the verifier, open question 2). ca65/ld65: open question 5 |
| DbgMeaning | 0 | helper: what a debug file says, apart from ids and order | ExampleDiff compares the `.dbg` text with dampf's | port only with the ca65/ld65 comparison, otherwise obsolete |
| ConstAddressTest | 2 | pointers made of constant numbers use long addressing and read the right values | `codegen/tests/const_address.rs`: the same 2 | covered |
| ExamplesTimingTest | 1 | the 12 examples for 3,000 frames: every call within its bounds and budget | dampfrExamplesDiff (with dampf) | port, with the example tests; needs the instruction hook |
| PairLoopsBench | 1 | a measurement of `pair_loops.c` in five variants | nothing | port: an ignored test; dampfr-emu has what it needs. Low priority |
| ReferenceFunctionsTest | 1 | ertuep with its hand-written functions (`--replace`): checked against their C bodies, then plays `check.txt` with the same checksums | `--replace` and the assembly check exist; no gate builds this | port: needs ExampleCheck in dampfr-emu |

### `dampf.mir`: the passes and analyses of MIR

All 28 test passes on small MIR, against text written in the test or against the interpreter on the MIR
before the pass. None needs an emulator, clang or dampf's answer. dampfr-mir already exports what they
call. The four MIR gates compare whole programs and are not replaced by these (see "The gates").

| Class | Tests | Checks | dampfr today | Decision |
|---|---:|---|---|---|
| AbsDiffTest | 3 | `abs_diff` for every relation and order | `mir/tests/abs_diff.rs`: the same cases | covered |
| ByteLoadsTest | 2 | a shifted 16-bit load becomes a byte load | `mir/tests/byte_loads.rs`: the same cases | covered |
| CollapseTest | 7 | a nest over a table becomes one loop | `mir/tests/collapse.rs`: the same cases | covered |
| CompareSumTest | 3 | a 32-bit compare with a sum becomes a fit test and a 16-bit compare | `mir/tests/compare_sum.rs`: the same cases | covered |
| ConstLoadsTest | 4 | loads from const globals fold at every width | `mir/tests/const_loads.rs`: the same cases | covered |
| CountedLoopsTest | 10 | the loop analysis: every spelling family, 2,000 random loops in the interpreter | `mir/tests/counted_loops.rs`: the 10, the 2,000 random loops from the same seed through `JavaRandom`, checked on threads | covered |
| DeadLoopsTest | 5 | loops without effect go when proved finite | `mir/tests/dead_loops.rs`: the same cases | covered |
| GvnTest | 6 | the optimizer without inlining: loads, calls, store forwarding | `mir/tests/gvn.rs`: the same 6, through `optimizer::run_without_inlining` with the verifier after every pass; `passes.rs`: three cases of the pass alone | covered |
| HintsTest | 2 | a `DAMPF_RANGE` check gives its range; a hint that does not hold stops the interpreter | `hints.rs` the first, `mir/tests/hints.rs` the second | covered |
| IndexParamsTest | 1 | a byte index parameter becomes 16 bits | `mir/tests/index_params.rs`: the same case | covered |
| InductionTest | 8 | induction variables, with the ranges checker | `mir/tests/induction.rs`: the same 8 | covered |
| InlineTest | 3 | inlining and the ranges an inlined φ keeps | `mir/tests/inline.rs`: the same cases | covered |
| LicmTest | 4 | what leaves the loop and what stays | `passes.rs` the load cases, `mir/tests/licm.rs` the other three | covered |
| MirTextTest | 4 | print, parse, verify and print again, for every exec test and example | `mir/tests/mir_text.rs`: the round trip of all exec programs, the hand-written loop and the verifier's dominance | port: the round trip of the examples, with the example tests (batch 8) |
| NarrowTest | 9 | the optimizer narrows to 16 and 8 bits | `mir/tests/narrow.rs`: the same cases | covered |
| ObjectBoundsTest | 2 | the interpreter stops an access outside its object | `mir/tests/object_bounds.rs`: the same 2 | covered |
| PassLimitTest | 1 | the pass limit on `pair_loops.c` | `codegen/tests/pass_limit.rs`: the same, and `PassLimit::last` | covered |
| PointerParamsTest | 1 | a pointer parameter becomes an offset | `mir/tests/pointer_params.rs`: the same, with the ranges checker | covered |
| PointerRematTest | 1 | a pointer sum gets a copy on its rare path | `passes.rs` the copy, `mir/tests/pointer_remat.rs` the interpreter comparison | covered |
| RangeChecksTest | 2 | test chains become one range check | `mir/tests/range_checks.rs`: the same cases | covered |
| RangesTest | 8 | the range analysis | `mir/tests/ranges.rs`: the same 8, and one that the checker stops a value outside its range | covered |
| ReachableTest | 3 | dead code over the whole program, several roots | `mir/tests/reachable.rs`: the same cases | covered |
| ReturnsTest | 1 | a block that only returns is copied into its predecessors | `mir/tests/returns.rs`: the same case | covered |
| ScheduleTest | 4 | the order of a block for the one accumulator | `mir/tests/schedule.rs`: the same cases | covered |
| SimplifyTest | 6 | the canonical form, rule by rule, on 21 edge values | `mir/tests/simplify.rs`: the same cases | covered |
| SinkComparesTest | 1 | a comparison is computed again before each branch | `mir/tests/sink_compares.rs`: the same case | covered |
| SplitWordsTest | 5 | 32-bit operations become 16-bit halves | `passes.rs` the first two, `mir/tests/split_words.rs` the last three | covered |
| StrengthReduceTest | 3 | multiply, divide and remainder by every constant 0 to 300 | `mir/tests/strength_reduce.rs`: the same constants and inputs | covered |

### `dampf.lir`, `dampf.backend`, `dampf.target`, `dampf.asm`: the code generator

Nineteen of these 24 are unit tests on hand-written LIR, MIR or assembly with the answer in the test. Five
compile a program or run the emulator. None reads a stored file.

| Class | Tests | Checks | dampfr today | Decision |
|---|---:|---|---|---|
| ByteLoopsTest | 9 | `SEP`/`REP` leave a loop; six shapes where nothing changes | `codegen/tests/byte_loops.rs`: the same 9; `byte_loops.rs` has 6 tests of helpers | covered |
| DeadStoresTest | 3 | a store moves to the way that reads it | `codegen/tests/dead_stores.rs`: the same 3; `dead_stores.rs` has 8 other shapes | covered |
| HighByteZeroTest | 5 | the high byte known to be 0, with the verifier after each | `high_byte_zero.rs`: 13; overlap unclear | port; the verifier: open question 2 |
| LirTest | 16 | blocks, jump tables, unnamed labels, print and parse, the verifier's errors, BranchRelax, Peephole, KnownCarry, ByteStretches | the parser, printer and passes have tests of the same changes on other inputs; no verifier | port: blocks and tables into the asm crate, the edge cases, the verifier |
| LOperandTest | 2 | 30 operand forms read typed and print back | `operand.rs`: the 30 forms and the frame places, besides its own | covered |
| PeepholeTest | 8 | comparisons with 0 | `codegen/tests/peephole.rs`: the same 8 | covered |
| PlaceCheckTest | 9 | reads of places not written, writes over live values | `place_check/tests.rs`: 8 of the 9 with the same items | covered; the ninth uses Java's `LCopy`, which dampfr does not model |
| RedundantLoadsTest | 7 | loads that move or become transfers, and where they may not | `codegen/tests/redundant_loads.rs`: the same 7, the refusals included | covered |
| RegContentsTest | 4 | what a register holds after transfers, calls and stores | `reg_contents.rs`: the same 4, and 6 other cases | covered |
| WidthsTest | 6 | the width chosen by the minimum cut, with the verifier | `widths.rs`: 12 on helpers | port |
| InterruptContextsTest | 10 | handlers' copies, errors, context pages, no multiplier; in the emulator, the stub saves and restores everything, nested NMI, entry and exit cycles | `context_copies.rs`, `contexts/tests.rs`, the driver and timing tests cover the copies and pages; in the emulator, `runner/interrupts.rs` checks that no interrupt touches what the main code holds or uses the multiplier, with nested NMIs (`exec.rs`, `interrupt_anywhere.rs`) | port: the entry and exit cycles, the five error messages, the timing row |
| MultiplyByConstantTest | 4 | `x*256` and up use `XBA` | `arith_selection.rs`: `x*8` only | port |
| PlaceColouringTest | 8 | places shared and coalesced | `codegen/tests/place_colouring.rs`: the same 8, Java's `LCopy` as dampfr's pair of copy instructions | covered |
| RegisterChoiceTest | 25 | X or Y for places | `codegen/tests/register_choice.rs`: 23 cases; `register_choice/tests.rs` has a blank-line case and 49 more, mostly of helpers | covered; the other blank-line case checks Java's object identity, which dampfr does not use |
| SwitchTableTest | 5 | when a switch becomes a table; `switch_table.c` has its tables | `codegen/tests/switch_table.rs`: the 4 plans | port: the tables of `switch_table.c`, with the execution tests (batch 3) |
| TimingTest | 5 | a long loop's head count, line costs, `MVN` per byte | `codegen/tests/timing.rs`: the same 5 | covered |
| VariableBanksTest | 4 | what goes to bank `$7F` | `codegen/tests/variable_banks.rs`: the same 4, the message from `dampfr compile` | covered |
| WeightsTest | 2 | block weights of a nested loop | `codegen/tests/weights.rs`: the same 2 | covered |
| Cycles65816Test | 6 | values of the cycle table from the data sheet | `cycles65816.rs`: the same values, and the rules | covered |
| CycleTableAgainstEmulatorTest | 1 | every opcode's cycles against the emulator | `codegen/tests/cycle_table_against_emulator.rs`: the same case | covered |
| MasterCyclesAgainstEmulatorTest | 3 | the memory accesses of every opcode against the emulator | `codegen/tests/master_cycles_against_emulator.rs`: the same 3 | covered |
| SnesTargetTest | 4 | `runtime.s` agrees with the target's constants | `asm/src/snes.rs`: the same 4 | covered |
| AsmFunctionTest | 18 | what a `DAMPF_ASM` function reads and refuses | `asm/tests/asm_function.rs`: the same cases and values | covered |
| LinkerTest | 3 | the linker's RAM layout and two errors | `linker.rs`: the same 3; the port found that dampfr wrote the sizes in the second message without commas | covered |

### `dampf.frontend` and `dampf.frontend.pp`: the front end and the preprocessor

Six of these have their programs in `refused/java-tests.txt`, which dampfrRefusedDiff compares with dampf.
They all have their own expectations (message, line) in the Java source, so they are ports. The preprocessor's
oracle tests compare with clang, not with dampf.

| Class | Tests | Checks | dampfr today | Decision |
|---|---:|---|---|---|
| AllErrorsTest | 1 | every file's errors, one per declaration | `frontend/tests/all_errors.rs`: the same case | covered |
| AstBuilderTest | 60 | the AST builder's checks and messages, and types, widths, offsets, initial values | `frontend/tests/ast_builder.rs`: the same 60; the unescape and digit cases also in `lex/literal/tests.rs` | covered |
| ConstexprTest | 7 | `constexpr` refused and folded | `frontend/tests/constexpr.rs`: the same 7 | covered |
| ConversionWarningTest | 2 | the overflow warnings are gcc's; a warning does not stop the build | dampfrRefusedDiff | port: needs gcc |
| ParserTest | 3 | dampf's `stdint.h` parses; errors at the original line; host macros gone | `frontend/tests/preprocessor.rs`: the same 3, without ANTLR's text | covered |
| PlainCharTest | 7 | the rules for plain `char`, 95 programs | `frontend/tests/plain_char.rs`: the same 7 and 95 programs | covered |
| PreprocessorTest | 2 | a missing header and `#line` are errors at their line | `frontend/tests/preprocessor.rs`: the same 2 | covered |
| Concurrently | 0 | helper: runs clang checks in a thread pool | | obsolete: `cargo test` runs tests in parallel |
| OracleTest | 1 | the preprocessor gives clang's tokens at clang's file and line, for 178 files | `frontend/tests/oracle.rs`: dampfr's preprocessor against `clang -E` on the same 178 files, token by token with file and line (`pp::spellings`, `tests/support`'s `placed`); a file one of them refuses must fail in the other | covered |
| PreprocessTest | 21 | the C99 examples, `#if`, `#embed`, refused features, errors | `frontend/tests/preprocess.rs`: the same 21, with the expectations from the Java source; the 21 cases in `cases.txt` are held to dampf's text by `frontend/tests/preprocess_cases.rs` | covered |
| RandomMacros | 0 | generator of macro programs | `frontend/tests/random_macros/generator.rs`, the same programs, held to `random-macros.txt` (seeds 1 to 300, ADR-6HH0NE0Y); its Java source is still compiled into dampfrPreprocessDiff | covered |
| RandomMacrosTest | 1 | 300 seeds against clang | `frontend/tests/random_macros.rs`: the programs of the ported generator (seeds 1 to 300, `DAMPFR_PP_RANDOM=N` from `DAMPFR_PP_SEED=S`) through dampfr's preprocessor and `clang -E`, the same tokens at clang's line or later, as in Java | covered |

### `dampf` (top level)

| Class | Tests | Checks | dampfr today | Decision |
|---|---:|---|---|---|
| AsmDeclarationTest | 8 | `DAMPF_ASM` end to end: linked, timed, checked against its C body, banks, `--replace` | `codegen/tests/asm_functions.rs`, `asm_attr.rs`; the C-body check only in the gates | port: `codegen/tests/asm_check.rs` |
| BudgetTest | 5 | `DAMPF_BUDGET`: within, near, over, no worst case, on a definition | `timing_report/tests.rs`, `driver/tests.rs`; `codegen/tests/driver.rs`: on a definition | covered |
| ConfigFileTest | 7 | argument files | `codegen/tests/argument_file.rs`: the same 7 | covered |
| DesktopIsolationTest | 3 | desktop and web builds give a game only the console API | nothing | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); uses the command, not dampf |
| DesktopStartOptionsTest | 5 | the desktop program's options | nothing | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); uses `dampf.emu.ExampleCheck.parse` |
| ExamplesTest | 1 | the 12 examples build, have no overflow warning and play their `check.txt` in the emulator; desktop and web play the same | dampfrExamplesDiff (with dampf) | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); but the compiler's main end-to-end test; calls dampf through the command, and ExampleCheck |
| InlinedOuterLoopTest | 1 | an outer loop's index stays in a register | dampfrRomDiff, dampfrLirDiff | port |
| InlinedWithoutCodeTest | 2 | a function inlined at every call has no code but its timing row | `driver/tests.rs` the row and budget | port: the label and code checks |
| IrqCheckTest | 3 | `dev/irq_check` plays the same on all platforms | nothing | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); calls dampf through ExamplesTest |
| IrqWindowTest | 6 | the IRQ window's room and errors, end to end | `irq_window/tests.rs`: 9; the end-to-end messages only in the gates | port |
| LibraryDefinesTest | 1 | `--lib` files get no `-D` but `SDEVKIT_SRAM_SIZE` | `codegen/tests/driver.rs`: the same case, built by `dampfr build` | covered |
| ModesPictureTest | 1 | Mesen's pictures of `examples/modes` equal the desktop's | nothing | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); needs Mesen |
| MusicCheckTest | 2 | `dev/music_check` plays the same; the driver in the emulator | nothing | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); the second part could run in dampfr-emu once it reports port writes |
| PublishedDataTest | 2 | `dev/publish_check` plays the same; the store order of the ready byte | nothing | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); the store order is a codegen test to port (unclear where it belongs) |
| SchachTest | 3 | three test programs of Schach against clang | nothing | port: needs `dampfr build`, clang, a run to the `dampf_done` label |
| VersionTest | 1 | `Main.version()` is the build's | `dampfrVersion` | covered |

### `dampf.emu`, `dampf.snes`

| Class | Tests | Checks | dampfr today | Decision |
|---|---:|---|---|---|
| ApuTest | 4 | the APU through the boot protocol | `emu/src/apu.rs`: the same four programs | covered |
| CpuSingleStepTest | 1 | the 65816 against the SingleStepTests suite | `emu/tests/single_step.rs`, with the suite the build downloads | covered |
| Spc700SingleStepTest | 1 | the SPC700 against its suite | `emu/tests/spc700_single_step.rs`, with the suite the build downloads | covered |
| ExampleBenchTest | 1 | the benchmark behind `dev/bench_examples.sh` | nothing | port, with the benchmark; needs ExampleCheck |
| ExampleCheckMainTest | 1 | ExampleCheck's command line writes the checksums and the sound log | nothing | port: needs ExampleCheck and SoundLog |
| InterruptTest | 9 | NMI, the V and H timers, the I flag, on hand-assembled ROMs | `emu/tests/interrupts.rs`: the same 9, through `Snes::run_with`, `scanline()` and `vblanks()` | covered |
| MappingTest | 4 | LoROM, save RAM, HiROM | `emu/tests/mapping.rs`: the LoROM and save RAM cases | covered; HiROM is dropped from dampfr-emu (ADR-6HBXCFGN) |
| MultiplierTest | 3 | the multiplier's timing | `emu/tests/multiplier.rs`: the same 3 | covered |
| RachaelDriverTest | 1 | Krautrecker's driver on Rachael against a Mesen recording | | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); no dampf |
| RachaelDspTest | 2 | Rachael's DSP against blargg's | | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); no dampf |
| RachaelSpc700Test | 3 | Rachael's SPC700 against dampf's | | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); its oracle becomes dampfr-emu's SPC700 |
| SramTest | 3 | `--sram N`: the header, the checksum, the macro | `asm/src/rom/mod.rs`, `driver/tests.rs` most of it | port: without `--sram`, the `#if`, the complement |

The Java single-step tests download their suites from the moving `main` branch, and only with `-PcpuTests`,
which CI does not set. dampfr's build downloads them itself, at the commits in
`compiler/dampfr/emu/single-step-suites.txt` (`dampfrSingleStepSuites`, ADR-6HED5ARN), and CI keeps them in its
cache; the Rust tests run them in every build.

### `dampf.lib`, `dampf.book`, `dampf.docs`, and the command

| Class | Tests | Checks | Decision |
|---|---:|---|---|
| DebugCallsTest | 1 | the debug view's calls cost nothing on the SNES | port: `codegen/tests/`; compares two dampfr builds |
| LibCostTest | 1 | the cost column of `lib/README.md` (69 rows) is what the timing report says | port: the column is already the stored answer |
| LibApiTest | 4 | every function of the console API is defined and in the table | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder) |
| LibDocTest | 2 | every declaration has its Doxygen comment | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder) |
| LibNamesTest | 2 | every public name starts with `sdevkit_` | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); reads `dampf.h` from dampf's resources |
| RachaelSoundTest | 1 | Rachael's voice against the BRR Lab's | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder) |
| RachaelTest | 8 | Rachael as the SNES | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); `rachael_test.c` lies in dampf's test folder |
| SnesHardwareGuideTest | 1 | `lib/SNES_HARDWARE.md` names real functions | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder) |
| SplashTest | 1 | the splash screen's course | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder) |
| BookSources | 0 | the program behind `stampBook` and `checkBook` | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); the release needs it |
| BookSourcesTest | 5 | stale pages are found | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder) |
| AdrTest | 8 | the decision records and every citation | kit, [its row in the command plan](command-in-rust.md#the-kits-tests-in-dampfs-test-folder); does not read `.rs` files today |
| MainTest | 6 | the command's usage and `--version` | kit, [its row in the command plan](command-in-rust.md#the-commands-tests); takes the version from `dampf.Main` |
| MainAccess | 0 | helper | kit, [its row in the command plan](command-in-rust.md#the-commands-tests) |
| ProjectTest | 29 | `superdevkit.toml`, the plans of every target, finding dampfr | kit, [its row in the command plan](command-in-rust.md#the-commands-tests); about 5 of the tests compile with dampf |
| DampfrBuildTest | 2 | `build snes` writes the same with dampfr as with dampf | kit, [its row in the command plan](command-in-rust.md#the-commands-tests); its whole reference is dampf |
| SourceStampTest | 4 | a stamped installation sees changed sources | kit, [its row in the command plan](command-in-rust.md#the-commands-tests); the stamp covers `compiler/dampf` |
| TomlTest | 2 | the TOML reader | kit, [its row in the command plan](command-in-rust.md#the-commands-tests) |
| WebTest | 2 | finding emcc on Windows | kit, [its row in the command plan](command-in-rust.md#the-commands-tests) |
| Png2SnesTest | 9 | `superdevkit png` | kit, [its row in the command plan](command-in-rust.md#the-commands-tests) |
| MapToCTest | 5 | `superdevkit map` | kit, [its row in the command plan](command-in-rust.md#the-commands-tests) |
| SfxTest | 9 | `superdevkit sfx` | kit, [its row in the command plan](command-in-rust.md#the-commands-tests) |
| KrautreckerTest | 7 | Krautrecker's songs | kit, [its row in the command plan](command-in-rust.md#the-commands-tests) |
| BrrLabTest | 1 | the labs' Playwright tests | kit, [its row in the command plan](command-in-rust.md#the-commands-tests) |

Two of the command's converters already have a Rust port in the studio's server, held to the Java byte for
byte: the sound converter (`server/sfx`, ADR-6HBDC88Z) and the level converter (`server/map`, ADR-6HBMHPER).
SfxTest and MapToCTest have counterparts there for the command's rewrite.

## The gates

Each gate compares with dampf, so each loses its reference with dampf. A gate goes in the pull request that
replaces it, not before.

| Gate | Compares with dampf | Replaced by |
|---|---|---|
| dampfrFrontendDiff | the typed AST of 108 exec programs | the front-end ports, and the exec runner for what the AST means |
| dampfrPreprocessDiff | preprocessed text of 875 inputs: `cases.txt` (264), OracleTest's files (178), the examples (133), RandomMacros (300) | OracleTest and RandomMacrosTest against clang (done); every case of `cases.txt`, with LF and CR LF, held to a record of dampf's text or error, the two where dampf crashes to dampfr's error, in `frontend/tests/preprocess_cases.rs` (done, ADR-6HK7SJB9) |
| dampfrMirTextDiff | MIR after the lowering, 108 programs | gone (batch 4): MirTextTest's round trip of every exec program in `mir/tests/mir_text.rs`, and the exec runner's MIR run against clang, which holds what the MIR means where the gate held its text; with it went `java-side/MirText.java` and its list. `dampfr-mir mir` stays for looking at the MIR by hand |
| dampfrMirRunDiff | the MIR interpreter's globals, 105 programs | gone (batch 4): `codegen/tests/exec.rs` runs the same 105 in dampfr's interpreter before the passes against clang, and after them too, which the gate did not; with it went `dampfr-mir run` and `MirGlobals.java` |
| dampfrMirOptDiff | MIR after the optimizer, 108 programs | gone (batch 4): the tests of the passes in `mir/tests`, and the exec runner's optimised run against clang, with the verifier after every pass, the ranges checker and the object check. What the passes do less well than dampf's still shows in the code gates (dampfrLirDiff, dampfrRomDiff). With it went `java-side/MirOptText.java` and its list; `dampfr-mir mir-opt` stays |
| dampfrMirAnalysisDiff | ranges, loops and hints, 108 programs | gone (batch 4): RangesTest, InductionTest and CountedLoopsTest's fixed cases in `mir/tests`; the ranges checker on every optimised run of `exec.rs`, which holds each value to its range (the gate compared the text with dampf's, not the values); the hints in `mir/tests/hints.rs`. What the analysis knows less precisely than dampf still shows in the code gates. CountedLoopsTest's random loops come in batch 5; with the gate went `dampfr-mir ranges` and `RangesDump.java` |
| dampfrLirTextDiff | LIR printed and read again, 6 samples | LirTest's round trip |
| dampfrLirDiff, dampfrLirRawMirDiff | the final LIR of 109 programs, with and without the MIR optimizer | the exec runner for correctness; the hashes of BackendOutputTest's reference for the exact code |
| dampfrLirRunDiff | dampfr's functions in dampf's ROM, against clang, with InterruptCheck | gone (batch 3): the values by `codegen/tests/exec.rs`, dampfr's whole ROM of every exec program against clang (the control with Java's LIR checked the exchange, which is gone); InterruptCheck as `runner/interrupts.rs` on dampfr-emu, with the hardware's interrupts for the exec programs with handlers (`exec.rs`) and an interrupt before every instruction for `fixtures/interrupts/` (`interrupt_anywhere.rs`). dampfrLirRawMirRunDiff, run by hand and only reporting, went with its Java side: no test runs dampfr's code from unoptimised MIR now |
| dampfrWeightsDiff, dampfrFrameLayoutDiff | block weights and frames, 105 programs each | WeightsTest, PlaceColouringTest, and the hashes for the exact code |
| dampfrTimingDiff | each function's bounds, 105 programs | Timing in the exec runner (bounds against measured cycles) and `cost-baseline.txt` |
| dampfrRomDiff | ROM and timing report of 117 programs (exec tests and fixtures) | the hashes of the reference; the runner checks the values |
| dampfrExamplesDiff | the 12 examples' ROMs and the files beside them | ExampleCheck in dampfr-emu playing every `check.txt`, and the examples' hashes in the reference |
| dampfrRefusedDiff | the output of `build` and `check` for 1,401 cases, places included | the ported front-end tests for their programs; for the rest of `every-error.txt` and `java-faults.txt` a reference: dampf's output, 5,242 lines and 554,412 bytes with the build folder's paths taken out (36,668 bytes gzipped) |
| dampfrArgumentsDiff | output, exit code and ROM of 40 command lines | a reference of the 40 outputs (small; not measured), or Rust tests of the options |
| dampfrEmuDiff | the end state of every exec ROM in both emulators | gone (batch 2): the single-step suites, the emulator ports (InterruptTest, MappingTest, MultiplierTest, the cycle comparisons) and `emu/tests/registers.rs` for the console around the CPU; the sound fixture `asm_sound` in `codegen/tests/asm_sound.rs`; what the exec programs compute comes with the exec runner |

The numbers of programs are the entries of the known-passing lists, which hold dampfr to dampf. dampfrVersion, dampfrTest and dampfrClippy
do not compare with dampf and stay.

Two gates compile classes of dampf's tests into their Java side, which has to be replaced before those
classes go: dampfrRefusedDiff (RandomProgram, RandomLoopProgram) and dampfrPreprocessDiff (RandomMacros). `dev/dampfr_speed.sh` and `dev/random_soak.sh` take the programs from dampfr's generators;
the first still compiles them with dampf as well, unless `JAVA=no`.

## What has to come first

**A runner for the Rust tests.** One support module, shared by the exec, random, spelling, style, Schach
and example tests: the PC reference (clang, UBSan at -O0, values at -O1, batches), the globals of a program
and their labels, a run in dampfr-emu to `$21FB`, and the timing check. It is `codegen/tests/runner` (a test
file takes it with `mod runner;`); the globals and the PC side are there since batch 3. The PC side needs
clang, which CI's Linux job has; the warning test needs gcc.

**dampfr-emu.** It already models everything dampf's emulator models (neither has a PPU, DMA copying or
the DSP's sound). `peek` and `sram()` came with the decision on HiROM; the hook before every instruction,
with interrupts (`Snes::run_with`, Java's `run(limit, StepListener)`), `scanline()` and `vblanks()` came
with batch 2. The timing checks and the interrupt check of the runner (batch 3) use the hook too; it may
take an interrupt itself. It lacks:
- ExampleCheck, the player of `check.txt` (pads, the `$21FC`/`$21FD` protocol, the checksums per tick,
  budgets), with SoundLog, the upload hash and the APU's message hook;
- a listener for the debug ports `$21FA` to `$21FF` (it only knows `$21FB`);
- the tools ExampleBench, ExampleProfile and RomDiff.

**dampfr-mir.** Nothing: the optimizer without inlining, the verifier after every pass, the hook in the
interpreter that sees every value, `Ranges.checker` on it, the check for an access outside its object and the
pass limit's last application came with batch 4.

**dampfr-asm.** LVerifier (164 lines of Java), if open question 2 says so.

**Files dampfr reads from dampf's folder.** dampfr builds dampf's headers (`dampf.h`, `stdint.h`,
`string.h`) and its runtime (`runtime.s`) into its program with `include_str!` from
`compiler/dampf/src/main/resources`. The gates and the ports read `compiler/dampf/src/test/resources`
(`exec/`, `spelling/`, `style/`, `warnings/`, `rachael/`, the two stored files) and `src/test/c`. All of
these move into dampfr's tree, or a folder of the kit's, before `compiler/dampf` is deleted.

## Before dampf can be deleted

Moving the compiler's tests is not all. These still need dampf's Java code and must be settled first:
- The command builds with dampf in its own JVM (`Build` calls `dampf.Compiler`). The kit tests that build a
  game (ExamplesTest and the classes on it, ProjectTest, DesktopIsolationTest) need dampfr as the command's
  compiler, which `compiler = "dampfr"` already allows (ADR-6HB5FPXW).
- ExampleCheck is a class of dampf's emulator, used by ExamplesTest, DesktopStartOptionsTest, the gates and
  `dev/replay.sh`. MainTest and the command take the version from `dampf.Main`.
- BookSources, behind `stampBook` and `checkBook`, and AdrTest are Java in dampf's test folder. The release
  steps need the first.
- The kit's Rachael tests and their files (`src/test/c`, `src/test/resources/rachael`, about 174 KB) live in
  dampf's folder.

## Open questions for the review

The user accepted the proposals of questions 1 to 5 and 7 when approving this plan (2026-12-15). Each is
written down as a record in the pull request that acts on it; question 1 is a record that supersedes
ADR-6F0R6FT6, in the batch that drops the naive code generator's comparison, and question 3 is
ADR-6HGKHPAH, in the pull request that ports the object check. Question 6 was decided later:
dampfr-emu drops HiROM (ADR-6HBXCFGN).

1. **The naive code generator.** Decided: dropped (ADR-6HFM8VQA). dampfr has neither the naive code generator nor the block layout from a
   profile (`--backend`, `--block-counts` are refused by name). ExecutionTest and RandomProgramTest build
   every program with the naive one as an independent second ROM (ADR-6F0R6FT6). Porting it means 1,746 lines
   of Java (`NaiveCodeGen`); dropping it leaves clang and the MIR interpreter as the
   references, and needs a record that supersedes ADR-6F0R6FT6. Proposal: drop it, because clang already
   is the reference for every value and the MIR interpreter isolates the passes.
2. **LVerifier.** dampf checks the LIR of every function after the code generator; dampfr does not. Four
   tests of LirTest need it, and HighByteZeroTest and WidthsTest assert it. Proposal: port it, it is small
   and guards every compile.
3. **The object check and the ranges checker in the MIR interpreter.** Decided: both ported (ADR-6HGKHPAH).
   Without them the MIR runs of the exec and random tests check less than dampf's do. Proposal: port both.
4. **The exact code.** The gates hold dampfr to dampf's exact code, byte for byte. Once dampf is gone, a
   stored reference can hold dampfr to its own code of the day the switch is made (BackendOutputTest's
   hashes, about 15 KB), so a change to the generated code shows in review. Proposal: yes, with an update
   switch, as `backend-output.txt` has today.
5. **ca65 and ld65.** BackendOutputTest checks dampf's assembler and linker against ca65 and ld65.
   dampfr's are the only ones it has, and dampfrRomDiff already showed they give dampf's ROMs. Proposal:
   keep the comparison as long as cc65 is in CI, since it is the only independent check of the assembler.
6. **HiROM.** MappingTest has a HiROM case from the time of the Calypsi benchmark, which is no longer used.
   Keep HiROM in dampfr-emu, or drop it? Decided: dropped, with MappingTest's port (ADR-6HBXCFGN). It comes
   back with the compiler's ROM layout if a game ever needs functions or constant objects over 32 KB.
7. **What stays Java until the command is Rust.** The command's own tests are kit. Either the command builds
   with dampfr and calls ExampleCheck in Rust before dampf goes, or `dampf.emu` and the tools stay as a
   small Java project until the command is rewritten. Answered by the order of
   [the command plan](command-in-rust.md#the-order-of-the-pull-requests): the command builds with dampfr
   only from its switch to Rust (step 7), which comes before batch 10. If batch 10 is ready first, one small
   pull request decouples the Java command from dampf.

## The order of the port pull requests

Each batch makes sense alone and leaves the build green; a gate is removed in the batch that replaces it.

1. **The small unit tests that need nothing new.** The mir passes (AbsDiff, ByteLoads, Collapse, CompareSum,
   ConstLoads, DeadLoops, IndexParams, Inline, Narrow, RangeChecks, Schedule, Simplify, SplitWords,
   StrengthReduce, and the additions to Hints, PointerRemat, Reachable, Returns, SinkCompares, Licm); the
   LIR and backend cases (ByteLoops, DeadStores, LOperand, Peephole, RedundantLoads, RegContents,
   PlaceColouring, RegisterChoice, SwitchTable's plans, Timing, VariableBanks, Weights, Cycles65816,
   Linker, SnesTarget); the front end (AllErrors, AstBuilder, Constexpr, ParserTest, PlainChar,
   PreprocessorTest, PreprocessTest, ConfigFile, LibraryDefines, Budget's gap). Several pull requests by
   crate. They raise the coverage of dampfr's own tests, mir's first (64.1 %). The first of them adds
   `dampfrOwnCoverage`, the floors below which no crate's own coverage may fall (ADR-6HBRXJ9A); each pull
   request after it raises the floor of its crate to what it reached.
2. **dampfr-emu's API and its tests.** The instruction hook, scanline and vblank count; InterruptTest,
   MultiplierTest, CycleTableAgainstEmulator, MasterCyclesAgainstEmulator; the download of the
   single-step suites; then dampfrEmuDiff goes (done; the console's registers in `emu/tests/registers.rs`). MappingTest and `peek` came earlier, with the decision on HiROM
   (ADR-6HBXCFGN).
3. **The runner and the execution tests.** The PC reference with PcReferenceTest's tests, the globals, the run;
   ExecutionTest's MIR ROM against clang, ConstAddressTest, Timing, and InterruptCheck on dampfr-emu; then
   dampfrLirRunDiff goes (done). Most later batches build on this one.
4. **The checks in the MIR interpreter** (done). The exec runner's MIR half, and dampfrMirRunDiff went; the
   value hook, the ranges checker, Ranges, Induction and CountedLoops' fixed cases, and dampfrMirAnalysisDiff
   went; the object check (ADR-6HGKHPAH), ObjectBounds, PassLimit, HoistedLoad; the verifier after every pass,
   Gvn, PointerParams and MirText's round trip of every exec program, and dampfrMirTextDiff and
   dampfrMirOptDiff went. CountedLoops' random loops wait for batch 5, MirText's examples for batch 8.
5. **The random programs.** `java.util.Random` (`dampfr_frontend::java_random`) and CountedLoops' random loops
   (done). The four generators, held to dampf's programs by a fixture of hashes (ADR-6HH0NE0Y), RandomReference
   and RandomProgramTest as `codegen/tests/random.rs` (done). RandomMacros' generator, held to dampf's programs
   the same way, RandomSoak as `random.rs` with a count, and the two scripts on dampfr's generators (done).
   dampfrRefusedDiff keeps compiling Java's generators 1 and 2: it runs dampf on their programs, and goes in
   batch 9.
6. **The preprocessor against clang.** OracleTest and RandomMacrosTest (done), and `cases.txt` held to a
   record of dampf's output (done, ADR-6HK7SJB9); then dampfrPreprocessDiff goes.
7. **Timing and the code's speed.** SpellingTest, StyleGuideTest, DebugCallsTest, LibCostTest, the
   front-end cases that need gcc (ConversionWarningTest), IrqWindowTest, InterruptContextsTest's emulator part,
   AsmDeclarationTest, InlinedOuterLoop, InlinedWithoutCode, MultiplyByConstant, SwitchTable's program, SramTest.
8. **ExampleCheck in dampfr-emu.** The player, SoundLog, the port listener; ExampleCheckMainTest,
   ReferenceFunctionsTest, ExamplesTimingTest, SchachTest, ExampleBenchTest; then dampfrExamplesDiff goes.
   The kit's tests on ExampleCheck move to `cli/tests/` after it (step 9 of
   [the command plan](command-in-rust.md#the-order-of-the-pull-requests)).
9. **The references.** Recorded while dampf is still there: the hashes and `cost-baseline.txt`
   (BackendOutputTest), the refused programs' output, the argument cases. Then
   dampfrRomDiff, dampfrLirDiff and the other code gates, dampfrRefusedDiff and dampfrArgumentsDiff go.
10. **Moving the files out of `compiler/dampf`**, the kit's tests that live there, BookSources and AdrTest
    into `xtask` (AdrTest with `.rs` files), then deleting dampf. It waits for two steps of
    [the command plan](command-in-rust.md#the-order-of-the-pull-requests): `dampf mir`, `bench` and
    `profile` in dampfr (step 10), and the switch to the Rust command (step 7), since it deletes the jar the
    Java command builds with.

Batches 1 and 2 can run in parallel with each other; 4 to 8 all wait for 3.
