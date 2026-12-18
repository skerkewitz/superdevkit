<!-- GENERATED from doc-specs/inside/optimizations.spec.md by /docs-gen. Do not edit; change the spec or its sources. -->

# Optimizations

The game logic of [Blubber Blasen](/glossary#blubber-blasen) has a budget: in its busiest scene
it may use at most 60 % of an NTSC [frame](/glossary#frame), about 0.6 frames per
[tick](/glossary#tick). A frame is 357,368 [master clocks](/glossary#master-clock) (the SNES's
21.477 MHz clock), and the work in the [vertical blank](/glossary#vertical-blank) and a safety
margin come off that; how many CPU cycles that leaves is on [Exact timing](/inside/timing).

Since 2026-11-19 dampf is measured on the examples of the [dev kit](/glossary#dev-kit), such
as Er-Tüp, Schach and Mandelbrot: `dev/bench_examples.sh` gives the work per tick of each, in
master clocks without the main loop's waiting, and compares a change with a baseline on all of
them. dampf's own [naive code generator](/glossary#naive-code-generator) does 3.0 times the
work of the code from MIR on the geometric mean of all seven examples, from 1.26 times for
Mandelbrot, whose time went to the runtime's 32-bit multiplication, to 6.4 times for Er-Tüp.
These figures were measured on 2026-11-20, before the runtime's multiplication moved to the
CPU's multiplier; the current figures of each example are under
[The measurements](#the-measurements).

Before that, every step was measured on the game's benchmark, which ran the same game code with
a fixed input for 3,610 ticks and measured every tick. Most figures on this page are from
*play*, the ticks in which the game is played, as opposed to the title screen, the story and
the round intro. In its last run, during play, the code dampf generated took 0.79 frames per
tick (worst tick 1.42) with [FastROM](/glossary#fastrom-and-slowrom), which is the default: the
ROM read at 3.58 MHz instead of 2.68 MHz. These figures were measured on 2026-11-18. The naive
code generator took 4.37 frames per tick (worst 7.26) for the same code, also FastROM, about 5.5
times as long. dampf was still about 1.3 times away from the budget. This page explains, pass by
pass, where that speed comes from.

The game's figures below come from different times and in two units. Until FastROM came, every
step was measured at SlowROM speed, in frames per tick; dampf's code from MIR took 1.31 (worst
2.25) then. FastROM took play from 1.31 to 1.10 frames per tick, and every step after it is
FastROM. So a step's figure in frames per tick is SlowROM down to 1.31 and FastROM from 1.10 on.
The steps of 2026-11-18 were measured in master clocks per tick, all with FastROM; the few
master-clock figures from before them say so where they appear. The steps from 2026-11-19 on
were measured on the examples, as a change in percent of their work per tick against the code
before.

Since 2026-11-27 the game is measured once more, the way the examples are: dampf 0.10.1 built a
copy of it on the kit's [console API](/glossary#console-api), and two scripted inputs played it
in dampf's emulator. During play, its work took 0.594 frames per tick on average (busiest tick
1.48), and 0.932 (busiest 2.11) with the [CPU partner](/glossary#cpu-partner), the game's
computer-controlled second player. These figures are not comparable with the benchmark's: the
game's code has changed since, nothing is stubbed out, and the inputs differ. The steps of
2026-11-28 were measured on this copy, in master clocks per tick.

## Why the 65816 needs a different optimizer

The 65816 runs its accumulator and its index registers either 8 or 16 bits wide, and the width
is processor state: the [`M` and `X` flags](/glossary#m-and-x-flags), set with `REP` and `SEP`.
The same `LDA` loads one byte or two depending on the mode
([8-bit and 16-bit mode](/glossary#_8-bit-and-16-bit-mode)), and switching costs cycles. A
32-bit value needs two 16-bit operations for everything; an i32 operation costs about twice an
i16 one.

There are few registers: one accumulator A, where all arithmetic happens, and the index
registers X and Y. The [direct page](/glossary#direct-page) takes the place of a register file:
a 256-byte window that one-byte addresses reach, where a load or store costs 4 cycles instead of
5 and a pointer can be used as `[place],y` without copying it first. For dampf, "register
allocation" therefore mostly means storing and loading less. The CPU has no multiply
instruction either, only an 8 x 8 multiplier beside it, whose product is there after 8 CPU
cycles: dampf's [runtime](/glossary#runtime) adds up byte products, 108 cycles for a 16-bit
multiplication and 398 to 400 for a 32-bit one.

C makes this worse. After the integer promotions, C computes in 32-bit `int`, even where every
operand is a `uint8_t`. dampf must match gcc on x86-64 bit for bit, so it cannot drop the wide
arithmetic until it has shown that the narrow result is the same. The code generator from
[MIR](/glossary#mir), before any pass, computes in 32 bits everywhere the C source does: it took
18.93 frames per tick during play, 3.7 times slower than the naive code generator, which
already narrows to 16 bits from the operand types. Most of what follows exists to undo the
promotions and to keep values out of RAM.

## The passes on MIR

Each [pass](/glossary#pass) reads MIR, dampf's intermediate form in [SSA](/glossary#ssa) form,
and writes better MIR. `dampf.mir.Optimizer` runs them on every function in a fixed order,
round after round, until a round changes nothing (at most 20 rounds). It then gives parameters
the ranges their arguments have at every call and, if that narrowed any, runs the rounds again.
Then it inlines small functions, running the rounds on a function as soon as something was
inlined into it, compresses pointer parameters
([pointer compression](/glossary#pointer-compression)) and turns index parameters into the
offsets they stand for. From then on it folds loads from constant objects (`ConstLoads`), once
over every function and after that in every round. If any of these changed anything, it runs
the rounds again, followed by
the pointer parameters and the parameter ranges once more. Then `SplitWords` and after it
`CompareSum` run on each function, and the rounds follow on a function they changed. Last, once
per function, comparisons are copied next to the branches that use them, and the instructions
are scheduled. Every pass is exact: it changes how a value is computed, never the value.

Before the optimizer, `Reachable` drops the functions that neither the
[entry function](/glossary#entry-function), the interrupt handlers nor the functions written in
assembly reach, with the globals only they used: a library's functions that a program does not
call take no ROM and their variables no RAM. It runs before the passes, so a function that is
called keeps its body even where every call is inlined, and the
[timing report](/glossary#timing-report) keeps its entry. After the passes, dampf looks again
for the functions that no call and no assembly reaches any more, because the inliner has copied
them into every caller: the code generator still compiles and times them, so their line in the
timing report and their `DAMPF_BUDGET` stay, but leaves their code out of the ROM. That made the
examples' code 25 % to 35 % smaller, with the same work per tick. A function written in assembly
(`DAMPF_ASM`) is a stand-in in MIR that the passes do not look into: it is never inlined, its
parameters keep their convention, and a call of it counts as writing any memory.

Several passes need to know how a loop counts. One analysis answers that for all of them,
`CountedLoops`: for every loop it finds the counters (a φ of the loop head stepped by one
constant on every way back), the tests that end the loop, and from these how often the head
runs at most and which values each counter takes. It works on the canonical form `Simplify`
writes (a step is always an addition), and it bounds a counter only where the counter reaches
its bound before it could wrap. The value ranges, `Induction`, `DeadLoops` and `Collapse` take
their loops from it, and so do the code generator's loop counters in X and the timing analysis
([Exact timing](/inside/timing)).

With `dampf mir file.c`, dampf prints the MIR as it comes from the lowering, with
`dampf mir -O file.c` after the passes; the examples below are their output.

dampf's catalogue of optimizations, the working document behind this page, names each
optimization with a letter. The letters map to this page as follows:

| Letter | Optimization | Where it is built |
| --- | --- | --- |
| A | Static frames in the direct page | code generator: frames, places shared within a function, values not stored, stores moved onto the ways that read them |
| B | Width analysis (8/16 bit) | `Narrow`, `RangeNarrow`, switches on bytes in 16 bits, 8 bit kept between byte load and byte store, `ByteStretches`, `ByteLoops`, `Widths`, `HighByteZero` |
| C | Inlining and calling convention | `Inline`, arguments in place, returns copied into each path; parameters in registers and tail calls not built |
| D | Data layout (one array per field) | not built |
| E | 8.8 fixed point as byte accesses | `ByteLoads`; `<<8` not built |
| F | Loops | `Induction`, `Licm`, `Collapse`, loop counters in X, `INC`/`DEC` steps, loop rotation, speculative `Licm` for the likely successor (`DAMPF_LIKELY`/`DAMPF_UNLIKELY`); unrolling not built |
| G | Branches | compare and branch, signed comparisons by subtraction, `AbsDiff`, jump threading, `BitSelect`, `RangeChecks`, block layout (also by a profile), short branches, `BRA` |
| H | Standard optimizations | `Simplify`, `ConstLoads`, `Gvn`, `DeadCode`, `DeadLoops`, `SinkCompares`, `IndexParams`; loop-invariant code under F |
| I | Multiply and divide | `StrengthReduce`, multiplication in A (`XBA` for eight shifts), two variables on the CPU's multiplier; the divider and Mode 7's multiplier not built |
| J | Banks and placement | FastROM for all code and constant data, registers at constant addresses |
| K | Peephole | A remembers every place it equals, `INC`/`DEC`, also of a variable or an array element counted by 1 in its memory (`FrameLayout.steps`), `STZ`, no `CMP #0`, `CPX #0` or `CPY #0` where the flags are set, `Peephole`, `KnownCarry` |
| L | `switch` as jump table | `SwitchSelection`, where the table costs fewer cycles than the compares |
| M | Copy and fill with `MVN`/`MVP` or DMA | Partly. A struct copy of 8 bytes and more between addresses whose banks are known is an `MVN`, a block copy without DMA, also out of constant data in ROM (ADR-6GHN6628); `examples/metasprite` 7.5 % faster. `MVP` and DMA copies not built. |
| N | Values in X/Y | loop counters in X, a second index in Y, loop-invariant indexes in Y, an index through a pointer in Y, what A, X and Y hold across blocks, loads as transfers, `RegisterChoice` (also for part of a loop) |

The optimizations not built yet (milestone M12) are on the [Roadmap](/inside/roadmap).

### Simplify

Constants fold, computed with the interpreter's arithmetic so that they mean the same as at run
time. Identities such as `x + 0`, `x & -1` and `x - x` simplify, a branch on a constant becomes
a jump, unreachable blocks go, a φ whose operands are all the same value becomes that value, and
a block that only one block jumps to is merged into it. Jump threading sends a branch to a block
that only jumps straight to the final target, and skips a block that only branches on a φ for
every predecessor that gives the φ a constant: the shape that `a || b` and an inlined function
returning a truth value leave behind.

A `switch` on a `uint8_t`, `int8_t` or `uint16_t` compares 16 bits when every case lies in the
value's range: C widens the value to `int`, and the 32-bit switch compared a high word that is
known to be 0 for every case. A case outside the range keeps the 32 bits, since it could equal
an in-range case in 16 bits (65,545 is 9). Play went from 1.06 to 1.04 frames per tick.

The pass also writes every instruction in one canonical form, so that a later pass has to know
only one spelling. A subtraction of a constant is an addition, `x - 3` is `x + -3`, so a loop
counting down is stepped by an addition like one counting up. A commutative operation has its
constant on the right. A comparison with a constant has the constant on the right and is one of
`eq`, `ne`, `ult`, `uge`, `slt` and `sge`: `x > c` becomes `x >= c + 1`, `x <= c` becomes
`x < c + 1`, an unsigned `x >= 1` is `x != 0`, and one whose outcome the type decides becomes
that constant. The code generator then compares with an immediate operand directly. In the
example under [Inline](#inline), `lives > 0` comes out as `cmp ne i8 %0, 0`.

Two more rules of the canonical form concern arrays. An element of a two-dimensional array,
`t[r][c]`, is one index into `t`, `r * 16 + c` for rows of 16 bytes, instead of a pointer to the
row plus `c`; C keeps a pointer within its object, so the sum fits the offset's type. And
`(x >> k) << k` is `x & -2^k`, so `t[i >> 4][i & 15]` is `t` indexed by `i`. Two addresses in the
same global or frame slot compare as their 16-bit offsets, unsigned, since both lie between 0
and the object's size: `for (p = data; p < data + 100; p++)` no longer compares two 24-bit
pointers in every round.

Together with `Gvn` and an extension of `Narrow` through φs, it took play from 6.12 to 5.17
frames per tick. The canonical comparisons, together with a change in the code generator, took
it from 1.93 to 1.76 frames per tick, and jump threading over constant φs from 1.74 to
1.67 frames per tick. The canonical form for the other operations left the geometric mean of the
examples' work where it was; the two-dimensional arrays as one index took 12.8 % off
Steinschlag, whose cave is `cave[y][x]`, and 1.9 % off the geometric mean.

### RangeChecks

In MIR, `||` is control flow: `x == 2 || x == 3` is a block that branches on `x == 2`, and a
second block that does nothing but branch on `x == 3` to the same target. `RangeChecks` makes
the two one test of an interval, as LLVM's InstCombine does: `(x - 2) <u 2`, the difference
compared unsigned. Where the values are an aligned block of a power of two, as 2 and 3 are, it
writes `(x & ~1) == 2` instead. On the 65816 that is one load and compare instead of a second
block with its own load, compare and often a jump. Longer chains merge step by step, and `!=`
with `&&` is the same with the branches swapped.

```c
#include <stdint.h>

uint8_t floating_count;

void count_floating(uint8_t state) {
    if (state == 2 || state == 3) {
        floating_count++;
    }
}
```

Before the passes, two blocks test `state`:

```
b0_entry:
    %0 = zext i8 %state to i32                  ; floating.c:6
    %1 = cmp eq i32 %0, 2                       ; floating.c:6
    br %1, b1_then, b3_or                       ; floating.c:6
; ...
b3_or:                    ; from b0_entry
    %6 = zext i8 %state to i32                  ; floating.c:6
    %7 = cmp eq i32 %6, 3                       ; floating.c:6
    br %7, b1_then, b2_endif                    ; floating.c:6
```

After them, one mask and one comparison:

```
b0_entry:
    %0 = and i8 %state, -2                      ; floating.c:6
    %1 = cmp eq i8 %0, 2                        ; floating.c:6
    br %1, b1_then, b2_endif                    ; floating.c:6
```

The values 3 and 4 are not an aligned block, so the same test on them comes out as the
difference compared unsigned:

```c
#include <stdint.h>

uint8_t trapped_count;

void count_trapped(uint8_t state) {
    if (state == 3 || state == 4) {
        trapped_count++;
    }
}
```

```
b0_entry:
    %0 = add i8 %state, -3                      ; trapped.c:6
    %1 = cmp ult i8 %0, 2                       ; trapped.c:6
    br %1, b1_then, b2_endif                    ; trapped.c:6
```

Blubber Blasen has this test in `floating()`, which the game's function `separate` asks for
every pair of bubbles; 13 chains merged. The subtraction took play from 324,844 to 324,256
master clocks per tick, the mask later from 309,008 to 306,298: its `#$00FE` also clears the
high byte of the 16-bit load, so the `SEC`, the `SBC` and the byte mask go.

### BitSelect

Game code builds bytes of flags bit by bit: Blubber Blasen's sprite code puts together the
attribute byte of a sprite from one choice of a bit per flag. Each such choice is a branch and a
φ of two constants. When the test is a single bit (`x & M`, with `M` a power of two) and the φ
chooses between one bit `K` and 0, the φ is the masked bit itself, shifted from the place of `M`
to the place of `K`. `(x & M) ? 0 : K` is the same with the bit inverted. The branch then has
nothing left to decide, and `Simplify` removes it.

```c
#include <stdint.h>

#define FLIP_Y 0x04

uint8_t attr_flip_y(uint8_t attr) {
    return (attr & FLIP_Y) ? 0x80u : 0u;
}
```

Before the passes, a branch and a φ:

```
b0_entry:
    %0 = zext i8 %attr to i32                   ; flip.c:6
    %1 = and i32 %0, 4                          ; flip.c:6
    %2 = cmp ne i32 %1, 0                       ; flip.c:6
    br %2, b1_then, b2_else                     ; flip.c:6
b1_then:                    ; from b0_entry
    jump b3_cond                                ; flip.c:6
b2_else:                    ; from b0_entry
    jump b3_cond                                ; flip.c:6
b3_cond:                    ; from b1_then, b2_else
    %3 = phi i32 [b1_then, 128], [b2_else, 0]   ; flip.c:6
```

After them, a mask and a shift:

```
b0_entry:
    %0 = and i8 %attr, 4                        ; flip.c:6
    %1 = shl i8 %0, 5                           ; flip.c:6
    ret i8 %1                                   ; flip.c:6
```

Play went from 1.41 to 1.39 frames per tick.

### AbsDiff

The distance between two positions, `a > b ? a - b : b - a`, is a signed comparison, a branch
and a subtraction on each way. `AbsDiff` makes such a φ one MIR instruction, `abds a, b`, the
absolute difference of signed values (LLVM's name for it), with the difference wrapped to the
type. It finds every relation and either order of the operands, and `v < 0 ? -v : v` as
`abds v, 0`. Where `a` and `b` are equal, both ways give 0, so whether the comparison includes
equality does not matter; in 16 bits both differences wrap as the conversion of the `int` result
to `int16_t` does, so the result matches gcc's bit for bit. The pass works on 16-bit values only,
which [Narrow](#narrow) has made of such code by then. The branch, left with nothing to decide,
goes in `Simplify`.

```c
#include <stdint.h>

int16_t distance_x(int16_t player_x, int16_t enemy_x) {
    return player_x > enemy_x ? player_x - enemy_x : enemy_x - player_x;
}
```

Before the passes, a branch and two subtractions in 32 bits:

```
b0_entry:
    %0 = sext i16 %player_x to i32              ; distance.c:4
    %1 = sext i16 %enemy_x to i32               ; distance.c:4
    %2 = cmp sgt i32 %0, %1                     ; distance.c:4
    br %2, b1_then, b2_else                     ; distance.c:4
; ...
b3_cond:                    ; from b1_then, b2_else
    %9 = phi i32 [b1_then, %5], [b2_else, %8]   ; distance.c:4
```

After them, one instruction:

```
b0_entry:
    %0 = abds i16 %player_x, %enemy_x           ; distance.c:4
    ret i16 %0                                  ; distance.c:4
```

The code generator writes it as one subtraction and a negation where the difference is negative
(see [In the code generator](#in-the-code-generator)). Together with the signed comparisons by
subtraction, it took 0.3 % off the geometric mean of the examples' work (Er-Tüp 0.9 %). In
Blubber Blasen it took a call of `evaluate`, the CPU partner's look-ahead, from 29,409 to 22,581
master clocks on average, and the work per tick 3.0 % down with the CPU partner and 0.8 % solo.

### ByteLoads

Blubber Blasen keeps positions as 8.8 fixed-point values and takes their integer part with
`>> 8` everywhere. A 16-bit load whose uses all shift it right by 8 or more becomes a byte load
of its high byte, the address plus one, widened again; on the 65816 that saves the `XBA` and the
mask the shift costs. Volatile loads stay as they are, because a hardware register may care how
it is read.

```c
#include <stdint.h>

int16_t player_x;

int16_t player_px(void) {
    return player_x >> 8;
}
```

After the passes:

```
    %0 = ptradd @_player_x, i16 1               ; fixed.c:6
    %1 = load i8 %0                             ; fixed.c:6
    %2 = sext i8 %1 to i16                      ; fixed.c:6
    ret i16 %2                                  ; fixed.c:6
```

Play went from 1.49 to 1.48 frames per tick.

A load whose other uses take its low byte becomes two byte loads, one for each half. That is the
shape of a value written to a hardware register in two halves, low byte first, as
`sdevkit_reg_write_twice` of the [console API](/glossary#console-api) does: the 16-bit load was
kept in X while the accumulator switched to 8 bits for the low byte and back for the high one.

```c
#include <stdint.h>

#define BG1HOFS ((volatile uint8_t *)0x210D)

uint16_t scroll_x;

void write_scroll(void) {
    uint16_t v = scroll_x;
    *BG1HOFS = (uint8_t)v;
    *BG1HOFS = v >> 8;
}
```

After the passes, each byte is loaded right before its store, which [Schedule](#schedule) allows
because a store to a register of the [PPU](/glossary#ppu) is no store to memory:

```
b0_entry:
    %0 = inttoptr i32 8461 to ptr               ; halves.c:9
    %1 = load i8 @_scroll_x                     ; halves.c:8
    store volatile i8 %0, %1                    ; halves.c:9
    %2 = ptradd @_scroll_x, i16 1               ; halves.c:8
    %3 = load i8 %2                             ; halves.c:8
    store volatile i8 %0, %3                    ; halves.c:10
```

The console API's register commit went from 2,267 to 2,062 CPU cycles at its worst, and the
examples' work fell by 0.6 % on the geometric mean (Mode 7 3.4 %).

### Narrow

Width narrowing works from the types alone, with rules that are exact for every input. A
truncated sum, product, bit operation or left shift by a constant is computed at the narrow
width, because the low bits of the result depend only on the low bits of the operands.
Operations and comparisons on zero- or sign-extended operands become narrow, casts of casts
collapse, and the narrowing reaches through φs. Pointer offsets become 16 bits, because an
object is at most 32 KB and never crosses a [bank](/glossary#bank).

```c
#include <stdint.h>

uint8_t add_speed(uint8_t x, uint8_t speed) {
    return x + speed;
}
```

Before the passes, the addition is done in 32 bits, as C says:

```
func @_add_speed(i8 %x, i8 %speed) -> i8 {
b0_entry:
    %0 = zext i8 %x to i32                      ; speed.c:4
    %1 = zext i8 %speed to i32                  ; speed.c:4
    %2 = add i32 %0, %1                         ; speed.c:4
    %3 = trunc i32 %2 to i8                     ; speed.c:4
    ret i8 %3                                   ; speed.c:4
}
```

After them, only the low 8 bits are computed, because only they are returned:

```
func @_add_speed(i8 %x, i8 %speed) -> i8 {
b0_entry:
    %0 = add i8 %x, %speed                      ; speed.c:4
    ret i8 %0                                   ; speed.c:4
}
```

From the types alone, play went from 18.93 to 16.08 frames per tick. The 16-bit pointer offsets
brought most: before them, 61 % of the time went into the runtime's 32-bit multiplication, for
the index arithmetic in front of every array access. With them, play took 8.16 frames per tick.

### RangeNarrow

Some values the types cannot narrow. `RangeNarrow` uses the [value ranges](#value-ranges): a
comparison whose outcome the ranges decide becomes a constant, and an i32 operation or
comparison whose operands (and result, where it matters) fit 16 bits is done in 16 bits. Values
that are never negative also get cheaper operations: `ashr`, `sdiv` and `srem` become `lshr`,
`udiv` and `urem`, and a signed comparison becomes unsigned. An i32 operation of this kind whose
operands are never negative narrows straight to the unsigned operation, because `StrengthReduce`,
later in the same round, would give a signed division its correction for negative values.

```c
#include <stdint.h>

uint16_t tile_row(int16_t sy) {
    if (sy < 16) {
        return 0;
    }
    return (sy - 16) >> 3;
}
```

For an arbitrary `int16_t`, `sy - 16` needs 17 bits. Only the branch before it shows that
`sy` is at least 16 there, so `sy - 16` lies in 0..32751. After the passes:

```
b2_endif:                    ; from b0_entry
    %1 = add i16 %sy, -16                       ; row.c:7
    %2 = lshr i16 %1, 3                         ; row.c:7
    ret i16 %2                                  ; row.c:7
```

This is the shape of `level_solid_px`, a hot function of the game: the value ranges took it
from 3,276 to 2,433 master clocks per call, and play from 4.48 to 4.38 frames per tick. The
cheaper operations for values that are never negative took `level_solid_px` from 1,463 to
1,230 master clocks per call and play from 1.76 to 1.74 frames per tick. All four figures are
SlowROM. Narrowing straight to the unsigned operation took `v / 8` on an `int16_t` with
`DAMPF_RANGE(v, 0, 1000)` from 63 to 17 CPU cycles, what the unsigned division costs; no example
divides that way.

### Licm

An instruction whose operands are all defined outside a loop gives the same value in every
round, so `Licm` moves it to the block before the loop, which must jump straight to the loop's
head and be its only way in from outside. Only cheap instructions without side effects move:
arithmetic other than multiplication and division (which call the runtime), shifts by a
constant, casts and pointer additions. Comparisons stay with their branches. And they move only
from blocks that every round passes, so no work moves out of a branch that rarely runs.

A load moves too, when nothing in the loop may write what it reads: a loop's bound in a global,
`i < count`, is loaded once instead of in every round. No store or copy in the loop may overlap
it, by the rule of [Gvn](#gvn), no function the loop calls may write memory, and the load is not
volatile. It must run whenever the loop is entered, in the loop's head, or read a global or a
known place of a frame slot, where one read more than the program does changes nothing.

```c
#include <stdint.h>

uint8_t column[16];

void fill_column(uint8_t tile) {
    for (uint8_t i = 0; i < 16; i++) {
        column[i] = tile + 8;
    }
}
```

After the passes, `tile + 8` is computed once, before the loop:

```
b0_entry:
    %0 = add i8 %tile, 8                        ; column.c:7
    jump b1_for                                 ; column.c:6
b1_for:                    ; from b0_entry, b2_body
    %1 = phi i16 [b0_entry, 0], [b2_body, %4]   ; column.c:7
    %2 = cmp ult i16 %1, 16                     ; column.c:6
    br %2, b2_body, b4_endfor                   ; column.c:6
b2_body:                    ; from b1_for
    %3 = ptradd @_column, i16 %1                ; column.c:7
    store i8 %3, %0                             ; column.c:7
```

The counter `i` is 16 bits wide here, although the C code declares a `uint8_t`: its only reader
was its zero extension, so [Induction](#induction) made it a 16-bit variable.

Play hardly changed (478,185 to 478,018 master clocks per tick, at SlowROM speed); the title
screen went from 0.56 to 0.54 frames per tick. The loads out of loops took 0.2 % off the
geometric mean of the examples' work.

### Induction

In a loop whose counter `i` grows by a constant per round, an affine value of the counter,
`a * i + b`, becomes a variable of its own that grows by `a` times the step: an addition per
round instead of the arithmetic. The value is typically the offset of `array[i]` in an array of
structs, but `(i - 1) * 2` and `r * 16 + c` of a table are affine as well: built from the
counter (or its zero extension) with additions of constants or of values from outside the loop,
multiplications by constants and shifts by constants. The rule is exact modulo 2<sup>16</sup>;
an 8-bit counter must not wrap around on the way back into the loop, which the value ranges have
to show.

```c
#include <stdint.h>

typedef struct {
    int16_t x;
    int16_t y;
    uint8_t state;
    uint8_t timer;
} Bubble;

Bubble bubbles[16];

void bubbles_move(void) {
    for (uint8_t i = 0; i < 16; i++) {
        bubbles[i].x = bubbles[i].x + 1;
    }
}
```

The lowering computes `i * 6` (the size of `Bubble`) in 32 bits, twice:

```
b2_body:                    ; from b1_for
    %3 = zext i8 %0 to i32                      ; bubbles.c:14
    %4 = mul i32 %3, 6                          ; bubbles.c:14
    %5 = ptradd @_bubbles, i32 %4               ; bubbles.c:14
    %6 = zext i8 %0 to i32                      ; bubbles.c:14
    %7 = mul i32 %6, 6                          ; bubbles.c:14
    %8 = ptradd @_bubbles, i32 %7               ; bubbles.c:14
    %9 = load i16 %8                            ; bubbles.c:14
; ...
```

After the passes, the offset is a φ `%0` of its own that starts at 0 and grows by 6; `Gvn` has
merged the two address computations, and `Simplify` the step block into the body. The counter
`i` was only compared with 16 and stepped, so the test moved to the offset and `i` is gone:
`i < 16` became `offset <= 90`, the offset of the last bubble, which the canonical form writes
`offset < 91`:

```
b1_for:                    ; from b0_entry, b2_body
    %0 = phi i16 [b0_entry, 0], [b2_body, %5]   ; bubbles.c:14
    %1 = cmp ult i16 %0, 91                     ; bubbles.c:13
    br %1, b2_body, b4_endfor                   ; bubbles.c:13
b2_body:                    ; from b1_for
    %2 = ptradd @_bubbles, i16 %0               ; bubbles.c:14
    %3 = load i16 %2                            ; bubbles.c:14
    %4 = add i16 %3, 1                          ; bubbles.c:14
    store i16 %2, %4                            ; bubbles.c:14
    %5 = add i16 %0, 6                          ; bubbles.c:14
    jump b1_for                                 ; bubbles.c:13
```

The new φ carries the range of its value, because indexed addressing in the code generator needs
to know that it is never negative. If nothing but such values, the step and one loop test read
the counter, every one of them becomes a variable and the test moves to the first; the move is
exact where the values it compares map into one 16-bit reading without wrapping, which the value
ranges show. A byte counter whose only reader is its zero extension becomes a 16-bit counter
this way, as in the [Licm](#licm) example. Where the counter stays, because something else reads
it, a value with the factor 2 or 4 gets no variable of its own: one or two shifts where it is
read cost less than a second variable carried from round to round.

Two counters with the same start and step are one: a pointer walked beside a counter (`*p++`
with `i++`) becomes such a second counter after [PointerOffsets](#pointeroffsets), and
`Induction` replaces it by the first. A counter that nothing but its step and its loop test
reads gives the test to a sibling that is an affine value of it, and goes: `n != 0` with
`o = 100 - n` becomes `o <= 99`.

The first version, products only, took play from 1.61 to 1.57 frames per tick. Moving the test
to the offset, then only for an 8-bit counter, took play from 1.00 to 0.92 frames per tick. On
the examples, the two counters made one took 0.1 % off the geometric mean of their work, any
affine value as a variable 0.3 % (Er-Tüp 2.0 %), and leaving out the variables for the factors 2
and 4 another 0.1 %.

### PointerOffsets

A pointer φ whose values all point into the same global object or frame slot becomes the
object's address plus a 16-bit offset φ. The 4-byte pointer, its copies and its additions go,
and loads and stores through it index the object with X.

```c
#include <stdint.h>

uint8_t oam[64];

void clear_sprites(void) {
    uint8_t *o = oam;
    for (uint8_t n = 0; n < 16; n++) {
        o[0] = 0;
        o[1] = 240;
        o += 4;
    }
}
```

Before the passes, `o` is a `ptr` φ; after them, it is an `i16` offset into `@_oam`, and the
loop tests it instead of `n`, as under [Induction](#induction):

```
b1_for:                    ; from b0_entry, b2_body
    %0 = phi i16 [b0_entry, 0], [b2_body, %4]   ; sprites.c:6
    %1 = ptradd @_oam, i16 %0                   ; sprites.c:6
    %2 = cmp ult i16 %0, 61                     ; sprites.c:7
; ...
    %4 = add i16 %0, 4                          ; sprites.c:10
```

The code generator writes the two stores as `stz _oam,x` and `sta _oam+1,x`. Together with
`PointerParams`, this took play from 1.56 to 1.54 frames per tick; the indirect accesses in the
game's `build_sprites` fell from 148,000 to 53,000 in the measured play ticks.

### StrengthReduce

Most multiplications in game code are by a constant: the size of a struct. For i32,
`StrengthReduce` writes a multiplication by a constant as shifts and adds, the constant in
non-adjacent form (signed binary digits, at most four of them nonzero). Unsigned division and
remainder by 2<sup>k</sup> become a shift and a mask; signed ones get C's rounding towards zero.
In 8 and 16 bits a multiplication by a constant stays a `mul` in MIR, and the code generator
multiplies in A (see below).

```c
#include <stdint.h>

int32_t scale(int32_t distance) {
    return distance * 12;
}
```

After the passes:

```
    %0 = shl i32 %distance, 2                   ; scale.c:4
    %1 = shl i32 %distance, 4                   ; scale.c:4
    %2 = sub i32 %1, %0                         ; scale.c:4
```

When the pass was built, it reduced multiplications of every width, 8 and 16 bits included;
with that, play went from 8.16 to 6.12 frames per tick, and the share of the runtime's
multiplication in the time from 61 % to 4.5 %. The 8 and 16-bit multiplications moved to the
code generator later, for the reason under [Why it works this way](#why-it-works-this-way).

### Gvn

A pure computation (arithmetic, comparison, cast, `ptradd`) that a dominating one already did
is replaced by it, and it finds `b + a` as `a + b`. A load is reused when nothing in between may
have written its address, and a store forwards its value to later loads; "in between" is
followed through straight-line code. A store kills only what it may overlap: two different
globals or frame slots never overlap, and an address with a variable offset, `t[i]`, stays in its
global or slot, as C's pointers do. A call
kills nothing if the called function writes no memory, which dampf knows because it sees the
[whole program](/glossary#whole-program). Volatile accesses are never reused. Its gain is part of
the 6.12 to 5.17 under [Simplify](#simplify).

A store through a pointer whose target dampf does not know may overlap anything: after it, `Gvn`
forgets every value it had loaded, and [Licm](#licm) keeps loads in the loop. A `restrict`
qualifier or a no-alias [hint](/glossary#hint) could promise more. To see what that could gain at
most, every pointer was treated as `restrict` on 2026-11-25: no example's work fell by more than
0.01 %, and Steinschlag's rose by 0.05 %. Pointer compression and inlining already show where
nearly every pointer points, and the stores left through unknown pointers are not in hot code,
so `restrict` stays rejected and the no-alias hint is not built.

### DeadCode

Instructions whose result nobody needs go. Live are the instructions with an effect (stores,
copies, calls, volatile loads, the ends of blocks) and everything they use, so φs that only feed
each other go too. No separate measurement exists for it.

### DeadLoops

`DeadCode` keeps a loop whose body has gone, because the loop's own branch is an effect. That
is right as long as the loop might not end: gcc keeps a C loop that might run forever, so dampf
may remove only a loop it can prove finite. `DeadLoops` removes a loop with no store, copy, call
or volatile load in it, whose values nobody reads after it, with one way out, and whose head
`CountedLoops` shows to run a bounded number of times. Such loops are what inlining leaves
behind: the kit's debug view registers its boxes through functions that are empty on the SNES,
and a loop over the actors that calls one becomes a loop that only counts.

```c
#include <stdint.h>

static void debug_box(uint8_t actor) {
}

void draw_debug(void) {
    for (uint8_t i = 0; i < 8; i++) {
        debug_box(i);
    }
}
```

After the passes, `draw_debug` is a single `ret`. In Catch Me such a loop had cost 19 cycles in
every tick; removing it took 0.8 % off Catch Me's work, and the other examples' code stayed the
same.

### Collapse

Two loops over the rows of a table that lie one after another become one loop over the table:
the outer loop steps a row's offset by the row's length from a constant, the inner loop walks
the row in steps that divide that length, and nothing else happens per row. The inner loop then
runs to the end of the last row, and the outer loop's test runs once, before the first row.

```c
#include <stdint.h>

uint8_t table[8][16];

void clear_table(void) {
    for (uint8_t r = 0; r < 8; r++) {
        for (uint8_t c = 0; c < 16; c++) {
            table[r][c] = 0;
        }
    }
}
```

After the passes, one loop clears 128 bytes:

```
b5_for:                    ; from b0_entry, b6_body
    %0 = phi i16 [b6_body, %3], [b0_entry, 0]   ; table.c:8
    %1 = cmp ult i16 %0, 128                    ; table.c:7
    br %1, b6_body, b4_endfor                   ; table.c:7
b6_body:                    ; from b5_for
    %2 = ptradd @_table, i16 %0                 ; table.c:8
    store i8 %2, 0                              ; table.c:8
    %3 = add i16 %0, 1                          ; table.c:8
    jump b5_for                                 ; table.c:7
```

The two loops had cost 12 % more than one loop over the same bytes. Of the examples only
Steinschlag changed, by 9 cycles a tick.

### ParamRanges

An integer parameter lies in the join of the ranges its argument has at every call. dampf sees
the whole program, and C functions are only called directly, so the calls in the program are
all there are. Callers are handled before callees, so a caller's own parameter ranges are known
when its arguments are evaluated; a function nobody calls, such as the entry function, keeps
the whole range of each type. The [value ranges](#value-ranges) then start from these ranges.
No separate measurement exists for it.

### Inline

A call costs about 30 cycles besides the work: `JSL` and `RTL`, the arguments copied into the
callee's frame, the result copied back. `Inline` copies functions of at most 60 MIR
instructions, and functions with a single call site of at most 150, into their callers, as long
as a caller stays below 1,500. A function whose single call lies in a loop of its caller, and
that has no loop of its own, is inlined up to 600 instructions, because that call is paid in
every round. It works bottom-up, leaves first; the call graph has no cycles, because the subset
has no recursion. A function that something was inlined into goes through the rounds of passes
before its own callers decide, so its size is that of the simplified body, as in LLVM's inliner.
Then the passes run again and see both sides of the call.

```c
#include <stdint.h>

uint8_t lives;
uint8_t game_over;

static uint8_t is_dead(uint8_t n) {
    return n == 0;
}

void lose_life(void) {
    if (lives > 0) {
        lives = lives - 1;
    }
    if (is_dead(lives)) {
        game_over = 1;
    }
}
```

Before the passes, `lose_life` calls `is_dead` and tests its truth value. After them, the
callee's comparison is the caller's branch, and the second load of `lives` in the `then` block
is gone:

```
b0_entry:
    %0 = load i8 @_lives                        ; inline.c:11
    %1 = cmp ne i8 %0, 0                        ; inline.c:11
    br %1, b1_then, b2_endif                    ; inline.c:11
b1_then:                    ; from b0_entry
    %2 = add i8 %0, -1                          ; inline.c:12
    store i8 @_lives, %2                        ; inline.c:12
    jump b2_endif                               ; inline.c:11
b2_endif:                    ; from b0_entry, b1_then
    %3 = load i8 @_lives                        ; inline.c:14
    %4 = cmp eq i8 %3, 0                        ; inline.c:7
    br %4, b3_then, b4_endif                    ; inline.c:14
```

Inlining came together with three smaller changes (casts that only copy bytes get no code,
fewer byte masks, jump threading); together they took
play from 2.72 to 2.55 frames per tick. The frames of the whole game grew from 214 to 410
bytes.

Measuring sizes on the simplified bodies took play from 306,298 to 301,962 master clocks per
tick: `ground_px`, a small function of the game, 29 instructions once simplified, had counted
as more than the old limit of 30 and is now inlined at all its 58 call sites. Raising that
limit from 30 to 60 took play to 290,433 master clocks per tick, and the game's code from
99,925 to 113,859 bytes. At 80, the benchmark no longer matched the PC build: the larger
inlining exposed a function the code generator got wrong. That bug was found and fixed on
2026-11-19; the limit stays at 60, and a larger one was not measured on the game again.

On the examples, no pair of limits was best for all of them: 600 for every function with a
single call site made Steinschlag 14 % faster but Er-Tüp and Mandelbrot slower, and 40 made
every example slower. What Steinschlag gained was one call in every round of a loop, for every
cell of its cave; the limit of 600 for a call in a loop took 15.8 % off Steinschlag and 2.5 % off
the geometric mean of the examples.

### PointerParams

A pointer parameter that every call fills with a pointer into the same global object becomes a
16-bit offset into that object. The callee adds the object's address back at its start, so
indexed addressing applies there, and the callers pass two bytes instead of four. Callers are
handled before callees, and the pass runs once more after the rounds that follow it, because
pointers that became offsets in callers may reach more callees. Its gain is counted with
[PointerOffsets](#pointeroffsets).

### IndexParams

A function too large to inline that takes the indexes of two array elements as bytes, such as a
pair function `pair(i, j)` over an array of 23-byte structs, multiplied both by 23 in every call,
although the caller's loop steps that offset already. `IndexParams` makes such a parameter the
16-bit product, where the function uses it only as an index into an array of structs (`zext`,
then `mul` by the struct's size), or compares it unsigned with a constant or with another
parameter scaled alike. The callers multiply instead, and in the loop value numbering finds the
stepped offset. Like `PointerParams` it needs every call, so the entry function is left alone.

The kit has a benchmark of its own for this case, the pair loops (`exec/pair_loops.c`): a
counted pair loop or a list sorted by x, over an array of 23-byte structs or one array per field.
`IndexParams` took 19.3 % off its counted loop over the struct array. The examples stayed the
same: none passes an index into an array of structs to a function that is not inlined.

### ConstLoads

A load from a `const` global or static local with an initializer, at a constant place within it,
is the value of the initializer there: `tab[3]`, a field of `things[1]`, or `grid[r][c]` once
inlining has made `r` and `c` constants. gcc folds the same loads: C forbids a store to such an
object, and it lies in ROM. `ConstLoads` takes loads of 8, 16 and 32 bits, with the bytes laid
out as the interpreter lays them out, and leaves alone a volatile load, a place outside the
object, bytes that hold an address and a load of a pointer.

```c
#include <stdint.h>

static const uint8_t speed_of_level[4] = {2, 3, 4, 6};

uint8_t level_speed(uint8_t level) {
    return speed_of_level[level];
}

uint8_t start_speed(void) {
    return level_speed(1);
}
```

Before the passes, `start_speed` calls `level_speed`, which loads the element. After them, the
call is inlined and the load folded:

```
b0_entry:
    ret i8 3                                    ; speeds.c:10
```

The pass runs only from inlining on. Run from the start, it made a callee small enough to be
inlined, which changed what else was inlined, and Blubber Blasen did 0.05 % more work. The
examples' work stayed the same to the master clock, and their code got 37 bytes smaller.

### SplitWords

An AND, OR or XOR never carries from one half of a value to the other, so `hash ^= key` on two
`uint32_t` is two independent 16-bit operations, in the width the 65816 works in. `SplitWords`
makes a 32-bit value two `i16` values where it is a load that is not volatile, an AND, OR or
XOR, or a φ, where its operands are such values, constants or zero extensions of 16-bit values,
and where everything that reads it can take the halves: a store, another such value, a
truncation, `lshr` by 16, or a test for equality. A test `x != 0` becomes `(lo | hi) != 0`, and
`x == y` compares `(xl ^ yl) | (xh ^ yh)` with 0. Any other reader, such as an addition, an
ordered comparison or a call, keeps the whole web of values as it is, so a value is never put
together again.

```c
#include <stdint.h>

uint32_t hash;
uint32_t key;

void mix_key(void) {
    hash ^= key;
}
```

Before the passes, one 32-bit operation:

```
b0_entry:
    %0 = load i32 @_hash                        ; hash.c:7
    %1 = load i32 @_key                         ; hash.c:7
    %2 = xor i32 %0, %1                         ; hash.c:7
    store i32 @_hash, %2                        ; hash.c:7
```

After them, two 16-bit ones:

```
b0_entry:
    %0 = ptradd @_hash, i16 2                   ; hash.c:7
    %1 = load i16 @_key                         ; hash.c:7
    %2 = load i16 @_hash                        ; hash.c:7
    %3 = xor i16 %2, %1                         ; hash.c:7
    store i16 @_hash, %3                        ; hash.c:7
    %4 = ptradd @_key, i16 2                    ; hash.c:7
    %5 = load i16 %4                            ; hash.c:7
    %6 = load i16 %0                            ; hash.c:7
    %7 = xor i16 %6, %5                         ; hash.c:7
    store i16 %0, %7                            ; hash.c:7
```

The operation went from 84 to 36 CPU cycles, what it costs on two `uint16_t`. A loop that tests
32-bit rows against a mask went from 1,777 to 1,073 cycles. The examples hardly have such values:
Catch Me does 0.2 % less work, Schach 0.1 % less and Hello 0.03 % more.

### CompareSum

C adds an `int16_t` and a constant in `int`, so `a > b + 32` on two `int16_t` is a 32-bit
comparison: the sum may not fit 16 bits. Where it does not fit, the answer is known, because a
sum above 32,767 is greater than every `int16_t` and one below -32,768 is less. For a branch on
such a comparison, `CompareSum` first tests whether the sum fits, goes straight to the known
answer if it does not, and compares in 16 bits if it does. Where the value ranges show that the
sum always fits, the next round removes the test. A branch that leaves a loop stays as it is,
because the loop passes read its test.

```c
#include <stdint.h>

int16_t player_x;
int16_t enemy_x;
uint8_t in_reach;

void check_reach(void) {
    if (player_x > enemy_x + 32) {
        in_reach = 1;
    }
}
```

Before the passes, the comparison is in 32 bits:

```
    %3 = sext i16 %2 to i32                     ; reach.c:8
    %4 = add i32 %3, 32                         ; reach.c:8
    %5 = cmp sgt i32 %1, %4                     ; reach.c:8
    br %5, b1_then, b2_endif                    ; reach.c:8
```

After them, `enemy_x < 32736` says that the sum fits. If it does not, the sum is above every
`int16_t`, the condition is false, and the branch goes to `b2_endif`:

```
b0_entry:
    %0 = load i16 @_player_x                    ; reach.c:8
    %1 = load i16 @_enemy_x                     ; reach.c:8
    %2 = cmp slt i16 %1, 32736                  ; reach.c:8
    br %2, b3_fits, b2_endif                    ; reach.c:8
; ...
b3_fits:                    ; from b0_entry
    %3 = add i16 %1, 32                         ; reach.c:8
    %4 = cmp sgt i16 %0, %3                     ; reach.c:8
    br %4, b1_then, b2_endif                    ; reach.c:8
```

The C guide's example of this form went from 164 to 104 CPU cycles. Steinschlag does 0.9 % less
work, the other examples the same within 0.04 %; the geometric mean fell by 0.1 %.

### SinkCompares

Value numbering merges equal comparisons: the `v < 0` of an inlined absolute value and the same
test in the caller become one. That one comparison then fed two branches in other blocks, so the
code generator computed a truth value, 0 or 1, stored it and tested it later. `SinkCompares`
computes such a comparison again right before each branch that uses it, from the comparison's own
operands, which are there because they dominate it; compare and branch then fuse (`LDA dx` and
`BMI`). It runs once, after the rounds. It took 7.8 % to 14.4 % off the four pair loops and 0.2 %
off the geometric mean of the examples (Steinschlag 1.3 %).

### Schedule

The last pass orders the instructions of each block for the single accumulator: an instruction
whose value only one later instruction of the same block uses moves right before that user.
Then the code generator can hand the value over in A without storing it. A value that only φs
read, a loop's step, goes to the end of its block, so a counter read before it stays the counter
for the whole block. A load does not move past a copy, a call, a volatile access or a store that
may change what it reads; a store to another global, or to other bytes of the same one, cannot.
Nor can a volatile store to a register of the PPU, the sound or the CPU, which is no memory and
starts no [DMA](/glossary#dma), so a load of a global moves past it (the example under
[ByteLoads](#byteloads)). Instructions with an effect never move. Together with more hand-overs
in A in the code generator, play went from 1.67 to 1.61 frames per tick.

A store through a pointer plus a variable, whose value is a load, gets that load right before
it, after the address. The sum of the address needs A, and without this rule address and value
took the place before the store in turns, so that in `memcpy` the loaded byte was stored in a
temporary and loaded back. The rule took `memcpy` from 5,046,223 to 4,521,943 cycles at its worst
case (10.4 %), and the examples' work stayed the same.

Since the places and registers are chosen on the code, the LIR passes also remove loads of what
A holds and stores nobody reads, so `Schedule` might no longer be needed. Measured without it on
2026-11-22, the examples did 0.5 % more work on the geometric mean, so it stays.

## In the code generator

The [code generator from MIR](/glossary#code-generator-from-mir) does more than translate one
instruction at a time. It selects the instructions of each function once, as
[LIR](/glossary#lir): 65816 instructions in basic blocks, with the accumulator width each runs
in. Before that, it gives each loop exit that carries φ values a block of its own
(`ExitEdges`), copies return blocks into their predecessors (`Returns`), computes pointer sums
again where their value is needed (`PointerRemat`) and takes out the checks of the hints
(`Hints`). Selection names each place in the frame by the value that owns it; once a function
is written, its places go to X or Y where that saves cycles (`RegisterChoice`), and the rest get
their addresses on the code (`PlaceColouring`). Passes on the LIR (`dampf.lir`) then remove
loads of what a register holds and turn loads of what another register holds into transfers
(`RedundantLoads`), apply peephole rules
(`Peephole`), run short 16-bit stretches between byte stores in 8 bits (`ByteStretches`) and
loops over bytes in 8 bits from entry to exit (`ByteLoops`), place the switches of the
accumulator's width across the blocks (`Widths`), run 16-bit stretches in 8 bits where the high
byte of A is known to be 0 (`HighByteZero`), drop a `CLC` or `SEC` where the
carry is known (`KnownCarry`), remove stores nobody reads and move a store that only some ways
read onto those ways (`DeadStores`), choose the branch forms
(`BranchRelax`) and number the local labels (`LocalLabels`). The loop of the
[Induction](#induction) example comes out like this, without the comment and debug lines; the
column on the right gives each instruction's [master clocks](/glossary#master-clock), with the
code in FastROM (a branch: not taken/taken):

```asm
b4_bubbles_move0_body:
        inc     _bubbles,x          ;                                                          62
        txa                         ;                                                          12
        adc     #$0006              ;                                                          18
        tax                         ;                                                          12
b3_bubbles_move0_for:
        cpx     #$005B              ;                                                          18
        bcc     b4_bubbles_move0_body ;                                                     12/18
```

The offset lives in X for the whole loop and is all that is left of the counter, the comparison
branches on the flags, and the loop test sits after the body. The field is counted up by one
`INC` with X in its memory, and the `ADC` has no `CLC`: the body is reached only by the `BCC`,
so the carry is clear there, and `INC` leaves it alone.

Some of these rules gain on average and lose on the worst path: a register for the common part
of a loop makes the rare part pay a store and a load, and a signed comparison by subtraction
needs an operand in memory that the older form could keep in X or Y. A `DAMPF_BUDGET` checks a
function's worst case from the timing report, and a tick drops a frame when its worst path runs,
so no such rule may make any function's worst case larger (ADR-6FXZQXQB). Where that cannot be
told before the code is finished, dampf finishes the function both ways and keeps the code with
the smaller worst case; the functions are written callees first, so that a caller's worst case
includes its callees' code. What each rule is, with what it brought during play:

- **Frames in the direct page.** dampf has no recursion, so the frames form a compiled stack: a
  function's frame starts after the frames of all the functions it calls. The leaves of the call
  graph, small and called most often, start at `$0020`, in the direct page (D stays 0 in the
  main code). Play went from 3.85 to 2.90 frames per tick. An interrupt handler written in C
  (`DAMPF_INTERRUPT`) is the root of a context of its own, whose frames are laid out by the same
  rule from a direct page of its own below the stack; the runtime's entry stub points D at that
  page, so a handler's leaves lie in the direct page too and never overwrite the main code's
  places. A function that several contexts reach is compiled once per context. A program
  without handlers compiles as before.
- **Shared places.** Values whose lifetimes do not overlap share a place in the frame. Since
  2026-11-20 the places get their addresses on the code selection wrote (`PlaceColouring`):
  liveness of their bytes over the LIR, an interference graph, and greedy colouring by byte
  ranges, each place taking first the address `FrameLayout` proposed before selection. Functions
  are coloured callees first, so a frame begins where the highest frame of everything it calls
  ends. Play 2.90 to 2.72 frames per tick for the shared places, when they were still coloured
  on MIR; colouring them on the code changed no cycle count of the examples. Selection also
  reads `FrameLayout`'s proposals, to step a value in place, to see that a φ's operand is in the
  φ's place already, and to find a pointer in the direct page. Measured without the first two on
  2026-11-23, the examples did 1.1 % more work and 104 worst cases grew, by up to 8 %, so the
  proposals stay until a model of the whole function replaces them.
- **φs through their incoming places.** Every predecessor of a block writes the block's φ values
  into an incoming place, and the block copies each into the φ's own place. The colouring
  coalesces the two places of such a copy where they do not conflict, and the copy is then no
  code; a φ and its operands prefer the same place, so a loop counter is stepped in place. This
  took 0.3 % off the geometric mean of the examples' work. On a loop's exit edge the predecessor
  would write the φ values in every round for an edge taken once, so just before code generation
  such an edge gets a block of its own (`ExitEdges`), where they are written once, at the cost of
  one jump when the loop ends.
- **Results in A.** A 1-word result whose only reader is the next instruction, which starts by
  loading it, is never stored. The code generator also remembers what X and Y hold, and every
  place A equals (after `LDA x` and `STA y`, both), and leaves out a load of the same thing. A
  write to a place drops it and its byte neighbours. Remembering every place instead of one
  took play from 1.50 to 1.49 frames per tick. A 1-word value that every use takes from A, in
  whichever block, is not stored at all: once the function is written, `DeadStores` removes
  every store to one of its own value places (its values, parameters and φ places) that no path
  reads afterwards, byte by byte, backwards over the blocks. Stores to globals, frame slots, a
  callee's parameters or the runtime's registers stay. Leaving such values unstored first took
  play from 1.08 to 1.06 frames per tick; as a pass on LIR, on top of what was left out already,
  it took play from 326,592 to 325,572 master clocks per tick. Measured on 2026-11-22 without
  selection's own plan for results handed on in A, the examples did 1.6 % more work, so the plan
  stays although the LIR passes now remove many such loads and stores themselves. A store at the
  end of a block that only some of its successors read moves to the start of those successors,
  where nothing else enters them and nothing between the store and the block's end touches the
  place or the stored register: it then runs on fewer ways, never on more. That took 0.4 % off
  the geometric mean of the examples' work (Steinschlag 2.9 %), and no worst case grew.
- **What A, X and Y hold where a block starts.** A block starts with what every way into it
  brings: the branches and jumps to it, and the code that falls through. Selection assumes
  nothing there; `RedundantLoads` finds what holds by a data flow analysis over the LIR
  (`RegContents`), where ways meet keeping what all of them bring, and removes the loads of a
  value a register holds already. A load also sets the N (negative) and Z (zero) flags: where a
  branch reads them, an `LDA` becomes `CMP #0`, which sets them the same for the value in A,
  unless the carry it changes is read too. The pass also writes `LDA x` followed by `ADC y`,
  with A holding `y`, as `ADC x`, and moves a load that starts a loop's body over the loop's
  test to the entry, where the test leaves A alone and A is not read after the loop: a constant
  stored in every round is loaded once. Knowing what the registers hold where a block starts
  first took play from 1.36 to 1.34 frames per tick; as a pass on LIR it took play from 325,572
  to 324,897 master clocks per tick. Since 2026-11-27 the analysis follows what X and Y hold as
  it does for A (`TAX` gives X what A holds, `STX p` adds `p`), and `RedundantLoads` turns a load
  of what another register holds into a transfer, which sets N and Z the same: `LDA p` becomes
  `TXA` or `TYA` (2 CPU cycles instead of 4 or 5), `LDX p` becomes `TAX` or `TYX`, `LDY p`
  becomes `TAY` or `TXY`. That took 0.5 % off the geometric mean of the examples' work (Er-Tüp
  1.0 %).
- **Returns copied into each path.** A function that returns the value of an inlined function
  that returns from several places ends in a block holding only φs and a `ret`. Just before
  code generation (`Returns`), that block is copied into each predecessor: one that jumps there
  returns itself, a branch or a switch gets a block of its own for the edge. Each path returns
  its own value, without φ copies or a jump to the shared return. Play 1.04 to 1.02 frames per
  tick.
- **Arguments in place.** An argument of a call later in its block, with no other call on the
  way and no other use except between its definition and the call, is computed straight into the
  callee's parameter place instead of its own place and then copied. This is safe because frames
  on a call path never overlap, and nothing reads the place after the call, where the callee may
  have changed its parameter. Together with the exit edges, play went from 1.38 to 1.37 frames
  per tick.
- **Compare and branch.** A comparison that only its block's branch uses sets the flags and
  branches on them, without a truth value. A comparison with 0 needs no `CMP`, and a 16-bit test
  for `< 0` or `>= 0` is the sign flag of the load (`bmi`/`bpl`). Play 5.17 to 4.48 frames per
  tick. Later also where the value is already in A: the code generator follows whether N and Z
  still describe it (loads and arithmetic set that, stores and jumps keep it, `ldx`, `cmp`, a
  call or a label clears it), and writes `cmp #0` only if not. Play 1.10 to 1.08 frames per
  tick. The `Peephole` pass on LIR also removes a `CMP #0` right after an instruction that set N
  and Z from A in the same width, where the carry it sets is not read: mostly the case `0` of a
  `switch` after a load. Play 284,286 to 283,728 master clocks per tick. Since 2026-11-28 it
  follows over the blocks which register, in which width, N and Z describe, and removes a
  `CMP #0`, `CPX #0` or `CPY #0` where they describe that register on every way there; loads of
  X and Y that stand between a mask and its test move above the mask first. The comparisons with
  0 in the examples' code went from 156 to 54, and Blubber Blasen's work fell by 0.1 %.
- **Signed comparisons by subtraction.** A signed comparison of two 16-bit values used the biased
  form: both operands with `EOR #$8000`, one of them stored, and an unsigned `CMP`, 148 master
  clocks before the branch with both operands in the direct page. Now it is one subtraction, and
  the sign of the true difference, N xor V, decides: 86 master clocks before the branch, 98
  where the difference overflows.

  ```c
  #include <stdint.h>

  int16_t player_x;
  int16_t enemy_x;
  uint8_t behind;

  void check_order(void) {
      if (player_x < enemy_x) {
          behind = 1;
      }
  }
  ```

  The comparison, without the comment and debug lines:

  ```asm
          lda     _enemy_x            ;                                                          34
          sta     z:dampf_frame+0     ;                                                          28
          lda     _player_x           ;                                                          34
          sec                         ;                                                          12
          sbc     z:dampf_frame+0     ;                                                          28
          bvc     @L0                 ;                                                       12/18
          eor     #$8000              ;                                                          18
  @L0:
          bpl     b4_check_order0_endif ;                                                   12/18
  ```

  Where the subtraction overflowed, N is the opposite of the sign, and the `EOR` turns it round.
  Where the value ranges show that the difference cannot overflow, `CMP` and N alone decide,
  also against a constant; otherwise a constant keeps the biased form, which costs nothing there.
  Comparisons of two bytes stay biased, since a subtraction in 8 bits would need `SEP` and `REP`
  around it. The biased form can keep both operands in X and Y, so dampf writes every function
  with such a comparison both ways and keeps the biased one where its worst case is smaller. The
  absolute difference `abds` of [AbsDiff](#absdiff) is the same subtraction and a negation where
  the true difference is negative, at most 60 master clocks after the subtraction. The
  comparisons alone took 0.2 % off the geometric mean of the examples' work (Er-Tüp 0.7 %) and
  1.6 % off Blubber Blasen's with the CPU partner.
- **X and Y for indices.** A load or store at a global plus a 16-bit index that the value ranges
  show to be non-negative is `ldx` and `lda symbol+constant,x`: no pointer is computed. A
  negative index would carry into the bank, because X adds as an unsigned number. Since
  2026-11-20 a global or frame slot plus a 16-bit index, read only as the address of loads and
  stores, is indexed with X without a range: C makes an access outside its object undefined, so
  a defined access has its index inside the object. That took 2.6 % off Schach, whose move list
  has 16-bit indexes, and 0.4 % off the geometric mean of the examples. Where X holds
  another index, as for the two bubbles of a pair, the access uses Y instead, for the
  instructions that have an absolute,Y form; an index that does not change in a loop prefers Y,
  and leaves X to the index that changes. Through a pointer, an index that is never negative
  goes into Y for `lda [dp],y`, so the sum of pointer and index is not computed. Arrays indexed
  with X took play from 2.35 to 2.29 frames per tick; each use of Y brought about 0.01 frames per
  tick more. A pass on LIR, `IndexInY`, turned `LDX p` and `LDA table,X` into `LDA table,Y` where
  Y held `p` on every way in, which brought 365 master clocks per tick. It went on 2026-11-23,
  when the register choice below left it almost nothing: without it Schach does 21 master clocks
  more per tick, and the other examples the same. A global indexed by a 16-bit value plus a
  positive constant, `a[i + 1]`, takes the constant into the operand, `sta a+1,x`, with `i` in
  the register, so the sum is never computed. X adds as an unsigned number in both forms, so they
  reach the same byte only where `i + 1` cannot pass `$FFFF`, which the unsigned range of `i`
  shows; and only where nothing else reads the sum. A loop counter that indexes only through
  such sums stays in X. That took 0.7 % off the geometric mean of the examples' work (Catch Me
  4.6 %, mostly in the console API's sprite functions, which it calls for every actor).
- **Loop counters in X.** A counter of a loop (from `CountedLoops`) can live in X for the whole
  loop when it is compared with a constant, or with a 16-bit value from outside the loop that has
  a place (`CPX` on it), indexes the loop's array accesses and is stepped by a constant once a
  round (`INX`, `DEX`, or `TXA`/`ADC`/`TAX`). Before the step X holds the counter, after it the
  stepped value, which the loop test of a `do` loop and the array accesses may read; a signed
  test against 0 of a 16-bit counter is `CPX #0` and `BMI` or `BPL`. Loops with calls, the
  runtime's multiplication or division, or an array access with another index are left out, and
  the innermost loop gets X. The gain was small at first: play 1.54 to 1.53 frames per tick. An
  access with another index that can use Y instead (`lda` and `sta` at an absolute address, not
  `stz`) no longer keeps X out: in the game's pair loop, the loop of `separate` over every pair
  of bubbles, one bubble's offset lives in X and the other's in Y. Play 1.01 to 1.00 frames per
  tick.
- **X and Y chosen by cost.** Selection keeps a value in X or Y only where one of its patterns
  matches; everything else lives in the frame. `RegisterChoice` then looks at every group of
  places left after coalescing, before they get addresses, and moves one to X, or else to Y, for
  its whole live range, where every instruction that names it has a form with the register
  (`LDA p` is `TXA`, `STA p` is `TAX`, `INC p` is `INX`, `LDA p`, `CLC`, `ADC #2`, `STA p` is two
  `INX`, `LDA p` and `CMP q` is `CPX q`), nothing else writes the register while it lives there,
  and no flag a branch reads changes. A call writes X and Y but reads neither, since a C function
  takes its arguments in its frame. The groups that save the most cycles come first, each
  instruction weighted by how often its block runs: the count of a profile, else 8 to the power
  of the loop depth. A group may also take a register for one loop only, loaded where the loop is
  entered and stored where it is left. The steps of 2026-11-21 that built this took 1.9 %, 1.5 %,
  0.5 %, 0.2 % and 0.1 % off the geometric mean of the examples, each against the code before.
  Since 2026-11-27 a group may also take a register for the part of a loop that leaves it alone:
  the loop without the blocks where something else uses the register (a `switch`'s jump table, a
  call, another index), and without the blocks that run less than a quarter as often as the
  loop's head. The rare blocks find the value in its place, stored where they start and loaded
  where they end. Telling the common way from the rare one needs other weights: `Weights`
  estimates how often each block runs per call, a loop's head 8 times per entry and the ways of
  a branch sharing equally. The parts are taken one at a time, each undone where the function's
  worst case grows, and kept only where the finished code's worst case is not larger either.
  Together with the transfers, the new weights and the stores moved onto rare ways, this took
  1.4 % off the geometric mean of the examples' work (Steinschlag 4.5 %, Er-Tüp 2.9 %), where
  the parts without the check would have taken 1.8 % and made 40 worst cases larger.
  Selection's patterns for the index registers stay, and the register choice takes what they
  leave: nine versions that left X and Y to `RegisterChoice` alone, tried on 2026-11-23, were no
  better on the pair loops and the worst cases, because the choice is greedy and counts cycles
  on paths that exclude each other. Doing better needs a cost model of the whole function.
- **Byte loads.** A byte load that is not volatile reads 16 bits and masks the high byte:
  `lda` and `and #$00FF` instead of switching to 8 bits and back. The byte after the object is in
  the same bank, because the last byte of every bank stays free; I/O registers are read one byte
  exactly. Between a byte load and a byte store the accumulator stays 8 bit.
- **Lazy byte masks.** An 8-bit value may carry any high byte unless one of its readers needs it
  clean: comparisons, extensions, right shifts, divisions, calls, returns and switches. Only those
  values get an `and #$00FF`, and none after an 8-bit add whose value range stays below 256, as
  for the counter in the example. Play 1.57 to 1.56 frames per tick.
- **Multiplication in A.** A multiplication by a constant in 8 or 16 bits is done in A, Horner's
  way over the non-adjacent form: a shift per digit, an add or subtract where the digit is ±1.
  Together with indexed addressing, play went from 2.35 to 2.07 frames per tick. Eight or more
  shifts in a row are `XBA` and `AND #$FF00` and the rest, as `x << 8` is: `x * 256` takes 36
  master clocks instead of 96. Schach does 0.4 % less work.
- **Multiplication on the CPU's multiplier.** A multiplication of two variables that is an 8-bit
  one, or a 16-bit one whose factors are below 256 by their ranges, goes to the multiplier
  without a call: `sep #$20`, the factors into `$4202` and `$4203`, two `nop` while the hardware
  takes its 8 CPU cycles, `rep #$20` and `lda` from `$4216`. Such a product costs 62 cycles,
  against 140 for two `uint16_t`, which call the runtime. The runtime uses the same multiplier:
  `dampf_mul16` adds up three byte products (108 cycles instead of 287 to 367) and `dampf_mul32`
  ten (398 to 400 instead of 1,168 to 1,968). This took 66.8 % off Mandelbrot, 53.3 % off Mode 7
  and 23.7 % off the geometric mean of the examples. Interrupt code never touches the multiplier,
  since an interrupted multiplication could not be restored: its factors cannot be read back.
  There every multiplication of two variables calls `dampf_mul16_soft` or `dampf_mul32_soft`,
  which shift and add; a 16-bit one takes 22 to 532 cycles instead of 108.
- **Shifts.** Every shift by a constant below the width is written out; only shifts by a
  variable loop. A 16-bit shift by 8 or more starts with `XBA`, which swaps the bytes of A, then
  masks and shifts the rest. A 32-bit shift by 16 or more moves one word to the other, shifts it
  in A and stores 0 or the sign in the word it leaves; one by 3 to 15 builds each word of the
  result in A from both words of the operand. Until 2026-11-22 a shift by more than 8 was a loop
  of single shifts, and a 32-bit shift by 16 cost about 600 cycles. Writing them out took 6.4 %
  off Mandelbrot, 7.4 % off Mode 7 and 2.2 % off the geometric mean of the examples.
- **Block layout.** Blocks are written in chains, each followed by a successor not yet written,
  so most branches skip one jump instead of choosing between two. Without a profile, the
  successor that leads to the next round of one of the block's loops comes first, then one that
  only this block reaches, then the true side of the branch. A small loop head (only φs, pointer
  sums, a comparison and a branch) is placed after the block that jumps back to it, so a round
  costs one branch instead of a jump and a branch.
  With block counts from a profile
  ([`--block-counts`](/reference/command-line#block-counts)), the successor that ran more often
  follows, and blocks that never ran go to the end of the function; only the order follows the
  counts, so counts of other code make the code slower, never wrong. The two rules for the order
  without a profile took play from 286,947 to 284,286 master clocks per tick, and a profile from
  1.38 to 1.37 frames per tick.
- **Short branches and `BRA`.** A conditional branch to a block that is not the next one either
  reaches it or skips a `JMP` to it. Selection writes every jump and branch between blocks in
  its long form; `BranchRelax` then gives the short form, in rounds, to every one that reaches
  its target in the code of the round before, until nothing changes. Shorter code only brings
  targets closer, so a branch that reached once keeps reaching. It runs after the other LIR
  passes, whose shorter code lets more branches reach. A jump that reaches its block is `BRA`,
  as fast as `JMP` and one byte shorter, so more branches reach. Play 1.48 to 1.47 frames per
  tick. A branch over a jump becomes one inverted branch to the jump's target anywhere in a
  block, not only at its end, and a `switch` that stays a chain of compares writes its jumps the
  same way: a matching case is a taken `BEQ` (3 cycles) instead of a `BNE` not taken and a `JMP`
  (5). Play 322,222 to 321,043 master clocks per tick.
- **Jump tables for `switch`.** A chain of compares costs 5 CPU cycles for every case before the
  one taken, so the last cases of a state machine pay for all the others. `SwitchSelection`
  makes a `switch` on an 8- or 16-bit value a jump table where the table's dispatch costs fewer
  cycles than the chain does on average over the cases, and the table has at most four entries
  per case; values that are no case go to `default`. The dispatch is `ASL A`, `TAX` and
  `JMP (table,X)`, 10 CPU cycles. A range check in front costs 5 cycles per end and is left out
  where the value's range lies within the table, and a first case 0 is tested before the table
  with a `BEQ`, which costs the other ways 2 cycles. The table lies in the function's own
  segment after its code, where `JMP (abs,X)` reads it from the bank of the code.

  ```c
  #include <stdint.h>

  uint8_t state;
  uint16_t score;

  void step_state(void) {
      switch (state) {
      case 0: score += 1; break;
      case 1: score += 3; break;
      case 2: score += 7; break;
      case 3: score += 9; break;
      case 4: score += 12; break;
      case 5: score += 20; break;
      case 6: score += 30; break;
      }
  }
  ```

  The dispatch and the table, without the comment and debug lines:

  ```asm
  b0_entry:
          lda     _state              ;                                                          34
          and     #$00FF              ;                                                          18
          beq     b4_step_state0_case ;                                                      12/18
          cmp     #$0007              ;                                                          18
          bcs     b3_step_state0_endswitch ;                                                 12/18
          asl     a                   ;                                                          12
          tax                         ;                                                          12
          jmp     (.loword(b0_entry_table),x) ;                                                  36
  ; ...
  b0_entry_table:
          .word   .loword(b4_step_state0_case), .loword(b5_step_state0_case), .loword(b6_step_state0_case), .loword(b7_step_state0_case)
          .word   .loword(b8_step_state0_case), .loword(b9_step_state0_case), .loword(b10_step_state0_case)
  ```

  Measured in dampf's emulator against the chain, with every case equally often, the table wins
  from 4 cases when the value needs no check (`switch (k & 7)`), from 6 cases from 0 up to an
  unknown end, and from 7 cases far from 0 or with negative values. A switch in a loop whose
  counter lives in X stays a chain, since the dispatch needs X, and so does a switch on a 32-bit
  value. Of the 48 switches the examples have after inlining, 8 became tables. Er-Tüp's busiest
  tick went from 262,654 to 260,166 master clocks; Steinschlag got 0.4 % slower, because the
  first case of its cave scan, a boulder, is by far the most common, and the chain reached it
  with one compare.
- **`INC` and `DEC`.** A step `x + 1` or `x - 1` whose result goes back to the place of `x`,
  such as a loop counter, is `INC` or `DEC` on the place: 7 cycles instead of 13 for `CLC`,
  `LDA`, `ADC`, `STA`. It needs `x` really stored there, not only handed on in A. Play 1.47
  to 1.43 frames per tick. An 8-bit step whose result must have a clean high byte, such as a
  counter a comparison reads, would still need an `and #$00FF`. If the old value is clean too
  (a parameter, or a φ of clean values), dampf writes `sep #$20`, an 8-bit `inc` or `dec` and
  `rep #$20` instead, which keeps the high byte 0: 11 cycles instead of 16. Play 1.39 to 1.38
  frames per tick.

  A variable that is loaded, counted by 1 and stored right back, such as `timer--` on a global,
  is `INC` or `DEC` of the variable itself, in 8 bits for a byte, without a place in the frame
  for the step (`FrameLayout.steps`). That needs nothing to write the variable between the load
  and the step: going back through blocks with one predecessor each, dampf looks for a call, a
  copy or a store that may reach it. A load that only such steps read is not done, and volatile
  accesses keep their load and store. An element at an index, `a[i]--` or `enemies[i].timer--`,
  is stepped the same way with X, since `INC` and `DEC` have an absolute,X and a direct page,X
  form but no absolute,Y form; where X holds a loop's counter and the index is another value,
  the element is loaded, stepped in A and stored with Y. A variable in bank `$7F`, which `INC`
  and `DEC` cannot reach, is loaded, stepped in A and stored in the step's width. A comparison
  of the result with 0 that the block's branch makes right after the store takes the flags of
  the `INC` or `DEC`: Z for `==` and `!=`, N for a signed `< 0` and `>= 0`. Where the copies of
  φ values come between, the branch loads the variable again; it cannot load an element again,
  so an element is stepped in memory only where no successor of the block has φs. A countdown on
  a global `uint8_t stutter`:

  ```c
  stutter--;
  if (stutter == 0) {
      flashes++;
      stutter = 30;
  }
  ```

  Its code begins with a `DEC` in 8 bits and a branch on its flags:

  ```asm
          sep     #$20                ;                                                          18
          dec     _stutter            ;                                                          40
          bne     b5_tick0_endif      ;                                                       12/18
  ```

  In Er-Tüp a countdown of this kind went from 98 master clocks, for the step and the reload
  for its test, to 40 for the `DEC` and none for the test; `w++` on a global word is one `INC`
  (56 against 98). The two steps, first for variables and then for elements, took the examples'
  work per tick down by 0.2 % and 0.1 % on the geometric mean.
- **`STZ`.** A zero stored to a fixed address (direct page, absolute or indexed with X, not
  long or through a pointer) is `STZ` instead of `LDA #0` and `STA`, and so is a zero a φ gets,
  unless A holds 0 already. In the [PointerOffsets](#pointeroffsets) example, `o[0] = 0` is
  `stz _oam,x`. Play 1.43 to 1.41 frames per tick.
- **Peephole rules.** `Peephole` replaces a few instructions in a row within a block by cheaper
  ones. `STA p` followed by `LDX p` becomes `STA p` and `TAX` (and `LDY` becomes `TAY`), 2 cycles
  instead of 3 or 4; if nothing reads `p` afterwards, `DeadStores` removes the store. Play
  321,043 to 318,591 master clocks per tick. `LSR A` k times and then `ASL A` m times, m > k,
  becomes an `AND` with a mask and m - k shifts (in `build_sprites`, the game's function that
  builds the sprite table, 7 cycles instead of 16); `REP #$20` and `SEP #$20` where A was 8 bit
  before both go; `LDA x`, `XBA`, `AND #$00FF` becomes `LDA x+1`,
  `AND #$00FF`. Play 318,591 to 316,639 master clocks per tick.
- **The carry where it is known.** `KnownCarry` follows the carry over the blocks: a branch on
  the carry tells it on both ways, `CLC` and `SEC` set it, arithmetic, compares, shifts and
  calls make it unknown. A `CLC` where it is clear already goes, likewise a `SEC` where it is
  set; the typical case is `CMP #n` and `BCC body`, then `CLC` and `ADC` in the body, as in the
  loop above. 313 of the game's 1,488 `CLC` go. Play 316,639 to 315,047 master clocks per tick.
- **8-bit stretches.** In `SEP #$20`, `STA o,Y`, `REP #$20`, `LDA x`, `SEC`, `SBC #1`,
  `SEP #$20`, `STA o+1,Y`, only the low byte of the stretch between `REP` and `SEP` is stored,
  so `ByteStretches` removes the pair and computes the stretch in 8 bits (`SBC #$01`). Every
  instruction allowed in the stretch gives the same low byte in 8 bits; stores, right shifts,
  compares, `XBA`, `TAX`, calls, a carry from inside the stretch and loads of hardware registers
  are not allowed, and no flag or high byte of A it leaves behind may be read afterwards. 417 of
  the game's 1,576 `REP #$20` go. Play 290,433 to 286,947 master clocks per tick.
- **Loops over bytes in 8 bits.** A loop whose code needs A in 8 bits only runs in 8 bits from
  its entry to its exits (`ByteLoops`): in `SEP #$20`, `STZ t,X`, `REP #$20`, `INX`, `CPX #n`,
  `BCC` the `SEP` moves before the loop and the `REP` to where it is left, 6 cycles a round. The
  loop is entered only at its head and has no call, no return and no other switch of the width;
  its other instructions either do not care for the width or give the same low byte in 8 bits,
  and nothing reads the high byte of A or the flags they set. Er-Tüp's work went down 0.8 %, the
  geometric mean of the examples 0.1 %.
- **The accumulator's width across blocks.** Until 2026-11-28 every block boundary ran with 16
  bits, apart from the loops of `ByteLoops`, and `ByteStretches` joined stretches inside a block
  only. `Widths` takes every `REP #$20` and `SEP #$20` of a function out and places them again
  over all its blocks, by a minimum cut: each instruction that depends on the width runs in 16 or
  8 bits, a switch between two neighbours of different widths costs its 18 master clocks times
  the weight of its block (the estimate under *X and Y chosen by cost*), and a block ends in the
  width the blocks it goes to start in. A load, logic or arithmetic whose low byte is the same in
  8 bits may join 8-bit code where nothing reads its flags or the high byte of A before A is
  loaded again; calls, returns and the start of a function run in 16 bits. So byte stores on both
  ways of an `if` share one switch, and a `SEP` goes before a loop instead of into it. A function
  keeps its old switches where the new ones would make its worst case larger. This took 0.7 % off
  the geometric mean of the examples' work (Gruft 2.4 %) and 1.7 % off their code; the console
  API's IRQ write of a scroll register went from 138 to 102 master clocks after the wait for the
  horizontal blank, since both bytes are now stored in 8 bits.
- **Bytes without a mask where the high byte is 0.** In 8 bits an instruction leaves B, the high
  byte of A, as it is. Where B is 0 and the 16-bit code would leave a high byte of 0 too, A holds
  the same value in both widths, so `LDA b`, `AND #$00FF`, `TAX` becomes `LDA b`, `TAX` in 8
  bits: `TAX` copies B too. `HighByteZero` follows over the blocks where the high bytes of A, X
  and Y are known to be 0 (after an `AND` with a constant below 256, a 16-bit load of a byte's
  place, `LSR A`), and runs a 16-bit stretch between 8-bit code in 8 bits where that holds; an
  `AND #$00FF` whose flags nothing reads goes. No path gets a cycle more. Together with `Widths`
  it took 1.0 % off the geometric mean of the examples' work (Gruft 2.5 %) and 2.7 % off their
  code, made 674 worst cases smaller and none larger, and took 1.0 % off Blubber Blasen's work
  with the CPU partner and 1.1 % solo. Most of the masks left are in loops over arrays of structs
  whose index is stepped in 16 bits, where a pair of switches would cost more than the mask.
- **Pointer sums where they are needed.** A pointer to an element of a global array, taken in a
  loop, is a sum of the global and an index; its loads and stores are addressed with the index
  in X or Y, and the sum itself is never computed. But one call that takes the address of a field
  through it, on a rare way through the loop,
  made the code generator compute the whole pointer, bank word included, in every round. Just
  before code generation, `PointerRemat` gives each use of such a sum's value its own copy of
  the sum, right before the use; never in a loop the original is not in, and never for a φ. The
  original then only addresses loads and stores. Play 315,047 to 309,008 master clocks per tick.

## Value ranges

For every integer value of a function, `dampf.mir.Ranges` infers two intervals, one of its
signed and one of its unsigned reading. A byte holding 0..199 has the unsigned interval 0..199;
its signed reading, 0..127 and -128..-57, is no interval and so the whole type. Each interval
tightens the other where it lies on one side of the sign change. The intervals come from
constants, from the operations (a result that may leave the reading's range gets the whole
range, because it wraps), and from the conditions of branches: in a block reached only when
`sy >= 16`, `sy` lies in 16..32767, in that block and every block it dominates. A signed
condition bounds the signed reading, an unsigned one the unsigned; `x != c` is no interval, but
cuts `c` off an end of `x`'s. A cast computed before such a condition on its operand is, where
the condition holds, the cast of what is known there. A loop head whose other predecessors are
all back edges gets the condition of the one edge that enters the loop, because a value tested
before the loop does not change inside it. A φ joins its incoming values. Loops are iterated
until nothing changes, and a value whose interval keeps growing is widened after 24 changes, so
the iteration ends: the end that moved goes to the limit of its reading, the other stays.

A loop counter also gets the interval that `CountedLoops` derives from the loop's tests and the
ranges of its start and bound. The counter of `i != 100` is 0..100, which no iteration finds,
and `i - 1` in the body of a loop counting down to 0 is never negative, so it can index with X.

A φ takes each incoming value with the condition of the edge it comes along: in
`x < 0 ? -x : x`, the `x` comes along the edge where `x < 0` is false, so it is not negative
there. With that, the absolute value of a difference of two bytes lies in 0..255, and the
comparisons with it become unsigned; the game's signed comparisons (`EOR #$8000`) fell from 184
to 160. Play went from 324,256 to 322,222 master clocks per tick.

Widening overshoots: the counter of `for (i = 0; i < 768; i++)` passes 24 changes long before
768 and got its type's whole range, which kept it from being narrowed and from indexing with X.
After the widened result, up to eight rounds of narrowing evaluate every instruction again from
ranges that now hold. That can only take back what widening added, and the counter gets 0..768.
Play went from 1.53 to 1.50 frames per tick. Widening then still moved both ends, so a signed
counter from 0 upwards lost its 0 and indexed through a 24-bit pointer; since 2026-11-20 only
the end that moved is widened. The two readings, the counters from `CountedLoops` and the
widening by one end left the examples' work about where it was, but they closed gaps in loops
the examples do not have: byte counters above 127, signed counters over more than 24 rounds,
loops that count down. The cast that follows its operand's condition took 2.3 % off Catch Me,
whose maze code made an index 16 bits wide before checking it.

A condition between two values, such as `r < n`, bounds each by the other's range: the analysis
runs a second time and takes the other value's range from the first run. A parameter starts
with the range its callers pass ([ParamRanges](#paramranges)).

A [hint](/glossary#hint) `DAMPF_RANGE(i, 0, 15)` states the range of a variable at one point.
dampf lowers it to comparisons that branch to a block ending in `unreachable` when the hint is
wrong: the analysis learns the range from the branches, and the MIR interpreter fails if the
hint does not hold. The code generator computes the ranges with these checks in place and then
takes them out (`dampf.mir.Hints`), so the SNES code does not pay for them.

Several parts of dampf use the ranges:

- **`RangeNarrow`** decides comparisons, does i32 work in 16 bits and chooses unsigned
  operations, as in the `tile_row` example above.
- **`Induction`** checks that an 8-bit counter does not wrap, and that a loop test it moves
  compares without wrapping.
- **The code generator** indexes with X when the index is never negative (or the access itself
  shows that it lies inside its array), leaves out byte
  masks where a sum stays below 256, keeps an 8-bit loop counter in X only when it cannot
  wrap, puts a constant added to an index into the operand only where the sum cannot pass
  `$FFFF`, leaves out the range check of a jump table where the value stays within the table,
  and compares two signed 16-bit values with `CMP` alone where their difference cannot overflow.
- **The timing analysis** takes loop bounds from them ([Exact timing](/inside/timing)).

A wrong range would give wrong code without any sign. The tests therefore check the analysis
itself: the interpreter reports every value it computes and every parameter it receives, and
each must lie in both its inferred intervals, in all execution tests, the random programs and
`dampf mir -O --check-ranges --bench`.

[Pointer compression](/glossary#pointer-compression) is the other use of C's rules about
ranges. A pointer must stay within its object or point one past its end, so an offset into
one object lies between 0 and the object's size. `PointerOffsets` and `PointerParams` give the
new φs and parameters exactly that range, which indexed addressing needs. What is not compressed
are pointers that may point into several objects (a `Bubble *` into either of two arrays) and
pointers loaded from memory.

Declared ranges, subrange types written with `DAMPF_RANGED`, are designed but not built yet; see
the [Roadmap](/inside/roadmap).

## The measurements

Every step was measured on Blubber Blasen's benchmark, all on 2026-11-17; the benchmark run has
to match the checksums of the [PC build](/glossary#pc-build) on every tick. The figures are frames
per tick during play, and during play with the [CPU partner](/glossary#cpu-partner), the part of
the benchmark where the budget is hardest to meet; the worst tick is in parentheses where it was
measured. The rows down to 1.31 are SlowROM, the row of FastROM and those after it FastROM.

| Step | Play | Play, CPU partner |
| --- | --- | --- |
| naive code generator | 5.17 (8.58) | 6.55 (12.23) |
| code from MIR, no passes | 18.93 (33.76) | 23.13 (46.17) |
| B, from the types | 16.08 | 20.55 |
| B, with 16-bit pointer offsets | 8.16 (14.34) | 9.92 (19.96) |
| I, constant multiplication and division | 6.12 (10.65) | 7.11 (13.54) |
| H, standard optimizations | 5.17 (8.77) | 6.10 (11.22) |
| compare and branch in one | 4.48 (7.58) | 5.37 (10.12) |
| value ranges | 4.38 (7.50) | 5.15 (9.13) |
| fewer loads | 4.04 | 4.81 |
| φs written directly | 3.85 (6.59) | 4.61 (8.22) |
| frames in the direct page | 2.90 (4.93) | 3.68 (6.92) |
| shared places within a function | 2.72 (4.64) | 3.45 (6.38) |
| inlining, casts without code, fewer masks, jump threading | 2.55 (4.28) | 3.31 (6.08) |
| block layout, shifts with `XBA` | 2.50 | 3.27 |
| results kept in A | 2.40 | 3.18 |
| φs share their operands' places | 2.35 (3.88) | 3.12 (5.69) |
| arrays indexed with X | 2.29 | 3.05 |
| multiplication in A | 2.07 (3.51) | 2.79 (5.33) |
| 8 bit between byte copies | 2.05 | 2.77 |
| 16-bit byte loads | 1.98 | 2.69 |
| more results in A | 1.95 (3.31) | 2.66 (5.12) |
| short branches, two peepholes | 1.93 (3.29) | 2.64 (5.09) |
| φs written before a branch, canonical comparisons | 1.76 (3.00) | 2.45 (4.71) |
| unsigned operations from value ranges | 1.74 (2.98) | 2.43 (4.68) |
| jump threading over constant φs | 1.67 (2.87) | 2.36 (4.62) |
| scheduling, more hand-overs in A | 1.61 (2.80) | 2.30 (4.52) |
| induction variables | 1.57 (2.74) | 2.26 (4.50) |
| lazy byte masks | 1.56 | |
| pointer compression | 1.54 (2.68) | 2.24 (4.47) |
| loop counters in X | 1.53 (2.65) | 2.22 (4.46) |
| narrowing after widening | 1.50 | |
| A remembers every place it equals | 1.49 | |
| byte loads for 8.8 values | 1.48 | |
| short branches wherever they reach, `BRA` | 1.47 | |
| `INC` and `DEC` for steps | 1.43 | |
| `STZ` for zeros | 1.41 | |
| a bit chosen by a bit (`BitSelect`) | 1.39 | |
| 8-bit `INC` and `DEC` for clean steps | 1.38 | |
| arguments in place, a block for each loop exit | 1.37 | |
| a second index in Y | 1.36 | |
| what A, X and Y hold where a block starts | 1.34 (2.33) | 2.02 (4.15) |
| loop-invariant code, loop-invariant indexes in Y | 1.33 | |
| labels inside blocks, assumptions kept after a contradiction | 1.31 (2.25) | 1.98 (4.08) |
| FastROM: the ROM in banks `$80` and up at 3.58 MHz (`MEMSEL`) | 1.10 (1.88) | 1.69 (3.51) |
| no `cmp #0` where N and Z already describe A | 1.08 (1.86) | 1.68 (3.49) |
| values every use takes from A not stored | 1.06 (1.83) | 1.66 (3.48) |
| a `switch` on a byte compares 16 bits | 1.04 (1.80) | 1.64 (3.45) |
| returns copied into each path | 1.02 (1.78) | 1.62 (3.42) |
| an index through a pointer in Y | 1.01 (1.76) | 1.60 (3.40) |
| loop counters in X next to an index in Y | 1.00 (1.74) | 1.60 (3.40) |
| the loop test on the offset | 0.92 (1.64) | 1.51 (3.31) |
| a row of a 2D array as the pointer for an index in Y | 0.91 (1.60) | 1.48 (3.18) |

The steps that moved the back end to LIR were measured on 2026-11-18 in dampf's emulator, in
master clocks per tick with FastROM. Together they took play from 326,596 to 324,844, both
0.91 frames per tick, and play with the CPU partner from 528,446 to 527,096. Writing each
function once, with the LIR passes in place of the repeated writing, cost 312 master clocks per
tick in play (0.1 %), because selection no longer knew that Y held an index where a block
starts; a pass for that, `IndexInY`, won it back and more.

The steps after them were also measured on 2026-11-18 in dampf's emulator, one at a time, in
master clocks per tick with FastROM (357,368 make a frame):

| Step | Play | Play, CPU partner |
| --- | --- | --- |
| before them | 324,844 | 527,096 |
| neighbouring constants as one range check (`RangeChecks`) | 324,256 | 526,568 |
| φ ranges with the conditions of their edges | 322,222 | 525,415 |
| branch relaxation everywhere, switches too | 321,043 | 524,276 |
| `STA p` / `LDX p` as `STA p` / `TAX` | 318,591 | 522,294 |
| peephole rules for shifts, `REP`/`SEP`, high bytes | 316,639 | 520,629 |
| no `CLC` where the carry is clear (`KnownCarry`) | 315,047 | 518,756 |
| pointer sums where their value is needed (`PointerRemat`) | 309,008 | 512,257 |
| range checks of aligned blocks as a mask | 306,298 | 509,646 |
| functions simplified before their callers inline them | 301,962 | 504,774 |
| inlining up to 60 instructions | 290,433 | 493,872 |
| 8-bit stretches between byte stores (`ByteStretches`) | 286,947 | 490,828 |
| block order: a successor only this block reaches | 286,244 | 490,087 |
| block order: the way to the next round first | 284,286 | 486,715 |
| no `CMP #0` where N and Z are set | 283,728 | 486,210 |
| loop rotation by the loop's own latch | 282,498 | 484,490 |

Together they took play from 0.91 to 0.79 frames per tick, 13 %. Measured outside the game, on
dampf's execution tests and 50 random programs (master cycles of the whole program), the same
steps took the execution tests from 6,223,446 to 6,164,334 (−0.9 %) and left the random
programs where they were: their cycles go to the runtime's division routines, which no step
touched. The general steps help elsewhere too, much less than in the game.

The game's last figures, measured on 2026-11-18 after these steps: play took 0.79 frames per
tick (worst 1.42), play with the CPU partner 1.36 (worst 3.03). The other parts of the benchmark
took 0.37 frames per tick on the title screen, 0.16 in the story and 1.41 in the round intro,
and the whole benchmark 0.81, all FastROM. In Mesen, the playable ROM took 1.16 frames per
tick during a minute of play (3,600 frames, 3,098 ticks), also after these steps, with no byte
lost in the vertical blank; that includes waiting for the vertical blank and the [platform
layer](/glossary#platform-layer), so it is not comparable with the benchmark.

The steps are cumulative: each row includes everything above it. The first loop rotation, of
2026-11-17, is not a row of its own in the first table; it brought about 0.5 %, measured on the
benchmark's bare loop (801 to 783 master clocks per pass, SlowROM). Neither is the block layout
by a profile: all figures are measured without block counts, and with them play took 1.37
frames per tick where it took 1.38 without (SlowROM). The early steps brought the most,
because they removed whole classes of waste: 32-bit arithmetic, the runtime multiplication, RAM
accesses outside the direct page. The later ones each take a few percent.

Where the time went at 1.50 frames per tick (SlowROM), the last time it was broken down by
instruction: in the measured play ticks, `sta dp` took 18.8 % of the cycles in the game code,
`lda dp` 16.5 %, `cmp #imm` 7.4 %, `lda abs,x` 7.2 % and `jmp abs` 5.6 %. Values going to and
from the direct page are still a third of the time. Most `JMP`s left are where a branch cannot
reach its target because a large loop body lies between them; placing the rarely run blocks at
the end of the function needs to know which are rare, which block counts from a profile tell
(see *Block layout* above).

Since 2026-11-19 the examples are the benchmark. `dev/bench_examples.sh` measures the work per
tick of each, in master clocks without the main loop's waiting, and compares a change with a
baseline on all of them. Code from MIR, FastROM, measured on 2026-12-13:

| Example | Work per tick, average | Busiest 60 ticks | In dampf's runtime |
| --- | --- | --- | --- |
| Er-Tüp | 125,784 | 247,381 | 1.1 % |
| Schach | 358,879 | 506,666 | 1.2 % |
| Steinschlag | 70,292 | 118,367 | 1.5 % |
| Mandelbrot | 74,389 | 87,262 | 62.9 % |
| Catch Me | 45,352 | 142,068 | 20.5 % |
| Hello | 79,854 | 80,856 | 50.3 % |
| Mode 7 | 10,418 | 10,439 | 50.1 % |
| Modes | 52,809 | 119,016 | 3.4 % |
| Gruft | 128,265 | 420,197 | 7.4 % |

Mandelbrot, Hello and Mode 7 spend half their work or more in the runtime, which neither code
generator changes. The naive code generator was last compared on 2026-11-20, before the runtime
used the CPU's multiplier: it did 3.0 times the work on the geometric mean of the seven examples
of that day, from 1.26 times for Mandelbrot, which then spent its time in the runtime's 32-bit
multiplication, to 6.4 times for Er-Tüp. The multiplier came on 2026-11-22 and cut Mandelbrot's
work to a third and Mode 7's to less than half.

Blubber Blasen's own figures of 2026-11-27 are at the top of this page. The steps of 2026-11-28
took its work over the whole scripted run from 302,068 to 289,705 master clocks per tick with
the CPU partner, and from 206,380 to 202,201 solo.

Each step since 2026-11-19 was measured against the code before it, as the change of the
examples' work per tick on their geometric mean, with the example that changed most. The steps
are in the order they were made.

| Step | Date | Geometric mean | Most changed |
| --- | --- | --- | --- |
| comparisons next to their branches (`SinkCompares`) | 2026-11-19 | −0.2 % | Steinschlag −1.3 % |
| ranges kept when inlining | 2026-11-20 | −0.4 % | Er-Tüp −1.6 % |
| two-dimensional arrays as one index | 2026-11-20 | −1.9 % | Steinschlag −12.8 % |
| a cast follows its operand's condition | 2026-11-20 | −0.3 % | Catch Me −2.3 % |
| two counters with one start and step are one | 2026-11-20 | −0.1 % | Catch Me −0.5 % |
| affine values of a counter as variables | 2026-11-20 | −0.3 % | Er-Tüp −2.0 % |
| a counter in X compared with a value in its place | 2026-11-20 | −0.1 % | Schach −0.5 % |
| loads out of loops | 2026-11-20 | −0.2 % | Er-Tüp −0.5 % |
| an index into an array is inside it | 2026-11-20 | −0.4 % | Schach −2.6 % |
| φs through their incoming places, the copies coalesced | 2026-11-20 | −0.3 % | Er-Tüp −1.4 % |
| places in X and Y by cost (`RegisterChoice`) | 2026-11-21 | −1.9 % | Schach and Steinschlag −3.3 % |
| steps and comparisons in X and Y | 2026-11-21 | −1.5 % | Schach −3.0 % |
| loads into X, flags that describe A | 2026-11-21 | −0.5 % | Steinschlag −1.5 % |
| a register for one loop, an index in Y | 2026-11-21 | −0.2 % | Er-Tüp −0.5 % |
| counters going down in X | 2026-11-21 | −0.1 % | Hello −0.2 % |
| `TXY` and `TYX` read no flags | 2026-11-21 | −0.1 % | Schach −0.8 % |
| loops over bytes in 8 bits (`ByteLoops`) | 2026-11-21 | −0.1 % | Er-Tüp −0.8 % |
| no second variable for a word index | 2026-11-21 | −0.1 % | Schach −0.3 % |
| a large function called once in a loop is inlined | 2026-11-21 | −2.5 % | Steinschlag −15.8 % |
| constant shifts written out | 2026-11-22 | −2.2 % | Mode 7 −7.4 % |
| multiplication on the CPU's multiplier | 2026-11-22 | −23.7 % | Mandelbrot −66.8 % |
| a comparison with a sum in 16 bits (`CompareSum`) | 2026-11-22 | −0.1 % | Steinschlag −0.9 % |
| the register choice keeps its weights | 2026-11-23 | −0.1 % | Hello −0.5 % |
| a constant on an index into the operand | 2026-11-25 | −0.7 % | Catch Me −4.6 % |
| two byte loads for a value written in halves | 2026-11-25 | −0.6 % | Mode 7 −3.4 % |
| transfers, block weights, registers for parts of loops, stores moved onto rare ways, with no worst case larger | 2026-11-27 | −1.4 % | Steinschlag −4.5 % |
| signed comparisons by subtraction, the absolute difference (`AbsDiff`) | 2026-11-28 | −0.3 % | Er-Tüp −0.9 % |
| comparisons with 0 where N and Z are set, over the blocks | 2026-11-28 | −0.1 % | Gruft −0.3 % |
| the accumulator's width across blocks (`Widths`), bytes in 8 bits where B is 0 (`HighByteZero`) | 2026-11-28 | −1.0 % | Gruft −2.5 % |
| a variable counted by 1 in its memory (`INC`, `DEC`) | 2026-12-17 | −0.2 % | Music −0.7 % |
| an element at an index counted by 1 in its memory | 2026-12-17 | −0.1 % | Er-Tüp −0.9 % |

The other steps of these days left the geometric mean where it was: `DeadLoops` (Catch Me
−0.8 %), `IndexParams`, `Collapse`, the canonical form, the ranges in two readings and from
`CountedLoops`, colouring the places on the code, `SplitWords` (Catch Me −0.2 %), the loaded
value right before a store through a pointer, the signed division of a value known not to be
negative, taking `IndexInY` out, the jump tables of `switch` (Steinschlag +0.4 %, Er-Tüp's
busiest tick −0.9 %), leaving out the functions a program cannot reach, which made the
examples' code 4 % to 48 % smaller, leaving out the code of functions inlined at every call
(25 % to 35 % smaller), `x * 256` as `XBA` (Schach −0.4 %) and `ConstLoads`. Several of them
were made for loops the examples do not have, and were measured on the pair loops and on small
test functions instead.

## How far it can go

The first function written by hand in 65816 assembly as a yardstick was `level_solid_px`, a
tile collision test of the game. Measured in master clocks per call, from the benchmark's micro
part, at SlowROM speed:

| Code | Clocks per call | Times the hand-written code |
| --- | --- | --- |
| dampf, naive code generator | 3,849 | 4.5 |
| dampf, code from MIR | 1,149 | 1.34 |
| hand-written | 856 | 1.0 |

With FastROM, measured on 2026-11-18 after the steps under
[The measurements](#the-measurements), dampf's code takes 827 master clocks per call and the
hand-written code 724: 1.14 times.

Since the game's code left the repository, the reference functions are functions of the
examples: Er-Tüp's `random16` and `sine`, in `reference/`. dampf links each in place of the
compiled function, as `DAMPF_ASM` does, times it, and runs it against the C body on 256 inputs
in its emulator; the examples' checksums check it as well. Against the code from MIR, with both
compiled as functions of their own, `random16` takes 68 CPU cycles a call both ways, and `sine`
24 against 21, 1.14 times the hand-written code (2026-11-24): dampf's `sine` masks the byte it
read, since its 8-bit results have a clean high byte, while the hand-written one leaves the byte
above it as the convention allows. Within Er-Tüp the code from MIR inlines both: with the two
references linked, Er-Tüp does 131,922 master clocks of work a tick against 131,906 for dampf
alone. Against the naive code generator the hand-written versions were 2.3 and 1.4 times as
fast.

On larger hot code the gap is wider. On 2026-11-27 three of Blubber Blasen's hottest functions
during play were written by hand in 65816 assembly, with everything dampf inlines into them, and
played with the same results as dampf's code in every tick: `oam_add`, which packs one sprite
into the game's sprite table, `separate`, the pair loop over the bubbles, and `evaluate`, the
CPU partner's look-ahead. The code of dampf 0.10.1 took 2.13, 1.96 and 2.48 times the master
clocks of the hand-written code per call, far from the 1.14 of `level_solid_px`. The
hand-written versions of all three together would take about 14 % off the game's work per tick
with the CPU partner and 13 % solo. No part of the gap needed a fact dampf cannot infer from the
C: of each gap, the compiler with what it knows could close 49 %, 34 % and all of it, a better C
spelling 42 % and 53 % of the first two, and only 10 % and 13 % need a person. Most of what a
compiler could get lay in rules that were not planned yet, and the plan for the optimizations
not built was reworked from it. The signed comparisons by subtraction and [AbsDiff](#absdiff)
came from `evaluate`, where the biased signed comparisons of two variables were the largest part
of what the compiler could close.

A gap remains because a skilled assembly programmer knows things about the program that are not
in the C code:

- **Data chosen for the CPU.** A state flag in bit 7, so that `BIT` and `BMI` test it without a
  compare, or a table in ROM instead of a calculation.
- **Conventions across functions.** "X always holds the index of the current bubble during the
  update phase", or "this whole routine runs in 8-bit mode".
- **Flags as data.** The carry flag as a yes/no return value, the overflow flag after `BIT` as a
  second test bit.
- **Instruction-level tricks.** `XBA`, moving the direct page with `TCD`, `PEI` and `PEA` for
  fast copies.

dampf only applies the tricks it has been taught; the hand-written reference functions are how
it is taught new ones. Where the reference is faster, the reason becomes a new optimization
rule. If dampf stays too far behind on one function, a game can link the hand-written version in
its place with `DAMPF_ASM`, whose convention and analysis keep the timing exact; only when
measurement demands it.

## Why it works this way

**Multiplying in A instead of in MIR.** Pass I first turned every multiplication by a constant
into shifts and adds in MIR. After `j * 23` had become `(j << 5) - (j << 3) - j`, the value ranges
lost the connection between the three parts and could no longer show that an index was never
negative, so indexed addressing was lost. In 8 and 16 bits the multiplication now stays a `mul`
in MIR, where its range is exact, and the code generator does the shifts and adds in A. Pass I
keeps the rule for i32 only. (`docs/optimizations-log.md`, *Arrays indexed with X,
multiplication in A*)

**Pointer compression only into one object.** dampf compresses a pointer only where every value
it can take points into the same object, which it can see within a function or across the calls
of a parameter. The alternative, a points-to analysis over the whole program, would also cover a
`Bubble *` into either of two arrays and pointers loaded from memory. The indirect accesses that
are left did not justify it, so those pointers stay full 4-byte pointers used as `[dp],y`.
(`docs/optimizations-log.md`, *Pointer compression*)

**Trusting C's rules, and checking them.** The value ranges and pointer compression rely on C's
rules: a pointer stays within its object, an index within its array. Other compilers draw
conclusions from such undefined behaviour that surprise programmers; dampf draws them too, but
makes them rules of the subset that the tests check: every value the interpreter computes must
lie in its inferred range. That check caught a wrong range in the first version of `Induction`
and a pointer stepped past the end of its array in a test program. Since 2026-11-20 an access to
an array also tells dampf that its index lies inside the array, so the index goes into X without
a range or a hint; the alternatives were to keep asking for a `DAMPF_RANGE` on every such index,
or a bounds check on the SNES for every access, which only programs that are wrong in C need.
The interpreter stops a program that accesses outside its object, and [UBSan](/glossary#ubsan)
in the PC build finds most such accesses too. The cost: on a path the tests never run, a broken
rule gives wrong SNES code without any sign, and an index of -1 reads 65,535 bytes further on
instead of the neighbour gcc's code would read. (`docs/subrange-types.md`, *The array bounds
rule*; `docs/optimizations.md`, *Value ranges (B)*; `docs/optimizations-log.md`, *Induction
variables* and *Pointer compression*; ADR-6F8NBESR,
`docs/adr/6F8NBESR-an-access-to-an-array-tells-dampf-its-index-is.md`)
