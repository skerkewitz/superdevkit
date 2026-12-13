# fix-loop-test: a byte counter that steps before it is used as an index

## The bug, in Java and in Rust

`uint8_t i = n; while (i != 0) { i--; s += w[i]; }` never ran. `Induction::reduce` makes the index
`(i - 1) * 2` a variable `o` and moves the loop test to it. The way there:

- `plan` was right: the index is made from `i - 1`, so at the bound 0 it is -2, and the test
  becomes `o >= 0`, signed.
- `move_leaf` computed the index at the bound with `clone_val`, which copied `i - 1` as an 8-bit
  addition: 0 - 1 is 255, and the test became `o >= 512`.
- `variable` computed `o`'s start the same way. With `n = 0` the start was 510, so a loop of no
  rounds would have run even with the right test.

`clone_val` now takes the counter's value in 16 bits (`wide`) and adds the step in 16 bits, as
the `wide` flag did before for tests of the zero-extended counter only. `move_test`, the older
function for a byte counter beside an offset that exists already, was not involved.

Why it is exact: `reduce` takes a byte counter only if its step stays in the byte wherever the
step runs (`stays_in_byte`). There `zext(i + c)` is `zext(i) + c`. The bound and a start without
a round are the two places where the loop itself never computes it. A wrap that C wants,
`w[(uint8_t)(i - 1)]` beside `i++`, is an 8-bit addition that is not the step: it is no affine
value, so the counter stays. `plan` refuses where the compared values do not fit one reading of
16 bits: elements of 130 bytes and more with an index from -1 to 254.

## A second bug, only in Rust

`CountedLoops::facts` passed the comparison's reading to `fact` (`unsigned`), where Java passes the
counter's (`counterUnsigned`). They differ for a zero-extended counter in a signed comparison,
which is every byte counter compared as `int`. An inner counter from 120 to 159 got the range
120..159 as a *signed* byte, so 120..127, and `range_narrow` decided `x < 140` to be always true:
an endless loop (`past_127` in the exec test), or no loop at all (`down_signed`).

The exec tests did not show it. 16 of 150 generated programs had another MIR than Java's
(seeds 1, 3, 5, 7, 12, 13, 21, 35, 51, 53, 56, 61, 70, 79, 84 and 117), three of them with wrong
values (35, 53 and 61). With this one word changed all 150 are identical, so no difference is
left for a later slice.

To repeat the comparison: write the programs of `RandomCountingProgram(seed).generate()` to files,
then for each file compare `rust-mir mir-opt <file>` with `java-side/MirOptText.java`, as
`rustMirOptDiff` does for the exec tests.

## Tests

- `exec/step_before_use.c` is in every list but two: `lir-known-passing.txt` (its LIR differs
  in the choice of registers) and `known-passing.txt` of rust-codegen (so its ROM does too). It is
  in `lir-run-known-passing.txt`: Rust's code for it computes the right values.
- Known and left alone: `Licm` hoists a load of a global from a body that may not run, also where
  the index is then outside the array (seeds 4 and 33, same in Java). See docs/testing.md, Random
  programs.
