# Slice-3u-regchoice: a bug in Java's register choice (optimised: 86→96 of 101)

Slice 3t-marks traced ten tests to two causes: Java takes all blank lines for one line, and Rust
forgot the owner of a load it moved. The first is a bug in Java that gives wrong results. It is
corrected in Java, not copied.

## Counts

Before is `develop` at 579ea9a (#235, #236, #243, #244): the counts at 2c04849 and the six tests of
#244, which its lists have as identical. After has one test more, `regress_store_at_blank_line`.

| What | Pipeline | Before | After |
|---|---|---|---|
| `rustLirDiff`, identical | optimised MIR | 86 of 100 | **96 of 101** (2 differ, 3 skipped) |
| `rustLirRawMirDiff`, identical | raw MIR | 95 of 100 | **97 of 101** (1 differs, 3 skipped) |
| `rustLirRunDiff`, right | optimised MIR | 96 of 96 | **97 of 97** (3 skipped) |
| `rustRomDiff`, identical | optimised MIR | 89 of 103 | **99 of 104** (1 differs, 4 skipped) |

New on optimised MIR are nine of the ten tests slice 3t-marks named: `compare_zero`, `licm_likely`,
`mul_by_256`, `pair_loops`, `pointer_index`, `register_part_of_loop`, `regress_do_conditional`,
`regress_phi_copy_flags`, `regress_y_index_range`. The tenth, `loop_bounds`, came with #235. New on
raw MIR: `strings`.

What still differs: `regress_phi_overlap` (biased compares, not ported) and `string_h`, whose `.dbg`
lines have a temporary path in them. The ROM of `string_h` is identical.

At 2c04849 `known-passing.txt` had 39 C tests of the 83 identical ROMs; the other 44 could have been lost
without a gate failing. All 99 are in it now.

## A bug in Java's register choice: dampf computed wrong results

All blank lines of a listing were one object, `LDirective.BLANK_LINE`, and `RegisterChoice` keeps
what it knows of an item in maps by object. Three of them went wrong:

- **`replace`**, what stands in an item's place after a choice. Where a loop is left to a block
  without a label, the store of the register goes to the block's first item. If that was a blank
  line, `apply` put the store before **every** blank line of the function, with something else in the
  register, and the value's place was overwritten.
- **`position`**, for the rounds: two choices share a round if their regions do not overlap. Every C
  line starts with a blank line, and all of them had the position of the last one, so choices that
  have nothing to do with each other counted as overlapping.
- **`origin`**, where a block gets its weight and its loops from after a round. The code after a
  small block copy (`bpl` of its loop) has no label and can start with a blank line; it got those of
  the last block with one, and so could fall out of its loop. That is how the first case came about:
  the loop seemed to be left there.

It needs a loop with a block copy of less than 8 bytes, or through a pointer, and C lines after it in
the loop. `regress_store_at_blank_line` is the smallest program found: 90 instead of 109. Of 395
generated programs of this shape that compile, 12 got such stores and 11 of those computed wrong
results. `PlaceCheck` does not see it.

**Java is corrected**: `LDirective.blankLine()` makes a new object each time, all 12 programs are
right, and `RegisterChoice` refuses a function with one object in it twice. The other maps and sets
by item in `dampf.lir` and `dampf.backend` (`DeadStores.replace`, `PlaceColouring.access`,
`PlaceCheck.marks`, `HighByteZero.zeroBefore`, `Widths.node`) rely on the same thing. `BLANK_LINE`
was the only item in a constant. `DeadStores` can put a store at a block's first item as well; in the
exec tests Rust's never did so at a blank line.

This branch first gave Rust the shared position and `origin`, to choose as Java did. That is out
again: Rust tells items apart by their place in the listing and never had the bug.

## The owner of a moved load

`RedundantLoads::hoist` and `hoist_over_test` build a new load and now give it the owner of the old
one. Only since #235 does anybody read owners after the colouring (`loop_bounds` needs both). The two
lines were in #235 as well.

The other passes, against Java: `DeadStores::sink`, `ByteLoops` (three places), `Widths` (three),
`HighByteZero::as8` lost the owner where Java keeps it, and `LInstr::with_operand` kept it where Java
drops it. #235 corrected all of them. `ByteStretches::narrow` drops it in
Java as well. `Peephole`, `KnownCarry`, `BranchRelax` and `LocalLabels` build only instructions
without a frame operand, or with a new one.

## What the correction does to dampf's code

`dev/bench_examples.sh`, master cycles of work per tick, before and after. The ROMs of the other
seven examples are the same byte for byte.

| Example | Before | After | Ratio | Busiest 60 ticks |
|---|---|---|---|---|
| catchme | 45,545 | 45,504 | 0.999 | 1.000 |
| ertuep | 126,798 | 126,847 | 1.0004 | 1.001 |
| gruft | 129,117 | 128,265 | 0.993 | 0.999 |
| modes | 52,977 | 52,809 | 0.997 | 0.985 |
| schach | 359,629 | 358,879 | 0.998 | 0.999 |
| all twelve (geometric mean) | | | 0.999 | |

Only `ertuep` gets slower, by 49 cycles a tick. The static worst cases are in
`docs/optimizations-log.md`.
