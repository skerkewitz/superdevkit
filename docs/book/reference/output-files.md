<!-- GENERATED from doc-specs/reference/output-files.spec.md by /docs-gen. Do not edit; change the spec or its sources. -->

# The generated files

A `dampf build` writes the ROM and, in the same directory, everything that went into it: the
generated assembly, a label file and the debug file for [Mesen](/glossary#mesen). dampf
assembles and links with its own assembler and linker; with `--assembler ca65` it uses [ca65 and
ld65](/glossary#ca65-and-ld65) instead, which build the same ROM and leave more files behind.
The examples on this page come from building `compiler/dampf/src/test/resources/exec/calls.c`,
one of dampf's execution tests and a single C file:

```sh
build/install/superdevkit/bin/dampf build --entry test_main -o build/calls.sfc compiler/dampf/src/test/resources/exec/calls.c
```

dampf creates the output directory if it does not exist yet. The options of `dampf build` are
on [Command line](/reference/command-line). For a game, `superdevkit build snes` writes the same
files into the game's `build/snes/`, named after the game, together with `<name>.args`, the
[args file](/glossary#args-file) of what it compiled
([The superdevkit command](/reference/superdevkit#build)).

## The files

All names start with the name of the ROM without `.sfc`, here `calls`, except the runtime's.

| File | What it contains | What reads it |
|---|---|---|
| `calls.sfc` | the ROM: a LoROM image, padded to a power of two, with size and checksum in its header, and the save RAM with `--sram` | Mesen |
| `calls.s` | the generated assembly, commented line by line | a person |
| `dampf_runtime.s` | the [runtime](/glossary#runtime), copied out of dampf | a person |
| `calls.lbl` | the label file, in ld65's format: one address per label | a person |
| `calls.dbg` | the debug file, in ld65's format: source files, lines, symbols | Mesen |
| `calls.timing.txt` | the [timing report](/glossary#timing-report): best and worst case in master cycles per function, and the IRQ's window; only with the code generator from MIR | a person |

With `--assembler ca65`, the directory also holds what ca65 and ld65 write:

| File | What it contains | What reads it |
|---|---|---|
| `calls.o`, `dampf_runtime.o` | the assembled objects | ld65 |
| `calls.cfg` | the linker configuration: memory areas and which segment goes into which ROM bank | ld65, a person |
| `calls_measure.cfg`, `calls_measure.map` | the configuration and map of the first link, which only measures sizes | ld65, a person |
| `calls.map` | ld65's map: every module's segments, and the address and size of each segment | a person |

In that build ca65 reads the `.s` files, and ld65 writes the label file and the debug file.

The code generator puts every function into a segment of its own (`C_test_main`) and every
constant object as well (`R_` and its name), because a linker cannot split a segment and so none
of them can cross a 32 KB [bank](/glossary#bank) of the ROM. dampf packs the segments into banks
from `$80` on, the largest first, each into the first bank with room. Its own linker knows the
size of every segment once the modules are assembled and links once. ld65 links twice: the first
link puts everything into one large area to learn the size of each segment, the second uses the
configuration in `calls.cfg`. The runtime's start-up code, the initial values of variables, the
header and the vectors stay in bank `$80`. Where code and data end up
in memory is on [Runtime and memory](/reference/runtime-and-memory).

When there is more than one assembly module, they are numbered: `calls_1.s`, `calls_2.s` and so
on, each with its `.o` when ca65 assembles them. A function written in assembly, with
[`DAMPF_ASM`](/reference/hints#dampf-asm) in the source or with `--replace`, adds its
hand-written `.s` file as a module of its own, once per file even when the file holds several
functions.

## Reading the assembly

The assembly is meant to be read: every C line appears in it, followed by the instructions dampf
wrote for it, with the [master cycles](/glossary#master-clock) of each instruction in a column
on the right. The [code generator from MIR](/glossary#code-generator-from-mir), the default,
wrote this excerpt of `calls.s` for the first two lines of `test_main` in `calls.c`:

```asm
; ---- _test_main    (compiler/dampf/src/test/resources/exec/calls.c:26:6)
        .segment "C_test_main"
.proc _test_main
b0_entry:

; calls.c:28   result = add3(1000, 2000, 3);                                    [ 52 mc ]
        .dbg    line, "../compiler/dampf/src/test/resources/exec/calls.c", 28
                                    ; store i16 @_result, 3003
        lda     #$0BBB              ;                                                          18
        sta     _result             ;                                                          34

; calls.c:29   nested = add3(add3(1, 2, 3), add3(10, 20, 30), add3(100, 200, 300)); [ 52 mc ]
        .dbg    line, "../compiler/dampf/src/test/resources/exec/calls.c", 29
                                    ; store i16 @_nested, 666
        lda     #$029A              ;                                                          18
        sta     _nested             ;                                                          34
```

Each function starts with a line `; ---- ` that names its label and where it is defined (file,
line, column), then its segment. The parts of one C line are these:

- **The source line header** is the comment `; calls.c:28` with the text of the C line. When the
  line is straight-line code, the header ends with the sum of its cycles, `[ 52 mc ]`.
- **The `.dbg line` directive** below it tells the assembler which C line the following
  instructions belong to; it ends up in the debug file (see [The debug file](#the-debug-file)).
- **The instruction comments** differ between the code generators. The code generator from MIR
  writes the [MIR](/glossary#mir) instruction it translates as a comment line above the 65816
  instructions for it (`; store i16 @_result, 3003`); the instructions themselves carry no
  comment.
- **The cycle counts** stand at the right end of each instruction line.

The calls in these lines are gone: the program is compiled as a
[whole](/glossary#whole-program), so dampf inlined `add3`, `inc8` and `neg8` and computed the
results at compile time. A function inlined at every call has no code of its own in the ROM, so
`calls.s` holds no `_add3`, `_inc8` or `_neg8`; the timing report still lists them (see
[Cycles](#cycles)).

The processor state is not repeated per line in the code generator from MIR. The comments at
the top of its file give it once, and say what the column on the right counts:

```asm
; A/X/Y are 16 bit (A goes to 8 bit where SEP #$20 says so), DBR = $7E; every value has a fixed place in dampf_frame.
; The column on the right: master cycles, the code in FastROM (a branch: not taken/taken; through a pointer: best-worst); a C line's sum as [ n mc ].
```

Where a line switches the accumulator to [8-bit mode](/glossary#_8-bit-and-16-bit-mode), the
`sep #$20` and `rep #$20` are in the code:

```asm
; calls.c:30   small_result = inc8(-1);                                         [ 44 mc ]
        .dbg    line, "../compiler/dampf/src/test/resources/exec/calls.c", 30
                                    ; store i8 @_small_result, 0
        sep     #$20                ;                                                          18
        stz     _small_result       ;                                                          26

; calls.c:31   signed_result = neg8(inc8(126));                                 [ 38 mc ]
        .dbg    line, "../compiler/dampf/src/test/resources/exec/calls.c", 31
                                    ; store i8 @_signed_result, -127
        .a8
        lda     #$81                ;                                                          12
        .a16
        sta     _signed_result      ;                                                          26

; calls.c:32   }                                                                [ 60 mc ]
        .dbg    line, "../compiler/dampf/src/test/resources/exec/calls.c", 32
                                    ; ret
        rep     #$20                ;                                                          18
        rtl                         ;                                                          42
```

Line 31 stays in the 8-bit mode line 30 switched to, and dampf switches back only at the
return. The `.a8` before `lda #$81` tells the assembler that its operand is one byte. The counts
follow the switch: the `sta` of line 31 in 8-bit mode costs 26 master cycles, the `sta` of
line 28 in 16-bit mode 34.

The [naive code generator](/glossary#naive-code-generator) (`--backend naive`) writes the
processor state under every header (`; M=16 X=16`, the
[`M` and `X` flags](/glossary#m-and-x-flags)) and a comment for each instruction that says
what it does in terms of the C source. Built with
`--backend naive -o build/calls_naive.sfc`, line 28 of `calls.c` reads:

```asm
; calls.c:28   result = add3(1000, 2000, 3);                                    [ 244 mc + calls ]
        .dbg    line, "../compiler/dampf/src/test/resources/exec/calls.c", 28
                                    ; M=16 X=16
        lda     #$03E8              ; A = 1000                                                 18
        sta     _add3__a            ; a = A                                                    34
        lda     #$07D0              ; A = 2000                                                 18
        sta     _add3__b            ; b = A                                                    34
        lda     #$0003              ; A = 3                                                    18
        sta     _add3__c            ; c = A                                                    34
        jsl     _add3               ; add3(1000, 2000, 3), result in A                         54
        sta     _result             ; result = A                                               34
```

A line with a call gets `+ calls` after its sum: the 244 master cycles count the `jsl` itself,
not the code of `add3`.

A conditional branch shows two numbers, the cycles when it is not taken and when it is taken.
The code generator from MIR wrote this for a function that limits a global `uint16_t speed` to
300 (`if (speed > 300) speed = 300;`):

```asm
; clamp.c:7   if (speed > 300)
        .dbg    line, "clamp.c", 7
                                    ; %0 = load i16 @_speed
        lda     _speed              ;                                                          34
                                    ; %1 = cmp uge i16 %0, 301
                                    ; br %1, b1_then, b2_endif
        cmp     #$012D              ;                                                          18
        bcc     b2_endif            ;                                                       12/18
b1_then:

; clamp.c:8   speed = 300;                                                      [ 52 mc ]
```

The header of line 7 has no sum because the line contains a label (`b1_then:`) inside it: a
branch or jump reaching that label skips the instructions before it, so the cost depends on
where the line is entered from. Only a label inside a C line's instructions kills the sum. A
line with a conditional branch but no label inside gets a range sum (`[ best-worst mc ]`), the
branch counted not taken for the best case and taken for the worst, six master cycles apart.

An access through a pointer shows two numbers as well, the best and the worst case, because the
pointer may reach faster or slower memory; the sum in the header is then a range too. For
`total = *src;` with a global `const uint8_t *src`, the line begins:

```asm
; ptr.c:8   total = *src;                                                       [ 242-246 mc ]
        .dbg    line, "ptr.c", 8
                                    ; %0 = load ptr @_src
        lda     _src                ;                                                          34
        sta     z:dampf_frame+0     ;                                                          28
        lda     _src+2              ;                                                          34
        sta     z:dampf_frame+2     ;                                                          28
                                    ; %1 = load i8 %0
        ldy     #$0000              ;                                                          18
        lda     [dampf_frame+0],y   ;                                                       48-52
```

## Cycles

The numbers are [master cycles](/glossary#master-clock), the SNES's base clock; an NTSC
[frame](/glossary#frame) has 357,368 of them. dampf takes the CPU cycles of every instruction of
the 65816 in native mode from the table in WDC's data sheet for the W65C816S, and counts each
CPU cycle by the memory it reaches, at 6, 8 or 12 master cycles: 6 for
[FastROM](/glossary#fastrom-and-slowrom) and internal operations, 8 for SlowROM and WRAM. The
`sta _result` of line 28 takes 5 CPU cycles: three reads of the instruction from FastROM (18)
and two writes to WRAM (16), 34 in all. The code counts as FastROM, as the comment at the top of
the `.s` file says; with `--slowrom` ([Command line](/reference/command-line)) the comment says
SlowROM, every read of the code costs 8, and the `lda #$0BBB` of line 28 costs 24 instead of 18.
Interrupts, [DMA](/glossary#dma) and the DRAM refresh are not counted.

The count of CPU cycles depends on the processor state, and dampf's code fixes most of it:

- **Accumulator width**: dampf follows `sep #$20` and `rep #$20` through the code, so loads,
  stores and arithmetic take one CPU cycle more in 16-bit mode, read-modify-write instructions
  two.
- **Index registers**: dampf's code always runs with 16-bit X and Y, so their extra cycle is
  always counted, and so is the extra cycle of an indexed read.
- **Direct page**: dampf keeps the low byte of `D` at zero, so the extra cycle for a
  [direct page](/glossary#direct-page) that does not start on a page boundary never occurs and
  is not counted.
- **Branches**: a conditional branch takes one CPU cycle more when it is taken, an internal
  operation of 6 master cycles, hence `12/18`.

For whole functions the code generator from MIR computes a best and worst case and writes them
to `calls.timing.txt`, the most expensive function first:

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
       13238        17750  dampf_sdiv32
       12894        16670  dampf_udiv32
        3786         5226  dampf_udiv16
        2530         2542  dampf_mul32
         678          678  dampf_mul16
         246          246  _test_main
                       60    calls.c:32   }
                       52    calls.c:28   result = add3(1000, 2000, 3);
                       52    calls.c:29   nested = add3(add3(1, 2, 3), add3(10, 20, 30), add3(100, 200, 300));
         150          150  _add3   (inlined at every call, no code of its own; calls.c:9-14)
                       68    calls.c:11   uint16_t s = a + b;
                       42    calls.c:13   return s;
                       40    calls.c:12   s = s + c;
         118          118  _inc8   (inlined at every call, no code of its own; calls.c:16-19)
                      118    calls.c:18   return x + 1;               /* int arithmetic, then truncated to uint8_t */
         118          118  _neg8   (inlined at every call, no code of its own; calls.c:21-24)
                      118    calls.c:23   return -x;                  /* -(int)x, then converted to int8_t */

# The frame (docs/timing.md, level 3): what the CPU loses to DRAM refresh and the interrupt
# handlers, out of the 357,368 master cycles a frame has.
      357368               one NTSC frame (262 scanlines of 1,364)
      -10480               DRAM refresh (40 of each scanline)
      346888               for the game's code, before IRQ invocations and HDMA
```

The first five lines are the multiplication and division routines of the runtime, which the
file lists with the functions of the program. Unlike the sums in the line headers, these numbers
include the calls a function makes. Under each function, up to three C lines appear indented:
the ones whose upper-bound contribution to the worst case is largest, each showing its cost
times the maximum visits of its block. These are the lines where there is most to save.
`_add3`, `_inc8` and `_neg8` were inlined at every call: dampf compiles and times them but
leaves their code out of the ROM, and says so after their names, with the file and the lines
from the definition to the end of the body, such as `calls.c:9-14`. Nothing else in the build's
files says where such a function is: its copies stand in the assembly of its callers, under
these C lines. A function with a loop whose
number of rounds dampf cannot bound gets `unbounded` as its worst case and comes first in the
file. After its name stands the reason: the first such loop in it (`loop at` and the C file
and line), or else the first call of a function without a bound (`calls` and that function);
a second note follows after a semicolon. A function that
waits for bit 7 of the register `$4212` in a `while` loop on line 5 of `wait.c` gets:

```
         138    unbounded  _wait_ready   (loop at wait.c:5; inlined at every call, no code of its own; wait.c:3-7)
```

A function that never returns has no best case either, and gets `never` in its place. For a
function `halt` whose body is the endless loop `for (;;) {}` on line 11 of the same file:

```
       never    unbounded  _halt   (loop at wait.c:11; inlined at every call, no code of its own; wait.c:9-12)
```

A function written in assembly gets its numbers from dampf's analysis of its machine code, and
the file it comes from after its name. In the execution test `asm_functions.c`:

```
         150          150  _bump   (assembly, compiler/dampf/src/test/resources/exec/asm/asm_functions.s)
```

A program with [interrupt handlers](/reference/c-subset#interrupt-handlers) gets a line per
interrupt, `dampf_irq` or `dampf_nmi`, which counts from the interrupt to the end of its return
(`rti`): the runtime's entry stub and the handler with its calls. A function that a handler
reaches is compiled once more for that interrupt, and the copy has a line of its own, named
after the interrupt. In the execution test `context_copies.c` the IRQ and NMI handlers both call
`work`; this part of its timing report shows the two interrupts, the handlers and the two
copies of `work`:

```
         842        42332  dampf_nmi   (the NMI from the interrupt to the end of its RTI: entry stub and _on_nmi)
         812        42302  dampf_irq   (the IRQ from the interrupt to the end of its RTI: entry stub and _on_irq)
         152        41642  _on_irq
         152        41642  _on_nmi
       19186        41282  __irq_work   (inlined at every call, no code of its own; context_copies.c:50-57)
       19186        41282  __nmi_work   (inlined at every call, no code of its own; context_copies.c:50-57)
```

The copies multiply in software, so such a program also lists the runtime's `dampf_mul16_soft`
and `dampf_mul32_soft`.

An IRQ handler that waits for the horizontal blank with `sdevkit_irq_wait_hblank` adds a part at
the end of the file, the IRQ's window: the master cycles from the end of the wait to the end of
the handler's last [PPU](/glossary#ppu) register write, and the room it has, 158 less the
[HDMA](/glossary#hdma) the handler declares for its line (`SDEVKIT_IRQ_HDMA`). A worst case over
the room fails the build. For a handler that reads two variables, waits and writes one scroll
register:

```
# The IRQ's window (ADR-6FRX1GYC, ADR-6FVWK4JE): master cycles from the end of the wait
# for the horizontal blank to the end of the last PPU register write, and the room:
# 158 less the HDMA the handler declares for its line (SDEVKIT_IRQ_HDMA).
         158          102  _game_irq   (after the wait; room, worst)
```

After the per-function lines and the IRQ window, the file ends with a frame section: what the
357,368 master cycles of one NTSC frame cost outside the CPU, starting with DRAM refresh
(10,480, forty cycles per scanline), then the NMI handler's worst case once if the program has
one, and the IRQ handler's worst case per invocation. The remainder is what the game's code has.

How dampf computes these numbers is on [Exact timing](/inside/timing).

## The debug file

Mesen shows the C source while you step through the ROM because of `calls.dbg`, the debug file.
dampf writes it in ld65's format, which Mesen reads; with `--assembler ca65`, ld65 writes it. It
lists the source files (the runtime's `.s`, the generated `.s` and, from the `.dbg file`
directives at the top of the assembly, the C files) and, for every instruction, the C line it
belongs to, taken from the `.dbg line` directives in the assembly. It also holds the labels of
the program. The naive code generator adds `.dbg func` and `.dbg sym` directives, so the debug
file also names the C functions and their parameters and locals, with the C type of each in
cc65's hex encoding (`"82"` for `uint16_t`, `"81"` for `uint8_t`, `"91"` for `int8_t`,
`"A0"` for `void`, `"55"` followed by the inner type for a pointer); the code generator from
MIR writes only the file and line directives.

The paths of the C files are relative to the directory of the debug file. For `build/calls.dbg`
the source is `../compiler/dampf/src/test/resources/exec/calls.c`, and the generated files are
named without a directory, because dampf assembles them by their file name in the output
directory (and runs ca65 and ld65 there). Mesen therefore finds the sources wherever the ROM is
opened, as long as the ROM and the sources keep their positions relative to each other. A ROM
written outside the repository gets a path that climbs up to the common parent directory. On
Windows, a C file on another drive than the debug file has no relative path to it and keeps its
absolute path.

How to load the debug file in Mesen is on [Debugging in Mesen](/guide/debugging).
