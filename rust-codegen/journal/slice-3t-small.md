# Slice-3t-small: hardware registers, HighByteZero, Widths, jump tables (optimised: 80 of 94, raw: 89 of 94)

## What was wrong

1. **Hardware registers were addressed in the wrong bank. Wrong code.** Not only the multiplier:
   `Selection::number_mem`, the operand for every address given as a number, had no `f:` either.
   So `*(volatile uint8_t *)0x2100 = b` became `sta $002100`, which goes through the data bank,
   $7E, and writes work RAM. That is every PPU, DMA, joypad and divider register a C program
   names. The exec tests that use one are the three skipped for their interrupt handlers, so no
   comparison showed it. `arith_selection::number` is gone and both use `number_mem`, which takes
   its width from `snes::number_reach`, as Java's `Selection.number` does. Checked against Java
   with a program that uses $2100, $2115, $4204, $4206, $4210, $4212, $4214, $4216, an array at
   $4300 and the multiplier: identical. The generator itself names only $4202, $4203 and $4216;
   division is a runtime routine.
2. **`HighByteZero` did not know the zero-extended places.** `LInstr::op()` gave the operand
   without its owner. It carries the owner now, and the predicate is Java's `zeroExtended`: truth
   values, byte parameters (the callees' too) and `Selection::clean`.
   - The passes that only change an instruction's width made a new one without the owner. They use
     `LInstr::with_m16`, which keeps it.
   - `with_operand` kept the *old* operand's owner. Where `RedundantLoads` fuses a load with the
     operation after it, `and y` became `and x` with y's owner. With owners in `op()` that would
     have called x clean because y is, and dropped a mask that is needed. It drops the owner now,
     as Java's does with a text; `with_op` takes the one of a typed operand.
3. **`Widths` was kept although the worst case grew.** Both forms are finished and compared, as in
   Java (ADR-6FXZQXQB), with the bounds of the functions called. Two things the comparison needs
   were missing: the bound of a shift's loop (`loop_bound` did nothing, so such a function had no
   worst case at all) and the value ranges in `Timing`'s loop bounds (it used constants only).
4. **Jump tables.** `BranchRelax` is as in Java. `SwitchSelection`'s `to_default` wrote the branch
   over the jump without the mark that allows shortening it.

## Counts

Measured with slices 3t-run (#234) and 3t-marks (#237) merged; "before" is `develop` at 8d5ab9c.

| Task | Pipeline | Before | After |
|---|---|---|---|
| `rustLirDiff`, identical | optimised MIR | 65 of 94 | **80 of 94** |
| `rustLirRawMirDiff`, identical | raw MIR | 83 of 94 | 89 of 94 |
| `rustLirRunDiff`, right | optimised MIR | 86 of 90 | **90 of 90** |

Three of the 94 are skipped in both LIR tasks (interrupt handlers). New, optimised: `bitops`,
`c23_unreachable`, `compare`, `eight_bit_stretches`, `enum_objects`, `enums`,
`global_index_offset`, `inlined_outer_loop`, `loop_bounds`, `loop_collapse`,
`multiply_runtime`, `regress_signed_compare_value`, `regress_x_two_entries`, `romdata`,
`switch_table`. New, raw: `eight_bit_stretches`, `inlined_outer_loop`, `pair_loops`,
`register_part_of_loop`, `regress_byte_high_byte`, `regress_signed_compare_value`.

**No exec test that runs computes a wrong result any more.** The four that did after the marks,
`compare`, `loop_collapse`, `multiply_runtime` and `romdata`, needed the multiplier's bank. The
control, Java's LIR in the same exchange, is right in all 90. Not run: `context_copies`,
`interrupts` and `published`, the three with interrupt handlers.

Each cause was first measured alone, before the marks (34 of 93 then): the registers brought
`c23_unreachable` and `compare`, `HighByteZero` six tests on raw MIR, `Widths` `bitops` and
`enums`, the jump table took `switch_table` from 399 lines of difference to 135. The other tests
needed the marks as well.

## What still differs

Optimised, 11 tests:

- **Register choice (9):** `compare_zero`, `licm_likely`, `mul_by_256`, `pair_loops`,
  `pointer_index`, `register_part_of_loop`, `regress_do_conditional`, `regress_phi_copy_flags`,
  `regress_y_index_range`: the tests that slice 3t-marks traced to the one position Java gives all
  blank lines.
- **`regress_phi_overlap`:** signed compares in the biased form, not ported.
- **`string_h`:** only the path of dampf's own header in the `.dbg` lines. It is also one of the
  two on raw MIR; the other, `strings`, has other values in X and the frame there (not traced).

`HighByteZero` takes a byte's place as clean where `Selection::clean` says so. That needs
constants wrapped to their type (an i8 -128 stored as `#$FF80` is not clean), as they are since
#233.
