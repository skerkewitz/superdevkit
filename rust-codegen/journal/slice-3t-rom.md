# Slice-3t-rom: `compile` gets every program without interrupts or assembly to a ROM

All counts are for the **optimised** pipeline (`compile` has no other). "Before" and the reasons of
the skips were measured on `develop` at 3764bf5 (#232), "now" with c49bfb4 (#233) merged, which
brought the 94th test, `prototypes`. The marks (#237) are not in these counts.

## Why 73 of 93 were skipped

`compile` gave up at the first global it did not know, so its message names one reason. This is
every reason a program had:

| Reason | Programs |
|---|---|
| RAM globals of other sizes than 1 and 2 bytes only | 42 |
| the same, and read-only globals | 8 |
| the same, and initial values of 4 bytes | 7 |
| the same, and both | 2 |
| read-only globals only | 4 |
| addresses as initial values, with other sizes (and, in 5 of 6, read-only globals) | 6 |
| the second bank, with other sizes | 1 (and 1 of the 6 above) |
| interrupt handlers | 3 |

So 70 of the 73 stopped in `emit_global`, the stand-in for about 70 lines of `MirCodeGen`. One of
them, `asm_functions`, has assembly functions besides and is still skipped.

## What the slice adds

- `codegen/globals.rs`: `globals` and `data` of `MirCodeGen`. Every size, constant data in a
  segment of its own, addresses with their bank, and BSS / DATA / BSS7F / DATA7F. There is no
  alignment to port: the 65816 needs none, and Java puts one variable right after the other.
- `codegen/mod.rs`: more than 200 functions and constant objects go into several assembly modules,
  with `.global` for the symbols, and an object of more than 32 KB is an error.
- `compile` writes the assembly next to the ROM, with the names Java gives it.
- `rust-codegen link <file.s>... -o <out.sfc>`: the assembler, linker and ROM builder alone, also
  on the assembly Java wrote.
- `compile` refuses a program with `DAMPF_ASM`. The parser reads over the attribute, so without
  the check it would have put the C body into the ROM without a word.
- Three fixtures in `fixtures/rom/`, which only `rustRomDiff` reads: `data_layout` (contents of
  every kind), `data_second_bank` (BSS7F, DATA7F and addresses into both) and `many_objects` (240
  constant objects in two modules, which no exec test has).

The assembler, the linker and the ROM builder of slice 2 needed no change.

## Counts

| `rustRomDiff`, optimised | Before | Now |
|---|---|---|
| identical | 16 of 93 (1 in the list) | **36 of 94**, all in the list |
| only the code of functions differs | 4 differ, cause not known | 54 |
| data, layout, header or link differ | not known | **0** |
| skipped | 73 | 4 |

Without #233 it was 35 of 93, the rest the same. The task counts 97 programs: these 94 and the three
new fixtures, which are identical too.

The 36 are the 35 of `rustLirDiff` and `c23_unreachable`. Its LIR differs only in a function that is
inlined at every call and has no code in the ROM.

**How the task tells the code from the rest.** Where the ROMs differ, it compares the assembly of
both without comments, debug lines and the bodies of the functions. It also links Java's assembly
with Rust's `link` and compares that ROM with Java's. If both agree, the globals, their
order, the set of functions with code, the runtime, the header and the packing into banks are
right, and the difference is in the code. If one does not, the task fails, whether the
test is in the list or not.

## 36 of the 54 ROMs compute wrong results

The programs now come out as ROMs, so this is no longer only a matter of text: **`compile` writes 36
ROMs that compute something else than dampf's**, without a warning. Each of the 90 ROMs of `compile`
was run in dampf's emulator and its variables (both banks of WRAM from `$2000`) compared with those of
Java's ROM: 54 equal, 34 different, 2 do not end (`regress_phi_copy_flags`,
`regress_y_index_range`). They are the 36 programs `JOURNAL.md` lists under slice 3s (pipeline),
before and after #233: that fixed the constants, one of the three causes named there, but each of
the 36 has another one as well. The other 18 that differ compute the right values. `rustLirRunDiff`
(#234), which puts Rust's functions into dampf's ROM and compares with the PC's values, finds the
same 36 wrong, and `asm_functions`, which `compile` skips.

## What the 4 skipped programs need

**Interrupt handlers** (`interrupts`, `context_copies`, `published`), all in code generation:

- `ContextCopies` called before `Lower` (it is ported, `rust-mir/src/context_copies.rs`) and its
  contexts carried to `MirCodeGen`; the handlers as roots of `Reachable`.
- `frameSymbol`: the functions of a context address their frame as `dampf_frame_irq` /
  `dampf_frame_nmi`. `Selection` has the fields `abs_frame` and `interrupt` (the multiplication in
  software hangs on the second), but nothing sets them.
- `placeContexts` and `ContextAreas`: a direct page for each context below the stack, and the check
  that the main code's frames end below it.
- `handlerExports`, the import of the two multiplications in software and the equates of the
  contexts' frames in the prelude.

**Assembly functions** (`asm_functions`):

- The attribute's file name in the parser, and `AsmFunctions` / `AsmFunction` (about 1,070 lines of
  Java), which read the assembly, its parameters, locals and bounds.
- `Lower` with a function that has no code; its parameters at fixed places from `dampf_frame`
  (`asmFrames`), the call that extends an `i8` result, the symbols the assembly names as roots of
  `Reachable` and pinned to bank $7E.
- The assembly as one more module for the linker. The check against the C body (`AsmCheck`, 367
  lines, in the emulator) does not change the ROM.

The ROM side is ready for both: `link` makes Java's ROM out of Java's assembly for all four, with the
entry stubs of the interrupts and the assembly's own module. `rustRomDiff` checks that as well.
