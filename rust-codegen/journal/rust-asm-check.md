# rust-asm-check: assembly against its C body, `--replace`, `--opt-limit`

## The check

`dampf.emu.AsmCheck` is `src/asm_check/`, `Compiler.checkAsm` is `src/asm_check/of_program.rs`. It runs
last, after the ROM is written, as in Java: a refused program leaves its ROM behind in both. The inputs
come from a copy of `java.util.Random`, so that the first input that fails, and with it the message, is
the same one.

It needs an emulator. `rust-emu` had about 40 instructions and no SNES around the CPU, so it was finished
first. The state it must reproduce is everything the check looks at: memory, A and X, and the master
cycles of each call, which must lie in the bounds of the assembly's analysis.

| Compared | Result |
|---|---|
| SingleStepTests, native mode, `~/.cache/dampf/65816-tests` | 95,600 tests, all pass, with their cycles |
| dampf's ROMs of the exec tests, run to the end in both emulators (`rustEmuDiff`) | all the same: clock, cycles, accesses, interrupts, registers, RAM |
| the command lines of `fixtures/arguments/cases.txt` (`rustArgumentsDiff`) | all the same: output, exit code, ROM |
| 600 files made from the assembly of that folder by changing one or two lines | all the same message; 245 differ from the C body, 199 pass, the analysis refuses 156 |

## The pass limit

Java counts an application where a pass says that it changed something, and where the code generator puts
a place in a register or coalesces two. Rust's passes return the same answer, so the count could be ported
as it is (`rust-mir/src/pass_limit.rs`). One thing had to move: Java runs the four LIR passes before the
widths over all functions, in the module's order, before it takes the functions callees first. Rust did
everything for one function at a time. `mir_codegen.rs` now has `place` and `Unfinished` for the two halves.

Both compilers built 106 programs (exec tests and fixtures) with the limits 0, 1, 2, 3, 5, 8, 13, 21, 34,
55, 89, 144, 233, 377, 610, 987, 1597 and 2584. That is a stronger comparison than `rustRomDiff`: it looks
at the code between the passes as well. Of the 1,908 pairs, all named the same last application, and three
ROMs differed. Both causes were mistakes in Rust which the later passes normally repair:

- **The liveness of `FrameLayout`.** A load or store reads the base and the index of its address. Rust
  walked the pointer's operands instead. Where the pointer has a place of its own, that misses the index,
  which then shared its place with another value before the places are coloured.
- **An index that is a constant** was never among those that prefer Y. In Java a `Value.Const` is a
  record, so a set finds it by its value; Rust's `ValueKey` has no constants.

With both repaired, every ROM is the same, also with the limits 4, 6, 10, 17, 27, 44, 70, 110, 180, 300, 500
and 800, which had no part in finding them. `switch_table` is too large for a bank at the low limits, and
both refuse it, in other words: `the code of _big is 37270 bytes` in Java, `C_big is 37270 bytes` in Rust.

With a limit Java turns a missed budget, or register writes of an IRQ handler that come too late, into a
warning, because the passes that prove a loop's bound may not have run. Rust does so too (`timing_report.rs`).

## Where Rust differs on purpose

- **A function that starts the sound processor.** Java runs the SPC700, `rust-emu` has none. Such a
  function is "not ported" (exit 3), not passed over in silence.
- **`--replace` without `=`** ends Java with an `ArrayIndexOutOfBoundsException`. Rust says how the option
  is written, exit 2.
- **Two static functions of one name**, below.

## A flaw of Java dampf: two static assembly functions of one name

Not fixed here; this is what a fix can start from.

`a.c`:

```c
#include <dampf.h>
#include <stdint.h>
uint16_t from_a;
static uint16_t step(uint16_t x) DAMPF_ASM("a.s") { return (uint16_t)(x + 1); }
void run_a(void) { from_a = step(from_a); }
```

`b.c`:

```c
#include <dampf.h>
#include <stdint.h>
void run_a(void);
uint16_t from_b;
static uint16_t step(uint16_t x) DAMPF_ASM("b.s") { return (uint16_t)(x + 2); }
void test_main(void) { run_a(); from_b = step(from_b); }
```

`a.s`, wrong on purpose (it adds 99):

```text
        .p816
        .smart  off
        .a16
        .i16
        .importzp _step__x
        .export _step
        .segment "C_step"
.proc _step
        lda     z:_step__x
        clc
        adc     #99
        rtl
.endproc
```

`b.s` is the same with `_step_2` for `_step`, the label of the second function, and `adc #2`.

1. `dampf build --entry test_main -o x.sfc a.c b.c` writes the ROM with exit 0. The code of `a.s` is not in
   it: the first `step` is compiled from its C body, and nothing says that its assembly was neither used
   nor checked. Rust refuses the program, because `a.s` does not compute what the C body does.
2. With both functions correct and in one file, `both.s`, named by both `DAMPF_ASM`, dampf ends with the
   exception `the symbol '_step_2' is not defined`. Rust builds it.

The cause is the map of `AsmFunctions.collect`, whose key is the C name (`out.put(f.name(), ...)`): the
second function replaces the first. `Compiler.checkAsm` looks functions up by that name as well. With the
label as the key both programs should come out right.
