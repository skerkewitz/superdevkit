# Slice-3u-biased: signed compares in two forms, the bounds of shift loops, a check of the places

Measured on `develop` at cb0fa28 (#236), so without #235 (the multiplier's bank, `Widths`,
`HighByteZero`).

## Counts

| What | Pipeline | Before | Now | Trial with #235 |
|---|---|---|---|---|
| `rustLirDiff`, identical | optimised MIR | 65 of 94 | **66 of 94** | 82 of 94 |
| `rustLirRawMirDiff`, identical | raw MIR | 83 of 94 | **84 of 94** | 90 of 94 |
| `rustLirRunDiff`, right | optimised MIR | 86 of 90 | 86 of 90 | not run |

New on both pipelines: `string_h`. 3 tests are skipped in each gate (interrupt handlers). The 4 that
compute **wrong results** are the known ones, `compare`, `loop_collapse`, `multiply_runtime` and
`romdata`: their products are 0 until #235 is in.

`regress_phi_overlap`, the test for the signed compares, has the right form now. It still differs
in the six lines that address the multiplier, and is identical in the trial, a merge with #235 at
dd27db9 that is not part of this slice. With it 9 tests differ on optimised MIR, the nine slice
3t-marks traced to the position of blank lines: `compare_zero`, `licm_likely`, `mul_by_256`,
`pair_loops`, `pointer_index`, `register_part_of_loop`, `regress_do_conditional`,
`regress_phi_copy_flags`, `regress_y_index_range`. On raw MIR it is `strings`.

## Signed compares of 16-bit values

There are two ways to write one: subtract and look at N and V, or flip both sign bits and compare
unsigned (the biased form). Which is cheaper depends on what the registers hold around it. Java
writes the whole function both ways, chooses the registers for each and compares the finished
code's worst cases. Rust always subtracted.

- The biased form is taken only if its worst case is **smaller**. A tie keeps the subtraction, and
  so do two functions without a bounded worst case, which count as equal.
- The question is asked for every function with a signed compare of `i16`, also where both forms
  give the same code (against most constants).
- **Nothing is left behind.** Java writes both forms with one `Selection` and writes the biased one
  first, so that the other's state is what remains. Rust makes a new `Selection` per form. What
  later steps read of it, the block order and the bytes with a clean high byte, does not depend
  on the form. The loop bounds do: they are kept with the code, by its labels.
- In the exec tests one function takes the biased form, `test_main` of `regress_phi_overlap`
  (121690 master cycles against 121718). The four unit tests therefore have programs of their own:
  a smaller worst case, a tie, no bound, and a shift loop on the way. Their code is Java's.

## The bounds of shift loops

`Selection::loop_bound` notes them now. The same line is in #235, which needed it for `Widths`.

`regress_phi_overlap` needs it as much as the two forms: its `test_main` has shift loops, so without
the bounds neither form has a worst case, the comparison is a tie and the subtraction stays. No other
exec test changes a line through the bounds, on either pipeline. One of the unit tests has a shift
loop for the same reason.

`rustTimingDiff` cannot show any of this. It gives Rust's `Timing` the bounds Java noted, so it
tests the sum, not the notes. It has 85 of 93 identical, as before; 62 of them are not in its list.
Two do not compile there without an include directory, two are skipped, and four differ:
`eight_bit_stretches`, `inlined_everywhere`, `loop_collapse`, `regress_y_index_range`. `Timing` is not
to blame: the bundle has the code as text, which does not say how wide A is. Java's `LParser` works
the width out along the branches (`followEdges`). Rust's parser does not yet and carries it on from the
line above, so after code that ends in 8 bits it reads the next function or block as 8 bits wide and
counts too few cycles. Only code read back from text is affected, not what Rust compiles.
#235 does not change these four.

## `string_h`

Java unpacks its own headers to `/tmp/dampf-include<random>/` unless the property `dampf.include`
names them. `rustLirDiff` sets it to the headers in the sources, as `rustLirRunDiff` already did.
Rust finds the same files, so the paths agree. Nothing is filtered out of either text.

## `PlaceCheck`

`lir/place_check.rs` is Java's `PlaceCheck`, called where Java calls it:

1. After the selection of each form, before a register can take a place: every byte read was written
   on every way to the read.
2. Once the places have addresses: the same again, and no write goes over a byte of another
   value that is still read.

A problem is an error. `lir-dump` ends with exit code 1 for it, no longer with 2, which the gates
count as skipped. The same goes for frames that do not fit.

The check is quiet on all 91 programs the port compiles, on both pipelines. That it speaks up was
tried with two bugs put in on purpose, on optimised MIR:

| Bug | Reported in |
|---|---|
| `mark_copy` does nothing (the bug of #237) | 52 of 93 exec tests |
| the colouring ignores conflicts | 62 of 93 exec tests |

It needs to know when a φ copy has become no code because both sides share an address. Java leaves
a mark there. Rust removed the pair of instructions without a trace; `assign_places` leaves the
mark now, and `drop_marks` takes it out with the others.

It does not see a wrong address of a hardware register, a wrong constant or a wrong branch. Those
are the business of `rustLirRunDiff`.

## Not done

Frame operands without an owner are not followed. Java refuses them when it assigns the addresses;
Rust falls back to the operand's text.
