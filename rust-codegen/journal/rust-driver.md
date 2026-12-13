# rust-driver: `rust-codegen build`, the command line of `dampf build`

All counts are for the **optimised** pipeline (`build` has no other).

## What there is now

`rust-codegen build @NAME.args -o out.sfc` takes the argument file that `superdevkit build snes`
writes and makes the ROM, with the files dampf writes beside it. All 12
examples compile, and all 12 ROMs are dampf's byte for byte.

| Part | Port of |
|---|---|
| `rust/src/front_end.rs` | `Compiler.frontEnd`: every file preprocessed, parsed and checked, then one program |
| `rust/src/calls.rs` | the recursion check of `check.CallGraph` |
| `rust-codegen/src/driver/argument_file.rs` | `ConfigFile` |
| `rust-codegen/src/driver/arguments.rs` | the options of `Main` for `build` |
| `rust-codegen/src/driver/compiler.rs` | the start of `Compiler.compile`: the files to one program |
| `rust-codegen/src/program.rs` | the middle of it, from the program to its assembly; `compile` and `lir-dump` use it too |
| `rust-codegen/src/driver/output.rs`, `rom::build_image` | `RomBuilder.buildNative` and `setSram` |
| `rust-codegen/src/asm/dbg_writer.rs` | `asm.DbgWriter` |
| `rust-codegen/src/codegen/debug_info.rs` | the source files in `MirCodeGen.prelude` and `sourceLine` |

## Several source files

A file's own are its typedefs, struct and enum tags, enumerators and `static` names. Functions and
variables are the program's, in the order the files declare them first, which is their order in the
ROM and in RAM.

- The parser's tables of functions and globals are keyed by label now, not by name: the second file's
  `static int32_t count` is `_g_count_2`, as in dampf. The functions were found by name before.
- Rust's struct type holds only a name. Two files with different structs of one tag would be mixed up,
  so the second one is called `tag#2` inside the compiler (`ast::TWIN`, never shown). Whether two
  structs differ is known only at the closing brace, after uses of the incomplete type, so the
  program is then parsed once more with the new name. Two enums of one tag are told apart at once.
- The checks between files have dampf's messages: the same name defined twice, types that do not
  match, something called or declared `extern` that no file defines, recursion across files.

## The merge of #239, #241, #240 and #242

This branch took in the four open pull requests, in that order, and `build` uses what they brought:
functions in assembly (`DAMPF_ASM`) and interrupt handlers (`DAMPF_INTERRUPT`), which it refused before.

`compile`, `lir-dump` and `build` each had the steps from a checked program to its assembly. With
handlers a step left out gives wrong code without an error, so the steps are in one place now,
`src/program.rs`: the copies of shared functions for each interrupt, what the program starts from
(the entry, the handlers, the assembly functions and what they name), and the contexts for the code
generator. The interrupts with a handler go on to the ROM, whose vectors need them.

What was checked on the merged code, because it fails silently:

- **The path of `build`.** Programs of two files, compared with dampf by hand: an NMI and an IRQ
  handler in different files, a `static` function of the same name in both files, of which each
  handler gets its own file's copy, a handler beside an assembly function, FastROM and SlowROM.
  ROM and assembly were the same each time. The files an assembly function names are looked for next to
  the source that defines it, also with several files.
- **The handlers as roots.** Without them their code would be missing; the same programs show it.
- **`InterruptCheck`** runs in `rustLirRunDiff`. Six faults were put in by hand, one at a time, and each was
  reported: the CPU's multiplier in a handler, the IRQ's code naming the main code's frames, its
  frames without an equate of their own, its page on the NMI's, its page at 0, and its direct page
  register at 0.

`fixtures/refused/handler_reaches_assembly.c` is new: the handler reaches an assembly function through
a C function that the main code calls too. `rustRefusedDiff` asks `compile` and `build`.

## A wrong value in ertuep, found because its ROM differed

After the merges 11 of the 12 ROMs were dampf's. In ertuep one instruction was missing: the `stz` that
sets the counter of a loop to 0 before a `switch` (`_slot`, `objects.c`). The loop started with what was
in memory. All 13,400 ticks of `check.txt` played the same, so only the comparison of the ROMs showed it.

The cause was in `lir/passes/dead_stores.rs`, `sink_once`, and older than the merges. The pass moves a
store that only one way out of a block reads to that way. It decides a whole round first and then
changes the code. Rust put the copies in first and took the old stores out after that, by their index.
A block that got a store and gave one away in the same round had moved by one, so the wrong store was
taken out. Java replaces by object and has no index. Now the stores are taken out first (one per block and
round), and the place of a copy is looked up in the block as it is then. The test is
`a_block_that_gets_a_store_and_gives_one_away_loses_none`; with the old order it fails.

The other passes were read for the same pattern: indexes kept while the list changes. These are all that
insert or remove: in `lir/passes` `peephole`, `redundant_loads`, `known_carry`, `byte_loops`,
`byte_stretches`, `high_byte_zero`, `widths`, `branch_relax`; in `backend` `register_choice`,
`place_colouring`, `visitor_driver`; in `rust-mir` `schedule`, `licm`, `inline`, `compare_sum`, `returns`
and the helpers of `mir.rs` and `cfg.rs`. None has it: they look the place up again after each change, go
from the back, or write the new list once from the old one.

## The comparison

`rustExamplesDiff` (in `check`) builds every example with both compilers from one argument file.

All 12 ROMs are dampf's byte for byte, and `examples-known-passing.txt` has all 12: a difference in any
of them fails the build. Before the merges it was 7 of 12; the code of catchme, ertuep, gruft, modes and
schach differed in some functions.

For an example that is not in the list, the gate checks that only the code of functions differs and plays
`check.txt` with both ROMs: the checksum of the game's state after every tick, and what the sound
driver got. ertuep (above) shows what that cannot find.

The gate was tried with a wrong program: hello from a source where the ball moves by 3 instead of 2.
It named tick 60 and failed.

Where the ROM is the same, so are the assembly, the labels (as a set: dampf writes the exported ones
in the order of a hash table) and the debug file, but for the time of the assembly files in it.

Besides the gate, about 40 command lines were run through both programs, by hand: wrong and missing
options, argument files with mistakes, `static` names, struct and enum tags that two files share,
errors between files. Every mistake in the arguments gave the same text and exit code, and every
program both compiled the same ROM. The programs they disagree on are in "What differs" below.

## Compile time

Seconds from start to ROM, one build at a time, the better of two runs, on a machine with other work
(load 14 to 28 on 16 cores).

| Example | dampf | Rust |
|---|---|---|
| catchme | 15.8 | 5.2 |
| ertuep | 40.7 | 22.6 |
| gruft | 10.3 | 3.3 |
| hello | 7.1 | 1.4 |
| mandelbrot | 6.3 | 1.2 |
| mandelbrot_handrolled | 6.5 | 1.2 |
| metasprite | 5.4 | 1.3 |
| mode7 | 5.7 | 1.1 |
| modes | 11.1 | 3.8 |
| music | 12.3 | 4.4 |
| schach | 22.3 | 13.4 |
| steinschlag | 19.6 | 9.4 |
| together | 163.1 | 68.3 |

Rust uses one core; dampf, with the JVM's compiler and garbage collector, used 5 to 7 times its
seconds in processor time.

Where Rust's time goes, from 30 samples of the build of catchme: 25 were in the code generator, 19 of
them in the rounds of `backend/register_choice.rs`, 4 in the MIR optimizer. A part of it is
`cycles65816::opcode`, which makes a string for every look-up. Nothing was changed there: the code
generator was not to be touched in this slice.

## What differs from dampf

The first three have been ported since, and the fourth as dampf has it: see
`rust/journal/rust-refusals.md`.

- **Plain C types.** dampf refuses `int`, `short` and the like outside `int main(void)`; Rust's parser
  takes them. It also takes an unused parameter, and `sizeof` of a type whose size differs on the PC;
  both are errors in dampf.
- **Errors of a file.** Rust's parser stops at the first error of a file, dampf goes on in the same
  file. Both go on to the next file.
- **Warnings** of the front end (a constant that does not fit its type, an unused variable) are not
  ported.
- **A struct that one file leaves incomplete** (`struct s; void f(struct s *);`) and another defines is
  one type to Rust, as in C. dampf refuses the second declaration of `f`.
- **An IRQ handler's time.** dampf refuses one whose writes to the PPU may come too late after its wait
  for the horizontal blank (`IrqWindow`). Rust compiles it and says on standard error that nobody
  checked. The same goes for the check of an assembly function against its C body.
- **`--opt-limit`** is refused like `--replace`, `--block-counts`, `--assembler` and `--backend`: Rust's
  optimizer has no limit on its passes. So is `DAMPF_OPT_LIMIT` in the environment.
- **`--headers-dir`** is Rust's own. dampf gets the folder of its headers from its start script, and the
  debug file names it.

## Not in this slice: the timing report and the budgets

`.timing.txt` is not written, and a program with `DAMPF_BUDGET` gets a warning on standard error that
the budgets were not checked. `backend/timing.rs` has the bounds of a function already, and the code
generator computes them for every function to choose registers. What is missing:

- the bounds handed out of `mir_codegen::emit_module_functions`, with the reason for a function
  without a worst case (`unboundedWhy`);
- the three lines that cost most in each function (`topLines`);
- the parser keeping the number in `[[dampf::budget(n)]]`, which it reads over;
- `writeTiming` and `checkBudgets` of `Compiler`, and for programs with handlers the interrupt windows
  (`IrqWindow`) and the times of the entry stubs.

## Two findings in dampf

Neither was changed here: Java dampf is the reference.

- **Two `static` assembly functions of one name in two files.** `AsmFunctions.collect` keeps them by name,
  so only the last one is used, and for the other the C body is compiled, without a message. The values are
  right, but the assembly is not used. Rust uses both, so the ROMs differ.
- **`DeadStores.sinkOnce` can lose a store** where a block without a label begins with a store that moves
  away in the same round as another one comes in: both are entered for the same item, and the second entry
  replaces the first. Shown with LIR written by hand (the test above, without the label). No C program is
  known that gets there: the pass runs before the branches are shortened, when the blocks after a branch
  have labels, and in the 101 tests and 12 examples the code of dampf and Rust is the same. Rust keeps
  both stores.
