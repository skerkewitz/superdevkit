# ADR-6GHN6628: MVN for same-bank static struct copies

**Context.** The backend lowers an `Instr.Copy` (a C struct assignment of more than
a scalar: `shadow[i] = sprites[i].visual;`) to two `[dp],y` pointer loads and a byte-pair
loop (`MemorySelection.copy`). The loop costs ~67 master cycles per byte in WRAM; the
65816's MVN moves one byte in seven CPU cycles (~42 master cycles). The pattern comes up
in the kit's `metasprite` example (sixteen 32-byte OAM blocks a tick, 16,844 master cycles
saved on the example, 7.5 % of its work) and in real sprite-table assembly in games.

**Decision.** When a Copy's source and destination pointers resolve (through
`Instr.PtrAdd`) to a `Value.GlobalAddr` or `Value.SlotAddr`, and the destination is in
bank `$7E` (where DBR runs), emit `ldx src_low; ldy dst_low; lda #count-1; mvn
#srcBank,#dstBank` instead of the loop. The threshold is eight bytes: below it MVN's
four-instruction setup (two register loads, the count, the move) does not pay back.
`Cycles65816.mode` returns `""` for `mvn` and `mvp` so the cycle table (which registers
MVN without an addressing-mode suffix) resolves the mnemonic; the emulator's MVN
(`Cpu65816.java`) and the master-cycle model were already correct.

**Alternatives.**

- *A runtime `dampf_memcpy`* called when size is large enough. Rejected: dampf inlines
  its own copies and every Copy knows its size at compile time.
- *MVN for pointer-indirect copies (self-modifying code or a runtime trampoline).*
  Rejected: the bank byte is an immediate operand on the instruction, and patching code
  for every copy costs more than it saves.
- *Always MVN, including into non-`$7E` destinations (slots) by restoring DBR.* Rejected
  for now: `SlotAddr` targets live in `$7E` too, so the common case is covered without
  the restore; a later ADR can widen the rule if a case appears.

**Consequences.**

- `metasprite` is 7.5 % faster; the other eleven examples are unchanged (the pattern does
  not appear in them, confirmed by inspection of the `.s` files).
- A new example, `examples/metasprite`, is the first in the kit that exercises a shadow
  OAM assembled from per-sprite blocks. It is a legible shape for the pattern (sixteen
  32x32 characters) and a benchmark for future work on copies.
- MVN leaves DBR pointing at the destination bank. The gating on `$7E` means DBR stays
  `$7E` after the move, which is what the kit's absolute-indexed loads and stores of
  globals need.
- The pointer-indirect path is unchanged. A C program that copies through
  `memcpy(void *, const void *, size_t)` or through pointers derived from parameters
  still gets the `[dp],y` loop. Adding MVN there would need either a runtime trampoline
  or self-modifying code.
