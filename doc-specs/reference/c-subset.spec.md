---
title: The C subset
sources:
  - compiler/dampf/src/main/resources/dampf/include/string.h
  - docs/ADR.md
  - docs/adr/*.md
  - docs/subset.md
  - compiler/dampf/src/main/resources/dampf/include/stdint.h
  - compiler/dampf/src/main/resources/dampf/include/dampf.h
  - compiler/dampf/src/main/java/dampf/frontend/AstBuilder.java
  - compiler/dampf/src/main/java/dampf/frontend/Preprocessor.java
  - compiler/dampf/src/main/java/dampf/frontend/pp/*.java
  - compiler/dampf/src/test/resources/exec/pointer_to_int.c
  - compiler/dampf/src/main/java/dampf/check/CallGraph.java
  - compiler/dampf/src/main/java/dampf/check/ContextCopies.java
  - compiler/dampf/src/test/java/dampf/frontend/*.java
  - compiler/dampf/src/test/resources/warnings/overflow.c
audience: Users who need to know whether a construct is accepted, and what it means
---

## Purpose

The complete list of what dampf accepts and rejects, and the meaning it gives to what it
accepts. A reader with a construct in mind finds it here.

## Sections

The page opens, before the first H2, with the principle: a subset dampf defines and checks;
everything outside it is rejected with a message naming the construct and the place; nothing is
compiled silently. Link [Writing C for dampf](/guide/writing-c) for the introduction.

1. **Types** – accepted and rejected types, with the reason for rejecting plain integer types.
   The sizes dampf uses for each accepted type, including enums and pointers, as it does today.
   Plain `char` as text: what a `char` value may and may not do, with the message, and why
   (ADR-6FM063YZ). Enum objects: which values may be stored into one, what is rejected (with
   the message), and the width dampf gives it (ADR-6FKZFDJ3).
2. **Semantics** – the arithmetic rules, which are those of gcc on x86-64; dampf's `<stdint.h>`.
   Then an H3 **Warnings**: dampf warns where gcc warns by default, so far a constant that does
   not fit the type it is converted to (`uint8_t w[] = { 420 }`, the message as dampf prints
   it); gcc's rule for when (-1 into `uint8_t` and 255 into `int8_t` are silent), a cast to
   silence it, and where gcc warns and dampf does not yet.
3. **Functions** – no recursion (the message names the cycle; show it), no variadic functions,
   structs only by pointer, parameters, `inline`.
4. **Function pointers** – not accepted, and why the call graph must stay complete.
5. **Memory** – no heap; all objects static.
6. **Statements** – what is accepted and what is not (`goto`, labels, VLAs).
7. **Expressions** – compound literals and designated initializers not accepted; struct
   assignment accepted. The escapes a string may have (octal and hexadecimal numbers of one byte
   included, with the messages), and that a character outside ASCII is its UTF-8 bytes.
8. **Hardware access** – for platform code, not game code: pointers to `volatile` memory (one
   access each, in order, exact width; a `volatile` variable itself is rejected), and the cast
   from a pointer to an integer (the SNES address `bank << 16 | address`; on the PC another
   number, so only distances within one object agree). One short example writing a PPU
   register; point to `lib/snes` as the code that uses both.
9. **Interrupt handlers** – `DAMPF_INTERRUPT(irq)` and `DAMPF_INTERRUPT(nmi)` from `<dampf.h>`:
   what a handler must be (`void name(void)`, one per interrupt, never called from C), that the
   game's is `game_irq` and the NMI the kit's (link [The console API](/reference/console-api)),
   the context a handler and its callees form (frames and direct page of their own, no hardware
   multiplier), a function called from two contexts compiled once for each with its copy's name
   (ADR-6FQ4NSHE), what stays shared, what is rejected (with the message), that the macro is
   empty on the PC, and `DAMPF_HAS_INTERRUPTS`.
10. **Preprocessor** – dampf's own, a subset of C99's, so using dampf needs no C compiler: what
   it has, what it rejects (with the message), the predefined `__DAMPF__`.
11. **Whole program** – one program from all files, `static` names local to their file, and that
    dampf leaves out the functions a program never reaches (ADR-6FNWEJAA).
12. **Open decisions** – the decisions of `docs/subset.md` that are not settled, each with what
    dampf does today.

## Pay attention to

- Where `docs/subset.md` and the code (`AstBuilder`, its tests) disagree on what is accepted,
  the code wins; report the disagreement.
- For each rejected construct, the message dampf prints, where a test or a run shows it. Run
  `dampf check` on a small file for each and copy the message.
- Leave out the scan counts of the game; the page is about the subset, not about Blubber Blasen.

## Out of scope

- Hints: only that `<dampf.h>` provides them and where they may stand; the rest is on
  [Hints](/reference/hints). There are no intrinsics: the hardware is reached through the console
  API ([The console API](/reference/console-api)).
