# ADR-6GGVXQK8: M12 rows 13, 14, 15, 16 — synthetic probes do not reproduce BB's bad codegen

**Context.** The M12 plan (ADR-6GF8FHNB) lists rows ordered by likely gain. Rows 13, 14, 15
and 16 report measured gains on Blubber Blasen (the game): row 13 saves 3,010 master cycles a
call in `evaluate` by using `LDA a+10,X` for the second field array of a struct; row 14 saves
1.7–1.9 % by not copying global pointers into the frame; rows 15 and 16 similarly sit in
`evaluate` and `oam_add`. The autonomous-runs protocol asks for a measured commit per row; the
game is not in this repository (ADR-6F60Z819), so the examples are the only in-repo workload.

A session on 2026-12-05 tried to reproduce each row's bad codegen with a synthetic exec test,
using BB's own code as inspiration (reading BB's folder is allowed; writing is not,
[memory: blubber-blasen-location]). What was found:

**Row 13 (constant field offset).** BB's `cpu.c` has a `Danger` struct
(`int16_t xy[2*SAMPLES]; uint8_t reach;`) accessed in `room_at` as `d->xy[k]` (offset 0),
`d->xy[SAMPLES+k]` (offset 10), and `d->reach` (offset 20). A probe with the same struct and
access pattern — even made large and called from multiple sites to defeat inlining, even
compiled with `--opt-limit 5` to stop before `Inline` — produces zero `sta z:dampf_ptr`
instructions; dampf emits `lda _dangers,x` for all three accesses with the index precomputed
in the frame. The 24-bit-pointer path the roadmap describes is not triggered.

**Row 14 (pointer globals).** Across `examples/` and `lib/`, three global pointer variables
exist (`splash_out`, `waves`, `checkpoints`); the second and third assign different root
objects at run time, failing the single-root precondition `PointerParams` needs. Zero
`lda _global; sta z:dampf_ptr; ... lda [dampf_ptr],y` sequences exist in any example's
generated assembly — the `dampf_ptr` loads that do exist (ertuep: 10 sites, modes: 4) all come
from pointer **parameters** (frame → DP), not from pointer **globals**.

**Rows 15 and 16** were not probed in detail in this session, since 13 and 14 were enough to
establish the pattern: the game's hot functions see codegen that the examples (and synthetic
probes derived from the game's source) do not.

**Decision.** The four rows stay in M12 as the plan ADR lists them, but the autonomous-runs
protocol cannot be honoured on them in this repository: there is no workload here where the
bad codegen the rows target can be measured. Any attempt to implement them here would ship
compiler changes whose benefit cannot be verified on the kit's own tests. The rows are taken
up by a session that can benchmark BB directly (building BB with a locally-modified dampf and
running `tools/snesbench` in BB's folder as the kit's owner), or when a measured example grows
one of the patterns.

**Alternatives.** Build BB from within this session to measure. Rejected: the project's rule
says never write in BB's folders ([memory: blubber-blasen-location]). Ship the compiler
changes blind, hoping they help and relying on the user to revert if BB regresses. Rejected:
without a measurement loop, a change that does nothing on our tests may still slow BB down for
reasons dampf's static analysis does not predict (block layout, register pressure, cache
effects); past rows 4 and 8 showed this risk. Strip the four rows out of M12. Rejected: they
were measured in the game before and the measurements may still hold; the right move is to
measure, not forget.

**Consequences.** M12 rows 13, 14, 15 and 16 wait for a workload that reproduces each row's
codegen. The plan ADR (ADR-6GF8FHNB) stays as-is for the other rows; its order of attempt
does not change. The in-repo targets that advance M12 without BB are the rows whose patterns
the examples exhibit: row 11's small folds, row 7's calling convention, row 9's value-range
narrowing on array bounds, and the secondary M12 items (32-bit arithmetic through registers,
the IRQ register-write change, the hardware divider, profile-guided inlining).
