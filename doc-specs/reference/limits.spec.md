---
title: Limits
sources:
  - lib/README.md
  - docs/ADR.md
  - docs/adr/*.md
  - README.md
  - DAMPF.md
  - docs/roadmap.md
  - docs/subset.md
  - docs/hints.md
  - docs/timing.md
  - docs/optimizations.md
  - lib/snes/README.md
  - docs/sound.md
  - compiler/dampf/src/main/java/dampf/frontend/Preprocessor.java
  - compiler/dampf/src/main/java/dampf/frontend/pp/*.java
audience: Users who need to know what dampf does not do yet before they rely on it
---

## Purpose

One place that lists what dampf does not do, so that other pages can link here instead of
repeating plans: what is not built yet, and what will never be.

## Sections

1. **Not built yet** – what the kit leaves out on the SNES (music) and in sound, what a game can
   reach (the console API only, and of the hardware only what both `lib/snes` and Rachael
   draw), what interrupt code cannot do yet (call a function written in assembly; an IRQ in the
   middle of a row; dampf's check of the IRQ's window for its writes; the optional layers in
   the kit's NMI), hints, timing in master cycles and outside the CPU (DMA, HDMA and interrupts
   at frame level), the preprocessor's subset (what it rejects), the targets and tools not built
   (macOS, the ROM on a real console), other planned items of the roadmap that a user would
   notice.
   For each, a sentence on what it will do and what to do meanwhile, if the sources say.
2. **Never planned** – the non-goals of `DAMPF.md` that limit a user: full C, other targets, an own
   debugger, floating point.
3. **Known differences from gcc** – anything where dampf's result can differ from the PC build,
   if the sources name any; otherwise one sentence that none is known and that the tests compare
   every program with gcc. A known miscompilation counts here: say whether a default build
   meets it.

## Pay attention to

- Name the milestone each planned item belongs to, or say that it has none, and link
  [Roadmap](/inside/roadmap).
- No dates or promises beyond what the roadmap says.

## Out of scope

- The full roadmap: [Roadmap](/inside/roadmap).
