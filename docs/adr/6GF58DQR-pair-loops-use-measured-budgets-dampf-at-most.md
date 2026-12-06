# ADR-6GF58DQR: Pair loops use measured budgets, DAMPF_AT_MOST deferred

**Context.** In a pair loop (two counted loops, outer over one list, inner over another) a rare
path through the inner body (a hit that kills, drops an item, is collected) is counted in every
pair by the static timing analysis, since the analysis takes the worst case of each round. Er-Tüp's
`collide` is 5.4 million master cycles at worst and a few thousand in play, which makes
`DAMPF_BUDGET` unusable on it. The question "how to express impossible path combinations" has
been open since [timing.md](../timing.md#open-questions); M11 of the roadmap listed
`DAMPF_AT_MOST(N)` (a hint saying "this branch runs at most N times per call, however often the
loop around it runs") or a bound per call chain as the directions to look into.

**Decision.** For now, pair loops use the measured budget already in place: a game guards its
frame with `budget T1 T2` in its `check.txt`, which `ExamplesTest` plays and checks against the
emulator-measured master cycles. `DAMPF_AT_MOST` stays in `hints.md` as a noted but unbuilt hint;
the measured-budget path is kept as the canonical way to express an impossible-paths bound.

**Alternatives.** Build `DAMPF_AT_MOST(N)`: a new macro in `<dampf.h>`, a built-in the parser
recognises (`__dampf_at_most(N)`), a marker on the MIR block, and a change in `Timing.of` that
caps the block's contribution at N visits per call (the loop's worst case becomes `(rounds - N)
× worst_round_without_block + N × worst_round_with_block`). On the PC a counter per call checks
the count. It would let `DAMPF_BUDGET` cover pair loops, which the measured budget cannot (it
only catches overruns in a recorded run, not in paths the run did not reach). The reason to not
build it now: it needs frontend, MIR and timing changes and a PC-side counter, and no example
or game asks for it today. A bound per call chain would need a context-sensitive timing
analysis, more invasive still.

**Consequences.** `DAMPF_AT_MOST` stays unbuilt. The row of M11 that listed it moves to the
"open without a milestone" list of the roadmap: taken up when a measured program's pair loop
cannot be guarded by a measured budget. The measured budget in `check.txt` stays the way to
guard a pair loop's frame; `DAMPF_BUDGET` stays unusable on such a function. Rachael's own
`SDEVKIT_IRQ_HDMA` (ADR-6FVWK4JE) shows the pattern for a later version of the hint: a
declaration the build checks against what actually runs.
