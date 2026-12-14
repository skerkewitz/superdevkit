# rust-speed: the compiler's own speed

"Before" is `develop` at 98f3b06b (#248). Nothing here changes what the compiler writes.

## Where the time went

The LIR passes and the register choice asked the same questions again and again, and every answer was
made of copied strings. Java answers them once, or holds references. In order of what they cost:

| What was done again | Now |
|---|---|
| An instruction parsed its operand and looked up its opcode at every question, and a copy copied its strings | `lir/instr.rs`: both are found when it is made; a copy shares them. Names are interned (`lir/name.rs`) |
| The ways between the blocks (`LFunction::successors`) were built, with a map of all labels, for each candidate of the register choice and twice in each dataflow | `Round` and `Flow` in `register_choice.rs` hold what a round knows; `LFunction::predecessors` takes the successors |
| Five copies of the same backward dataflow | `lir/liveness.rs`, once for the flags, A, X and Y together |
| `Widths` built the same ways for every instruction that may run in 8 bits | once, and its tables go by the instruction's number |
| The place of a value was searched in a list | `place_colouring::Places`, a map |
| A block of `Ranges` copied its dominator's maps, and the edges into φs were judged in every round | shared until a block learns something; the edges once |
| Each line comment read the C file from its start | `visitor_driver::SourceLines`, once for a module |
| What A, X and Y hold was copied at every instruction | `reg_contents::step` changes it in place |
| The standard hash function | `dampf_rs::collections`, for maps and sets in all crates |

## What to keep in mind

- `LInstr` cannot be changed: the `with_...` functions make another one. That is what makes sharing safe.
- `successors`, `flags_live_out`, `entries` and the like compute at every call. A loop over candidates or
  instructions asks before it starts, and again only after the code changed.
- `LInstr`, the lines and the facts of `Ranges` are in `Rc`s. Functions in parallel would need `Arc`.
- The order of a map's entries is another one with the new hash function, and no output changed with it.

## Measuring

`dev/rust_speed.sh` compares with Java and with an older build, times and files. What is left is spread
out: no function has more than 5 % of its own in the largest example. The largest part is still
`register_choice::run_parts`, which finishes the whole function after each step to judge its worst case, as
Java does.
