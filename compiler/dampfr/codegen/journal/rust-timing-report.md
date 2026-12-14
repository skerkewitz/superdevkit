# rust-timing-report: `.timing.txt`, the budgets and the IRQ's window

"Before" is `develop` at d2465ec6 (#245).

## What there is now

`rust-codegen build` and `compile` write the timing report beside the ROM, byte for byte as dampf does, and
refuse what dampf refuses for its time: a function over its DAMPF_BUDGET, and an IRQ handler whose last
PPU write can come too late after its wait for the horizontal blank. The warnings that nobody checked the
two are gone.

| Part | Port of |
|---|---|
| `src/timing_report.rs` | `writeTiming`, `writeFrameBudget`, `checkBudgets` and `checkIrqWindow` of `dampf.Compiler` |
| `src/backend/module_timing.rs` | `timing`, `contextTiming`, `irqWindows` and `unboundedWhy` of `MirCodeGen` |
| `src/backend/top_lines.rs` | `Timing.topLines` |
| `src/backend/irq_window.rs` | `IrqWindow` |
| `follow_edges` in `src/lir/parser.rs` | `LParser.followEdges` |

`program::compile` hands the report to its caller before the two checks, because their messages point to
it: a refused program leaves `.timing.txt` and no ROM, as with dampf. Both commands go through it, so
neither can leave a check out.

The parser keeps the number of `[[dampf::budget(n)]]` and what SDEVKIT_IRQ_HDMA declares, both in
`ast::Function`. A budget that stands anywhere but in front of a definition, and a SDEVKIT_IRQ_HDMA outside
the IRQ handler or without two constants, are errors with dampf's messages. Rust took all of these before.

## Found on the way

- **Interrupt code that multiplies had no worst case.** `timing.rs` did not know the runtime's two software
  multiplications, which only interrupt code calls. Besides the report, the choice of the width switches
  compares worst cases (`place_and_finish`), and for such a function it compared two unbounded ones and so
  kept the switches. No test or example had another ROM because of it. The test is
  `a_handler_that_multiplies_has_a_worst_case`.
- **Lines of dampf's own headers were empty** in the assembly and the report where no `--headers-dir` is
  given: the text was looked for in a file `<dampf>/string.h`. It comes from the built-in header now. The
  ROM was right. `string_h` showed it, the only exec test whose report differed at first.

## The comparison

| Task | Before | Now |
|---|---|---|
| `rustExamplesDiff` | 12 of 12 ROMs | the same, and 12 of 12 timing reports |
| `rustRomDiff` | 106 of 106 ROMs | 108 of 108 ROMs and timing reports |
| `rustRefusedDiff` | 12 of 12 | 28 of 28, where there is a timing report that too |
| `rustTimingDiff` | 30 in the list, 62 more passed, 4 differed, 2 not compiled, 2 skipped | 97 in the list, 3 skipped |

- The exec tests' reports are compared in `rustRomDiff`, which builds every program with both compilers
  anyway.
- `rustTimingDiff`: the four tests that differed had a block that a branch enters with another width of the
  accumulator than the code above it in the text ends with. The two that were not compiled, `fixed_point`
  and `published`, needed the kit's headers. The three skipped are the programs with interrupt handlers;
  their times are in the reports `rustRomDiff` compares.
- `fixtures/rom/irq_window_fits.c` ends its last write in the last master cycle it may, 108 of 108;
  `fixtures/refused/irq_hdma_takes_the_room.c` is the same handler with one byte more of HDMA. In
  `fixtures/rom/irq_window_calls.c` the wait and the write are in functions that are not inlined, 156 of
  158. No example has an IRQ handler that waits, so these programs are what compares the window.
- `src/timing_report/tests.rs` has the budgets at the worst case itself, one below and one above, and takes
  the worst case from the report, so a change of the code generator does not break them.

By hand, with both programs: the warnings at 6,507 to 7,232 of a worst case of 6,508, and six programs with
`--slowrom`. All the same.

## What differs from dampf

- **How a budget is written.** dampf takes decimal digits only, and reads `0100` as 100. Rust's lexer keeps
  the value and not the text: it takes `0x1000` and `1'000` too, and `0100` is 64.
- A file with a misplaced budget gives dampf's first error; dampf then goes on in the same file
  (`rust-driver.md`, "Errors of a file").
