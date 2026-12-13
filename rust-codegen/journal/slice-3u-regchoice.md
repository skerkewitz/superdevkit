# Slice-3u-regchoice: the register choice takes what Java takes (optimised: 65→71 of 94)

Two causes, both traced in slice 3t-marks, and a bug in Java's register choice found on the way.

## Counts

Before is `develop` at 8d5ab9c (#237).

| What | Pipeline | Before | After |
|---|---|---|---|
| `rustLirDiff`, identical | optimised MIR | 65 of 94 | **71 of 94** (20 differ, 3 skipped) |
| `rustLirRawMirDiff`, identical | raw MIR | 83 of 94 | **84 of 94** (7 differ, 3 skipped) |
| `rustLirRunDiff`, right | optimised MIR | 86 of 90 | 86 of 90 (4 wrong, 3 skipped) |

The four wrong ones are those of before, `compare`, `loop_collapse`, `multiply_runtime` and
`romdata`: the multiplier's bank, #235.

New on optimised MIR: `compare_zero`, `licm_likely`, `mul_by_256`, `pair_loops`, `pointer_index`,
`register_part_of_loop`. New on raw MIR: `strings`.

The other four of the ten wait for #235: `loop_bounds`, `regress_do_conditional`,
`regress_phi_copy_flags`, `regress_y_index_range`. What is left in them is `HighByteZero`, which
cannot ask for an operand's owner before #235. Merged with #235 (at 90a576a) in a trial, 89 are
identical on optimised MIR and 90 on raw MIR; `regress_phi_overlap` (biased compares) and
`string_h` (a temporary path in its `.dbg` lines) are what differs, on raw MIR `string_h` alone.

## One position for all blank lines

`LDirective.BLANK_LINE` is one object, and Java's `RegisterChoice` keeps what it knows of an item in
maps by object. Two of them give another answer for a blank line than one would expect:

- **`position`.** Two plans share a round if their regions do not overlap, and every C line starts
  with a blank line. `position.put(it, position.size())` leaves the line with the number of its last
  occurrence, and because the map does not grow for a key it has, the item after that one gets the
  same number. `register_choice::positions` gives the same numbers. Everything that sets a region
  goes through it: the live range, forms of several instructions, `LDX` taken over by Y, and the
  loads and stores on the ways into and out of a loop.
- **`origin`.** After a round the new blocks take weight and loops from the block their first item
  was in. The code after a small block copy (`bpl` of its loop) has no label and can start with a
  blank line; Java gives it those of the last block with a blank line. `blocks_of_items` does, too.
  No exec test changes by it.

Nothing else is shared. `BLANK_LINE` is the only `LItem` in a constant. The other maps by item in
`dampf.lir` and `dampf.backend` are asked for instructions, φ copies, marks or labels, or keyed by
block. `LOperand` has constants (`P`, `Q`, `A`), but no map by operand compares them by object.
`DeadStores.sinkOnce` also replaces items by object, and its place is a block's first item where
there is no label. In the exec tests Rust never sank a store to a blank line, so this is not shown
to go wrong, only possible.

## The owner of a moved load

`RedundantLoads::hoist` and `hoist_over_test` build a new load and now give it the owner of the old
one. Nobody reads owners after the colouring before #235, so this changes no count here. The two
lines are the same as in #235.

The other passes, against Java: `DeadStores::sink`, `ByteLoops` (three places), `Widths` (three),
`HighByteZero::as8` lose the owner where Java keeps it, and `LInstr::with_operand` keeps it where Java
drops it. #235 corrects all of them; they are not touched here. `ByteStretches::narrow` drops it in
Java as well. `Peephole`, `KnownCarry`, `BranchRelax` and `LocalLabels` build only instructions
without a frame operand, or with a new one.

## A bug in Java's register choice: dampf computes wrong results

Java's `replace` is the third map by object. When a plan puts a store at a block's first item and
that item is a blank line, `apply` puts the store before **every** blank line of the function. The
register holds something else there, and the place is overwritten.

It needs a loop with a block copy of less than 8 bytes, or through a pointer, and C lines after it
in the loop. After the first round `origin` takes the code after the copy out of the loop (above),
the loop seems to be left there, and the store goes to its blank line. The smallest program found:

```c
#include <stdint.h>
struct S { uint16_t a; uint16_t b; uint16_t c; };
struct S src[8]; struct S dst[8]; uint16_t in[16], out[16];
uint16_t s1, s2, s3, s4, s5, n;
static void work(struct S *p, struct S *q)
{
    uint16_t i = 0;
    uint16_t x = 76;
    uint16_t y = 4;
    uint16_t z = 4;
    uint16_t w = 31;
    i = 8;
    while (i) {
        w = in[z & 15];
        *q = *p;
        out[w & 7] = z;
        i--;
    }
    s2 += x;
    s2 += y;
    s2 += w;
}
void test_main(void)
{
    uint16_t i;
    for (i = 0; i < 16; i++) {
        in[i] = (uint16_t)(i * 7 + 1);
    }
    work(&src[1], &dst[4]);
}
```

dampf gives `s2` = 90, the PC 109.

Of 395 generated programs of this shape that compile, Java put a store at the blank lines in 12, and
11 of those gave wrong results, against the PC's values. With a blank line object of its own for
each line (one line of `AsmWriter.blank`, tried in a copy outside the repository) all 12 are right.
`PlaceCheck` does not see it.

Rust does not copy this: `replace` goes by flat index, so the store goes to its own line. Rust's code
is right in all 12. It will differ from Java's in such a program until Java is corrected; no exec
test is one. If Java gets one object per blank line, `positions` and `blocks_of_items` have to
change with it, and dampf's output will change in many programs (the rounds are others).
