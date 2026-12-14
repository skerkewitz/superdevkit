# Slice-3v-interrupts: programs with interrupt handlers

"Before" is `develop` at 2c04849 (#235) as that slice reports it, "now" this branch with it merged. The
three programs with handlers are `interrupts`, `context_copies` and `published`.

| Task | Pipeline | Before | Now |
|---|---|---|---|
| `rustLirDiff` | optimised | 80 of 94 identical, 3 skipped | 82 of 94, none skipped |
| `rustLirRawMirDiff` | raw MIR | 89 of 94 identical, 3 skipped | 92 of 94, none skipped |
| `rustLirRunDiff` | optimised | 90 of 90 right, 3 skipped | 94 of 94, none skipped |
| `rustRomDiff` | optimised | not measured on 2c04849 | 85 of 98 identical, 1 skipped (`asm_functions`) |

The 94th program `rustLirRunDiff` runs is the new `interrupt_anywhere`. `rustRomDiff` was 71 of 97 with 4
skipped at cb0fa28 (#236). Its list had not been brought up to date since: 44 of the 46 names added to
it come from #237 and #235, two (`interrupts`, `published`) from here.

`context_copies` computes right but is not identical on the optimised pipeline: 12 lines of one function
have X and Y the other way round. On raw MIR it is identical. It looks like the register choice, which
`slice-3u-regchoice` works on; `interrupt_anywhere` differs in its ROM as well, why was not looked into.

Without #235 none of the three finished in the emulator: they write NMITIMEN and the multiplier at
constant addresses, which went through the data bank into RAM.

## What was missing

`rust-codegen` refused every program with `DAMPF_INTERRUPT`. The pass that gives each interrupt its
own copy of shared functions (`ContextCopies`) was ported, and the parts below it knew the soft
multiplications and the absolute frame symbol, but nothing connected them.

- `context_copies::run` now returns the contexts: which function belongs to which interrupt, and the
  handlers. They are roots of `Reachable` and `need_code` next to the entry.
- `backend/contexts.rs` is Java's `placeContexts`, `ContextAreas`, `handlerExports` and the check that
  no function calls into another context. Each context takes whole pages below the stack: 32 bytes of
  scratch registers, then its frames. The main code's frames must end below them.
- The prelude has the equates `dampf_frame_nmi` and `dampf_frame_irq` and imports the soft
  multiplications. Interrupt code never uses the CPU's multiplier.
- `lir-dump` prints the equates before the LIR, on both sides, so `rustLirDiff` compares the places too.

## Faults in what was ported before

None showed, because no program with a handler got that far:

- The parser took `DAMPF_INTERRUPT(brk)` for an ordinary function, and an attribute in a wrong place
  (a variable, a prototype) went to the next function.
- The copies came in another order than Java's: its `CallGraph` finds the calls in a call's arguments
  before the call, and a loop's condition before its body.
- A copy's label was compared with the names of the program's functions, not with their labels.
- The entry was always `test_main`.

## The checks

`rustLirRunDiff` runs a program with handlers a second time under `java-side/InterruptCheck.java`. It
keeps low RAM at every interrupt and compares it at the end of the RTI: only the context's own pages
and the stack below the interrupt may have changed. No instruction inside an interrupt may name a
register of the multiplier or divider.

`fixtures/interrupts/interrupt_anywhere.c` is made for it. Between `dampf_entry` and `dampf_done` an
interrupt comes before every instruction of the main code, IRQ and NMI in turn, with an NMI inside
the IRQs; a second run starts with the other one. The values must still be the PC's. With the MIR
optimizer off (`rustLirRawMirRunDiff`, by hand) it is every seventh instruction, or it would not end
within the limit.

Four faults put into Rust's LIR by hand were all found, on both pipelines: the hardware
multiplications in a handler, the IRQ's frames at the main code's symbol, the IRQ's page on the
NMI's, and the IRQ's page at 0.

`rustRefusedDiff` (new, in `check`) builds `fixtures/refused/*.c` with both compilers, which must
refuse them with the same message at the same line. 11 of 11 do. The column is not compared: after
a macro Java counts it in the expanded line.

## Not ported

- **`IrqWindow`, a slice of its own.** dampf refuses an IRQ handler whose PPU writes may come too late
  after `sdevkit_irq_wait_hblank`. Until it is ported, `compile` accepts such a handler and says on
  stderr that its timing was not checked. The code is right, but the picture may tear.
  `SDEVKIT_IRQ_HDMA`, which belongs to it, is not known to the parser.
- "recursion is not supported" (`CallGraph.checkNoRecursion`), which has nothing to do with handlers.
- The refusal of a `DAMPF_ASM` function that a handler reaches: `slice-3v-asm`.

## The examples, measured on 2026-12-13

A report only; nothing of it is fixed here.

**State measured:** a throwaway merge of this branch (511a4af and the harness changes after it) with
PR #235 at dd27db9, not `develop`. Optimised pipeline.

**How:** `compile` takes one file and has no `-I`, `-D` or `--sram`. So dampf's preprocessor ran over
every source of the kit's build (`build/snes/<name>.args`), and the results went into one file per
example, each header once, file-local names renamed where two files have the same. Java's ROM of that
file is the kit's own, byte for byte, for `hello`, both `mandelbrot`, `metasprite`, `mode7`, `modes`
and `music`. It differs in 18 to 119 bytes for `steinschlag`, `gruft`, `catchme` and `schach`, which
play the same: every tick of their `check.txt` has the same checksum. For `ertuep` the merged file
plays differently from the kit's build (3,981 of 13,400 ticks), why was not looked into; its row says
only where Rust stops.

**As they are, Rust compiles none of the 12.** The first stop:

| Where | Examples |
|---|---|
| `lower.rs`, "the address of SSA variable a": `(const uint8_t *)&a` of a local, in `sdevkit_dbg_hash` and `queue_source` of `lib/snes` | all but the two below |
| `parse.rs`, "non-constant initialiser": `? :` in a constant, `SPRITE_ENTRY` | `mode7` |
| the same, `? :` in an array's size | `ertuep` |

`sdevkit_dbg_hash` is in every build of the kit, so the first one stops every game.

**With these places rewritten in the C**, for both compilers alike:

| Example | Rust compiles it | ROM against Java's | Played (`check.txt`) |
|---|---|---|---|
| `hello`, `mandelbrot`, `mandelbrot_handrolled`, `metasprite`, `mode7`, `music`, `steinschlag` | yes | identical | |
| `schach` | yes | 28,993 bytes differ | 9,376 ticks, all the same |
| `gruft` | yes | 10,014 bytes differ | 1,500 ticks, all the same |
| `modes` | after `REGS[]` got its size | 12,835 bytes differ | 420 ticks, all the same |
| `catchme` | yes, but without save RAM | 1,040 bytes differ | 1,500 ticks, all the same, with the save RAM in the header set by hand |
| `ertuep` | no: pointers to arrays, `static const uint8_t (*maps)[12][10]` and `(*stage)[STAGE_COLS + 1]` | | |

"The same" is the checksum of every tick, Rust's ROM against Java's. The recordings hold no checksums
of their own. Why the four ROMs differ was not looked into.

No example has an interrupt handler, so none of them says anything about this slice.

### Found on the way

- **Wrong code without a word:** `static uint8_t a[] = { 0, 0, 0 };` in a function has the size 0 in
  Rust and gets one byte of RAM, where Java reserves three. What lies behind it is overwritten. With
  other values than 0 `compile` panics in `globals.rs` (`modes`). Only arrays without a written size
  inside a function were tried.
- A parameter with the name of a function that was declared before is taken for the function
  ("Unsupported Expr: FunctionName").
- `compile` needs several source files, `-I`, `-D`, `--lib` and `--sram` before the kit can call it.
