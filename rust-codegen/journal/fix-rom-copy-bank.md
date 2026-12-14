# fix-rom-copy-bank: what MVN reads, writes and costs

A bug fix in Java dampf and in the port at once, from the change that introduced MVN for struct
copies (ADR-6GHN6628). The port had copied every bug but the last faithfully, so the gates were
green all the time: they compare with Java, and only a program that is compared with the PC shows
such a bug. `rustLirRunDiff` does that, but no exec test copied 8 bytes out of ROM.

| Java | Rust | What |
|---|---|---|
| `lir.BlockMoves` (new) | `lir/block_moves.rs` (new) | the bytes of every MVN, by a data flow of the constants in A, X and Y |
| `Timing.cost`, `lineCosts` | `timing.rs` `cost_of`, `line_costs.rs` | an MVN costs its cycles per byte; no worst case without the number |
| `MemorySelection.moves`, `bankOperand` | `memory_selection.rs` `moves`, `bank_operand` | `#^symbol` as the source bank of constant data |
| `MasterCycles.of` | `master_cycles.rs` `of` | one access to the ROM, one to WRAM for each byte |
| `SelectionPlan.clobbersX` | `selection_plan.rs` `clobbers_x` | an MVN in a loop: the counter does not stay in X |
| `HighByteZero.narrows` | `high_byte_zero.rs` `narrows` | an MVN never goes into an 8-bit stretch: it leaves A at `$FFFF` |
| `LBlock.endsAtLabel` | `LBlock::ends_at_label` | a label after a copy starts a new block |

`LInstr` has no identity in Rust, so `block_moves::bytes` is keyed by block and item, and
`timing.rs` carries the number next to the instruction in `LItemRef`.

In Java the last row is about `LCopy`, a φ copy that is not yet code. The port writes a φ copy as
two instructions at once, so it did not have that crash; its `LMark`s are in the rule all the same,
to keep the blocks the same on both sides.

`IrqWindow` also counts MVNs per byte now, and so does `irq_window.rs`, which came from another branch:
`fixtures/refused/irq_copy_before_write.c` has a struct copy between the wait and the write.
