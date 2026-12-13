# rust-driver: `rust-codegen build`, the command line of `dampf build`

All counts are for the **optimised** pipeline (`build` has no other).

## What there is now

`rust-codegen build @NAME.args -o out.sfc` takes the argument file that `superdevkit build snes`
writes and makes the ROM, with the files dampf writes beside it. All 12
examples compile. 7 of the 12 ROMs are dampf's byte for byte.

| Part | Port of |
|---|---|
| `rust/src/front_end.rs` | `Compiler.frontEnd`: every file preprocessed, parsed and checked, then one program |
| `rust/src/calls.rs` | the recursion check of `check.CallGraph` |
| `rust-codegen/src/driver/argument_file.rs` | `ConfigFile` |
| `rust-codegen/src/driver/arguments.rs` | the options of `Main` for `build` |
| `rust-codegen/src/driver/compiler.rs` | `Compiler.compile`, the steps from the program to its assembly |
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

## The comparison

`rustExamplesDiff` (in `check`) builds every example with both compilers from one argument file.

| Example | ROM | `check.txt` with both ROMs |
|---|---|---|
| hello, mandelbrot, mandelbrot_handrolled, metasprite, mode7, music, steinschlag | identical | (the same ROM) |
| catchme | only the code of functions differs | 1500 ticks the same |
| ertuep | only the code of functions differs | 13,400 ticks the same |
| gruft | only the code of functions differs | 1500 ticks the same |
| modes | only the code of functions differs | 420 ticks the same |
| schach | only the code of functions differs | 9376 ticks the same |

"The same" is the checksum of the game's state after every tick, and what the sound driver got. The
speed is the same too: at most 0.003 frames per tick apart (gruft: dampf 1.302, Rust 1.299).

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

- **Plain C types.** dampf refuses `int`, `short` and the like outside `int main(void)`; Rust's parser
  takes them. It also takes an unused parameter, and `sizeof` of a type whose size differs on the PC;
  both are errors in dampf.
- **Errors of a file.** Rust's parser stops at the first error of a file, dampf goes on in the same
  file. Both go on to the next file.
- **Warnings** of the front end (a constant that does not fit its type, an unused variable) are not
  ported.
- **A struct that one file leaves incomplete** (`struct s; void f(struct s *);`) and another defines is
  one type to Rust, as in C. dampf refuses the second declaration of `f`.
- **A program with an interrupt handler or an assembly function** is refused with exit 3: these are
  #242 and #239.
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
