<!-- GENERATED from doc-specs/inside/timing.spec.md by /docs-gen. Do not edit; change the spec or its sources. -->
# Exact timing

dampf computes how long your code runs. For every function the
[code generator from MIR](/glossary#code-generator-from-mir) writes, it works out a best and a
worst case in [master cycles](/glossary#master-clock), from the function's entry to its return
with the functions it calls, writes them to a [timing report](/glossary#timing-report), and
refuses a build in which a function breaks the cycle budget you gave it. The
[naive code generator](/glossary#naive-code-generator) does none of this.

## Why the 65816 can be timed exactly

The 65816 has no cache, no pipeline and no branch prediction. Every instruction takes a fixed
number of cycles, documented per addressing mode in the WDC data sheet, and only a few known
conditions add to it. dampf's table of these counts is `dampf.target.Cycles65816`; each entry
is the number of CPU cycles in [8-bit mode](/glossary#_8-bit-and-16-bit-mode), and the processor
state adds:

| Condition | Extra CPU cycles | In dampf's code |
| --- | --- | --- |
| 16-bit accumulator ([`M` flag](/glossary#m-and-x-flags) clear) | +1 for loads, stores, arithmetic and immediates; +2 for read-modify-write on memory | followed through the code from every `sep #$20` and `rep #$20` |
| 16-bit index registers (`X` flag clear) | +1 for loads, stores, compares, pushes and pulls of X and Y | always paid: X and Y are always 16 bit |
| Indexed read across a page boundary | +1 | always paid: with 16-bit index registers the 65816 takes it on every indexed read |
| [Direct page](/glossary#direct-page) register `D` with a low byte other than zero | +1 for direct page accesses | never paid: dampf keeps the low byte of `D` at zero |
| Conditional branch taken | +1 | depends on the data |

Only the last row depends on the data. Everything else is fixed by the code dampf writes, so a
run of instructions without a branch costs exactly the sum of its entries, and the branches are
where a best and a worst case come in.

CPU cycles are not all equally long, though. Each one is a memory access or an internal
operation, and the SNES makes the CPU wait for slow memory, so a CPU cycle takes 6, 8 or 12
master cycles, the ticks of the SNES's 21.477 MHz base clock, depending on where it goes. dampf
counts in master cycles, the only unit in which these differences are exact, with the same table
as dampf's emulator (`dampf.target.MasterCycles`):

| Where the CPU cycle goes | Master cycles |
| --- | --- |
| an internal operation | 6 |
| the code and constant data in ROM from bank `$80` | 6 ([FastROM](/glossary#fastrom-and-slowrom)), 8 with [`--slowrom`](/reference/command-line#slowrom) |
| work RAM: the direct page, the stack, the variables | 8 |
| the I/O registers at `$2000-$3FFF` and `$4200-$5FFF` (PPU, DMA, the multiplier) | 6 |
| the old joypad registers at `$4000-$41FF` | 12 |

dampf sorts the CPU cycles of each instruction by where they go: the reads of the code, the
stack, the direct page, the data the operand reaches, internal operations. The operand, as the
code generator writes it, tells where the data is: an absolute address is a variable in work
RAM, a long address given as a number is the register at that address, and a long address of a
symbol is constant data in ROM or a variable in work RAM's second bank `$7F`. Only an access
through a pointer leaves the memory open; each of its CPU cycles there costs 6 to 8 master
cycles, the best case for an I/O register or FastROM, the worst for RAM. In dampf's code a CPU
cycle averages about 6.4 master cycles. The report counts the code in FastROM, or in SlowROM
with `--slowrom`.

One NTSC frame is 357,368 master cycles. The time that DRAM refresh, DMA, HDMA and interrupts
take from the CPU over a frame is not counted, and there is no hint for the trip count of a loop
without a counter (`DAMPF_TRIPS`); see [Limits](/reference/limits).

## Bounds for a function

The analysis, `dampf.backend.Timing`, works on the code as the code generator wrote it, the
function's [LIR](/glossary#lir) with the cycles of every instruction, in two steps.

**Within a block.** Each basic block of the function's [MIR](/glossary#mir) becomes straight
code, apart from forward branches over a few instructions and the small loops the code generator
writes for shifts and copies, which it marks with their number of rounds. dampf walks the block
instruction by instruction and gives every way out of it, to another block or to the return, an
interval of master cycles. A conditional branch costs 2 CPU cycles when it is not taken and 3
when it is, 12 and 18 master cycles from FastROM. The jump table of a `switch`, a `jmp` indexed
by `X` through a table of addresses, is a way out to every entry of the table, each at the same
cost. A block move (`MVN`), which dampf writes for a struct copy of 8 bytes and more, costs its
7 CPU cycles once per byte: 46 master cycles a byte between variables, 44 out of constant data
in FastROM. dampf follows the constants in the registers to the move to know the number of
bytes.

**Across blocks.** dampf takes the loops of the function, the innermost first, and collapses
each into one node. If the loop's head runs at most *n* times, the worst case through the loop
is (*n* − 1) times the longest way round plus the longest way out; the best case is the
shortest way out, without a round. What is left is free of cycles, and the bounds of the
function are its shortest and longest path from the entry to the return.

Take this program, saved as `game.c`:

```c [game.c]
#include <stdint.h>

uint8_t scores[32];
uint16_t total;
uint16_t width, height, area;
int16_t speed;

int16_t abs16(int16_t v)
{
    if (v < 0) {
        return (int16_t)-v;
    }
    return v;
}

void sum_scores(void)
{
    uint16_t sum = 0;
    for (uint8_t i = 0; i < 32; i++) {
        sum = (uint16_t)(sum + scores[i]);
    }
    total = sum;
}

void wait_ready(void)
{
    while ((*(volatile uint8_t *)0x4212 & 0x80) == 0) {
    }
}

void halt(void)
{
    for (;;) {
    }
}

int main(void)
{
    wait_ready();
    sum_scores();
    speed = abs16(speed);
    area = (uint16_t)(width * height);
    if (total == 0xFFFF) {
        halt();
    }
    return 0;
}
```

Build it (`dampf` is the launcher `build/install/superdevkit/bin/dampf`;
[Command line](/reference/command-line) has the options):

```sh
dampf build -o build/game.sfc game.c
```

dampf inlines `sum_scores` into `main`, its only caller, so the function has no code of its own
in the ROM; it still compiles and times the function as if it were called. Its copy in `main`,
in `build/game.s`, is the same code up to the end. Cut to the instructions, with each one's
master cycles in the column on the right:

```asm
b20_exit:
        stz     z:dampf_frame+0     ;                                                          28
        ldx     #$0000              ;                                                          18
        bra     b13_sum_scores2_for ;                                                          18
b14_sum_scores2_body:
        lda     _scores,x           ;                                                          40
        and     #$00FF              ;                                                          18
        adc     z:dampf_frame+0     ;                                                          28
        inx                         ;                                                          12
        sta     z:dampf_frame+0     ;                                                          28
b13_sum_scores2_for:
        cpx     #$0020              ;                                                          18
        bcc     b14_sum_scores2_body ;                                                      12/18
        bra     b15_sum_scores2_endfor ;                                                       18
; ...
b15_sum_scores2_endfor:
        lda     z:dampf_frame+0     ;                                                          28
        sta     _total              ;                                                          34
```

The entry costs 64 master cycles. One way round the loop, from the test at `b13_sum_scores2_for`
through the body and back, costs 18 + 18 + 126 = 162; the way out, the test with the branch not
taken and the rest of the function, costs 18 + 12 + 62 + 42 = 134. The 42 is the `rtl` that ends
the function on its own, as the `rtl` of `main` costs in `build/game.s`; the copy goes on into
the rest of `main` instead. The head runs at most 33 times, 32 rounds and the test that ends the
loop, so the worst case is 64 + 32 × 162 + 134 = 5,382 master cycles. The best case is
64 + 134 = 198: it is the shortest way out and does not use the loop's bound, so for a loop that
always runs the same number of rounds it lies far below what the function takes.

### Loop bounds

dampf finds the bound of a loop in the code, with the analysis of counting loops that the
optimizer uses too, `dampf.mir.CountedLoops`. It looks for a counter that every way back steps
by the same constant *c*, and takes the smallest bound of these rules:

- **A finite [value range](/glossary#value-range).** If the counter's range in the head is
  *lo* to *hi* and the step cannot wrap around, the head runs at most (*hi* − *lo*) / |*c*| + 1
  times.
- **An ordered test.** A test that every round passes and that keeps the loop going while the
  counter is on the near side of another value (`i < n`, `i > rank`, `v >= 100`, signed or
  unsigned, also with the counter zero-extended) bounds it by that value's extreme, if the step
  cannot wrap there: at most (extreme − start) / |*c*| + 2 head runs. The test may stand further
  down in the loop, as long as every way back passes it, and it may compare the counter after
  its step, as a `do` loop does. The other value may change from round to round; its range
  counts. The counter needs no range of its own: an unknown start counts as the end of its type.
- **An equality test.** With *c* = 1 or −1 and a test like `k != 0` that keeps the loop going,
  the counter meets the constant after at most its distance modulo 2<sup>*w*</sup> for a
  *w*-bit counter. With any other odd step it meets every value of its type, the constant
  among them, so the head runs at most 2<sup>*w*</sup> times.
- **The start plus a constant.** A test that compares the counter with its own start plus a
  constant *K*, as a loop over one row of a table does from the row's offset to the offset plus
  16, bounds the head runs by *K* / |*c*| + 1 whatever the start is: for `<` and `>` where the
  start's range shows that no step wraps, for `!=` with a step of 1 always.

A loop that none of these rules bounds makes the worst case unbounded. That is not always
pessimism: `for (y = t; y <= b; y++)` with an 8-bit `b` never ends when `b` is 255. The loops
that remain without a bound run over memory (`while (s[n]) n++;`), step their counter by
something other than a constant, or could really run forever in C. A
[hint](/glossary#hint), `DAMPF_RANGE` on the counter inside the loop, gives such a loop a bound
through the value ranges ([Hints](/reference/hints)). In the benchmark build of
[Blubber Blasen](/glossary#blubber-blasen) of 2026-11-18, 294 functions get a bound and 37 do
not.

### Calls

A call costs its own cycles plus the bounds of the function it calls. dampf computes the callees
first, which works because the subset has no recursion. The multiplication and division routines
of the [runtime](/glossary#runtime) have fixed bounds, counted from `runtime.s`: the
multiplications use the CPU's multiplier and have no loop, and the loops of the divisions run a
fixed 16 or 32 rounds. A function that dampf has inlined is part of its caller's code and counts
there. The report still lists the function as compiled on its own, also when dampf has inlined
it at every call and left its own code out of the ROM; a copy can be cheaper than that line,
since the inliner folds the caller's constants into it.

### Functions without a bound

A loop without a bound, such as the wait for bit 7 of `$4212` in `wait_ready`, leaves the
function with a best case but no worst case, and so does a block move of unknown length. A
function that never returns, such as `halt`, has neither. A call of a function that never
returns makes the caller's worst case unbounded, and the report names that call (`calls _fail`
for a function `fail`). Where dampf has inlined such a function, as it did with `halt` in
`main`, its loop has no way out, and the caller's bounds count only the ways that reach the
return.

## The timing report

`dampf build` writes the bounds next to the ROM, as `build/game.timing.txt` for the build
above, the most expensive function first:

```
# dampf timing: best and worst case per function in master cycles (a CPU cycle is 6, 8
# or 12 of them by the memory it reaches; a frame has 357,368), from entry to return,
# calls included, interrupts, DMA and DRAM refresh not (docs/timing.md). "unbounded":
# a loop without a known bound on the way; the first such loop in the function, or the
# first call of a function without a bound, is named after it. "never": the function
# never returns. Under a function, its top C lines by their upper-bound contribution
# to the worst case (cost per visit times the maximum visits of their block, the
# product of enclosing loop rounds): the lines where there is most to save.
        best        worst  function
       never    unbounded  _halt   (loop at game.c:33; inlined at every call, no code of its own; game.c:31-35)
        1390    unbounded  _main   (loop at game.c:27)
                     3234    game.c:20   sum = (uint16_t)(sum + scores[i]);
                      208    game.c:42   area = (uint16_t)(width * height);
                       82    game.c:43   if (total == 0xFFFF) {
         138    unbounded  _wait_ready   (loop at game.c:27; inlined at every call, no code of its own; game.c:25-29)
                       42    game.c:29   }
       13238        17750  dampf_sdiv32
       12894        16670  dampf_udiv32
         198         5382  _sum_scores   (inlined at every call, no code of its own; game.c:16-23)
                     3234    game.c:20   sum = (uint16_t)(sum + scores[i]);
                       62    game.c:22   total = sum;
                       42    game.c:23   }
        3786         5226  dampf_udiv16
        2530         2542  dampf_mul32
         678          678  dampf_mul16
          88          140  _abs16   (inlined at every call, no code of its own; game.c:8-14)
                       42    game.c:13   return v;

# The frame (docs/timing.md, level 3): what the CPU loses to DRAM refresh and the interrupt
# handlers, out of the 357,368 master cycles a frame has.
      357368               one NTSC frame (262 scanlines of 1,364)
      -10480               DRAM refresh (40 of each scanline)
      346888               for the game's code, before IRQ invocations and HDMA
```

Each line holds the best case, the worst case and the function's label, the C name with an
underscore in front. `inlined at every call, no code of its own` marks a function whose copies
in its callers are all the ROM has of it; its line is still its bound on its own, and a budget
on it is checked against that line. The note ends with the function's file and its lines from
the definition to the closing brace, `game.c:16-23` for `sum_scores`. Its copies have no label
of their own, but each stands in its caller's assembly under these source lines, so the note
says where to look for them. The five `dampf_` lines are the runtime's routines, listed
whether the program calls them or not. A function without a worst case says `unbounded` and
comes first; after its name stands the reason, the first loop without a bound in it (`loop at`
with the C file and line) or else the first call of a function without a bound (`calls` with its
label). `never` as the best case marks a function that never returns. A function written in
assembly ([`DAMPF_ASM`](/reference/hints#dampf-asm)) says `(assembly, file.s)` with the name of
its file; dampf takes its bounds from the machine code, with the bound that a comment gives each
backward branch.

`_main` names the loop on line 27 although that line is in `wait_ready`: dampf inlined
`wait_ready`, `sum_scores`, `abs16` and `halt` into `main`, so the loop is part of `main`'s
code. Its best case of 1,390 includes the 678 master cycles of `dampf_mul16`, which the
multiplication on line 42 calls.

### The top C lines

Under each function whose worst case is bounded, the report lists up to three C lines by their
upper-bound contribution: the per-visit cost of the line times the maximum number of times its
block can run, which is the product of the trip counts of all loops that contain it. For
`_sum_scores` above the loop body on line 20 runs up to 32 times at 101 master cycles a visit,
giving 3,234. The number is an upper bound on what a line costs in the worst case, not the exact
path cost, but it points at the lines where there is most to save. A budget error names the
top line in its message.

### The assembly comments

The assembly carries the same cycle counts at a finer grain. Every instruction has its master
cycles in the column on the right, a conditional branch as *not taken*/*taken* (`12/18`), an
access through a pointer as *best*-*worst*, since the memory it reaches is not known. The
comment that starts a C line gets the sum of its instructions when the line is straight code,
a range where a pointer leaves the memory open:

```asm
; game.c:42   area = (uint16_t)(width * height);                                [ 208 mc + calls ]
        .dbg    line, "../game.c", 42
                                    ; %14 = load i16 @_height
        ldx     _height             ;                                                          34
                                    ; %15 = load i16 @_width
        ldy     _width              ;                                                          34
                                    ; %16 = mul i16 %15, %14
        txa                         ;                                                          12
        sta     z:R0                ;                                                          28
        tya                         ;                                                          12
        jsl     dampf_mul16         ;                                                          54
                                    ; store i16 @_area, %16
        sta     _area               ;                                                          34
```

A sum with `+ calls` counts the `jsl` itself, not the function it calls; the report has that
function's bounds. A line with a branch, a jump or a label inside gets no sum, because its cost
depends on the path; the header of the `for` line in `sum_scores` above is one. A block move
shows the cycles of one byte, and the sum of its line has them for every byte.

### Interrupt handlers

No C code calls an interrupt handler, a function marked `DAMPF_INTERRUPT(irq)` or
`DAMPF_INTERRUPT(nmi)` ([The C subset](/reference/c-subset#interrupt-handlers)), so no caller's
bounds contain it, and a function's own bounds leave out the interrupts that come while it
runs. The report gives each interrupt a line of its own instead, under the label of the
runtime's entry stub that the hardware enters: `dampf_irq` or `dampf_nmi`. Take a handler that
shares a function with the main code:

```c [irq.c]
#include <stdint.h>
#include <dampf.h>

uint16_t player_x, irq_count;

uint16_t clamp(uint16_t v, uint16_t hi)
{
    return v > hi ? hi : v;
}

DAMPF_INTERRUPT(irq) void count_irq(void)
{
    irq_count = clamp((uint16_t)(irq_count + 1), 1000);
}

int main(void)
{
    player_x = clamp(player_x, 240);
    return 0;
}
```

Built with `dampf build -o build/irq.sfc irq.c`, its report `build/irq.timing.txt`, cut to the
lines that the handler adds, reads:

```
        8046        13614  dampf_mul32_soft
         146         3526  dampf_mul16_soft
         878          884  dampf_irq   (the IRQ from the interrupt to the end of its RTI: entry stub and _count_irq)
         218          224  _count_irq
                      122    irq.c:13   irq_count = clamp((uint16_t)(irq_count + 1), 1000);
                       42    irq.c:14   }
         110          144  __irq_clamp   (inlined at every call, no code of its own; irq.c:6-9)
         110          144  _clamp   (inlined at every call, no code of its own; irq.c:6-9)
```

The line of `dampf_irq` counts from the moment the CPU takes the interrupt to the end of its
`RTI`: the 60 master cycles in which the CPU pushes the program bank, the program counter and
the status register and reads the vector, the entry stub up to the handler's first instruction,
the handler with its calls, and the way back through the stub. The stub of an IRQ costs 448
master cycles before the handler, the interrupt's 60 included, and 212 after it, so 878 is 660
plus the best case of `_count_irq`, 218. The stub of an NMI costs 30 master cycles more, because
it reads `RDNMI` in 8-bit mode. Two things are not in the line: the rest of the instruction the
CPU was running when the interrupt came, which it finishes first, and an NMI that comes while
the IRQ handler runs.

A handler and every function it calls run in a context of their own, with their own frames and
direct page and without the CPU's multiplier. A function that both the main code and a handler
call is therefore compiled once for each, and the report lists both: `_clamp` for the main code
and `__irq_clamp` for the IRQ, its label with two underscores and the context in front. Code in
a handler multiplies in software, so a program with a handler gets the runtime's
`dampf_mul16_soft` and `dampf_mul32_soft`: 146 to 3,526 master cycles for a 16-bit
multiplication, one round per bit of the second factor, where the main code takes 678 on the
multiplier.

### The frame summary

After the per-function lines and the IRQ window, the report shows how the 357,368 master cycles
of one NTSC frame are spent. The CPU loses 10,480 to DRAM refresh (40 master cycles a scanline).
An NMI handler is charged once per frame; an IRQ handler's cost per invocation is shown rather
than multiplied, since the game decides how often it fires. What remains is for the game's code,
before IRQ invocations and HDMA. Every report has the section; without an interrupt handler it
holds only the frame and the DRAM refresh, as in the report of `game.c` above.

## Budgets

A budget states how many cycles a function may take at most: a vertical blank handler has to
fit into the vertical blank, the game logic of a [tick](/glossary#tick) into its share of a
[frame](/glossary#frame). Without a check, an overrun shows only when the screen flickers or
the game slows down. Write `DAMPF_BUDGET(n)` from `<dampf.h>` in front of a function definition
to give the function a budget of `n` master cycles, calls included; a frame has 357,368:

```c [budget.c]
#include <stdint.h>
#include <dampf.h>

uint8_t scores[32];
uint16_t total;

DAMPF_BUDGET(5000) void sum_scores(void)
{
    uint16_t sum = 0;
    for (uint8_t i = 0; i < 32; i++) {
        sum = (uint16_t)(sum + scores[i]);
    }
    total = sum;
}

int main(void)
{
    sum_scores();
    return 0;
}
```

After it has computed the timing, `dampf build` compares the function's worst case with the
budget. The worst case of 5,382 master cycles is above 5,000, and the build fails:

```
budget.c:7:30: error: 'sum_scores' takes up to 5382 master cycles, over its budget of 5000 (DAMPF_BUDGET); best case 198; its hot line is budget.c:11 (up to 3234 master cycles), see the .timing.txt file; DAMPF_BUDGET counts master cycles now, not CPU cycles as it did up to dampf 0.10.1: a budget written in CPU cycles needs about 6.5 times its number (docs/timing.md)
```

The hot-line clause names the top contributor from the per-function lines of the report, so you
can go straight to the line with the most to save. The part after the second semicolon appears
whenever the worst case is at most 8 times the budget. Up to dampf 0.10.1 a budget counted CPU
cycles, so a budget written then is about a sixth of what it means now, and the build fails on
it. Multiply such a budget by 6.5, or take the worst case from the new report and keep the
margin it had.

dampf writes the timing report before it checks the budgets, so `build/budget.timing.txt` is
there to read even when the build fails. A function without a worst case is an error as well,
since no budget can be guaranteed for it, and a worst case above 90 % of the budget builds with
a warning. dampf checks the function as compiled on its own. On the PC the macro is empty.
[Hints](/reference/hints) has the details and the other messages.

A build that limits the optimizer's passes, to find the pass that broke a program
([`--opt-limit`](/reference/command-line#opt-limit)), reports a broken budget as a warning
instead of an error. The passes that prove a loop's bound may not have run in such a build, and
a budget error would stop the search. With no passes at all, the loop in `sum_scores` has no
bound, and the build goes on:

```sh
dampf build --opt-limit 0 -o build/budget.sfc budget.c
```

```
budget.c:7:30: warning: 'sum_scores' has no worst case (loop at budget.c:10), so its budget of 5000 master cycles cannot be guaranteed (DAMPF_BUDGET); an error without the pass limit
```

### The IRQ's window

An IRQ handler that splits the screen has a deadline of its own. The kit's `game_irq`
([Console API](/reference/console-api#interrupts)) waits with `sdevkit_irq_wait_hblank` for the
horizontal blank before its row and then writes [PPU](/glossary#ppu) registers. The writes show
cleanly only if they land before the PPU fetches the row's first tiles, which
[Mesen](/glossary#mesen) measured at 158 master cycles after the wait returns at the latest.
dampf checks this at build time: it takes the worst case in the handler's code from the end of
the wait to the end of the last write to a PPU register (`$2100` to `$213F`), on every way,
calls included. A second wait on the way starts the count anew, and work after the last write is
free.

[HDMA](/glossary#hdma) runs at the start of the same horizontal blank and stops the CPU
meanwhile, so it takes from the 158. Which channels run on the IRQ's line is decided at run
time, so the handler declares them with `SDEVKIT_IRQ_HDMA(channels, bytes)`, and dampf subtracts
their worst case: 18 master cycles once, 16 per channel and 8 per byte. Without a declaration
the line has no HDMA. On the desktop, [Rachael](/glossary#rachael) compares what runs on the
IRQ's line with the declaration, and the desktop's check fails when more runs.

The report ends with a line for the handler, the room and the worst case. For `dev/irq_check` in
the repository, whose handler declares one channel that writes one byte, it reads:

```
# The IRQ's window (ADR-6FRX1GYC, ADR-6FVWK4JE): master cycles from the end of the wait
# for the horizontal blank to the end of the last PPU register write, and the room:
# 158 less the HDMA the handler declares for its line (SDEVKIT_IRQ_HDMA).
         116          102  _game_irq   (after the wait; room, worst)
```

When the worst case is above the room, the build fails at the handler. With a second scroll
register written right after the wait in `dev/irq_check`'s handler, the error reads:

```
'game_irq' ends its last register write up to 186 master cycles after sdevkit_irq_wait_hblank returns, over the 116 the horizontal blank leaves: the row may tear; move work before the wait; 158 less the 42 of the HDMA it declares (SDEVKIT_IRQ_HDMA: channels $02, 1 bytes)
```

A loop between the wait and a register write fails the build as well, since no worst case exists
for it, and with `--opt-limit` both errors are warnings. A write through a pointer is not seen.

## How the bounds are checked

The tests hold every bound against a measurement in dampf's own emulator
([Testing](/inside/testing)). Every execution test and every random program built with the code
generator from MIR measures `test_main` and every call of every function and runtime routine on
the way, from the function's first instruction to the instruction after the `JSL` that called
it, in master cycles as the emulator counts them for the CPU, each access at the speed of its
address, without DRAM refresh and DMA. It checks that best ≤ measured ≤ worst, and for a
budgeted function that measured ≤ budget. The cycles of interrupts that came during a call are
not the call's; each interrupt is measured against its own line, from its first cycle to the
end of its `RTI` (the execution test `interrupts.c`).
`ExamplesTimingTest` does the same for every example: each runs its first 3,000 frames without
input in the emulator, and each of its calls must lie within the bounds of its function and
within any budget set on it.

The check catches a wrong bound at once. In an earlier version of `dampf_mul16`, a loop in
software with a worst case of 367 CPU cycles, as counted then, a bound set too low on purpose,
300, failed 94 tests; the largest measured call took 362 CPU cycles.

## Why it works this way

**Bounds per function, bottom-up.** dampf computes the bounds of one function at a time, the
callees first, on the structure of its code: blocks, then loops collapsed innermost first. This
needs a call graph without cycles, which the subset gives by having no recursion, and code
whose loops have a structure; unrestricted `goto` would need a more general analysis, which is
why the subset rejects `goto`. (`docs/timing.md`, *Level 2: exact bounds for branches and
loops*)

**A worst case that may be too high.** The worst case adds up the costliest way through every
branch, also where two branches can never both be taken. Annotations that exclude impossible
combinations were left for later; the cost is a bound that may be pessimistic, and the examples'
checks show how far: they measure the cost in real game situations (`dampf.emu.ExampleProfile`),
which can be compared with the static worst case. (`docs/timing.md`, *Level 2: exact bounds
for branches and loops*)

**Budgets as build errors.** An overrun of a frame could be found by playing the game and
watching for flicker or slowdown. dampf checks budgets at build time instead, so the build
refuses the change that causes the overrun. The price is that a budgeted function needs a worst
case: every loop in it must have a bound dampf can find, or a hint that gives one.
(`docs/timing.md`, *What the budgets are for*)
