# ADR-6GF8FHNB: M12 plan — per-row state at the start of the branch

**Context.** M12 (fine tuning: what was left of M4 and M9, until the frame budget is met) has 13
numbered rows plus 8 secondary items in docs/roadmap.md. Each row is a day or more of careful
compiler work with measurement before and after, since several ideas that looked promising
measured zero or worse (the "tried and rejected" list of optimizations.md). The rows are ordered
by likely gain; several are high-effort pieces that touch selection, LIR passes or MIR passes.
This record is written at the start of the `m11-m12` branch, after M11's rows were done, so a
future session continues from a known state instead of a fresh survey. It does not decide a row;
it records what each row needs and what its entry point in the code is, so the "autonomous runs"
protocol ([memory: autonomous-runs]) can pick one up.

**Decision.** M12 is attempted row by row on its own worktrees (one per row, from the latest
`develop`), with `dev/bench_examples.sh` measured before and after, as the autonomous-runs
protocol asks. Attempts that measure worse are reverted and reported in the pull request's
description. No row is prebuilt in this planning record; each gets its own branch and pull
request.

The order of attempt, which keeps the roadmap's order by gain:

- **Row 11 (low–medium, <1 % each):** small folds, `<<8` as a byte store, `MVN` for copies and
  `memcpy`, unrolling by hint. Entry: `dampf.mir.Simplify` for the folds; `dampf.lir.Peephole`
  and `dampf.backend.ArithSelection.shiftA` for `<<8` and `MVN`; a new MIR pass for unrolling
  (which `DAMPF_TRIPS` may enable, [hints.md](../hints.md)). The already-built pieces (constant
  array element at a constant index; `x * 256` as `XBA`) are in history.md. The `(v >> 6) & 1`
  and the stepped `(i + 1) * 23` folds from the 2026-11-27 study are concrete starting points.

- **Row 13 (low–medium, 0.9 % measured):** a constant field offset as the displacement of an
  indexed access. Today a struct field at offset 10 is reached by building a 24-bit pointer in
  the frame (`LDA [dp],Y`); it should be `LDA a+10,X` where X scales the index. Entry:
  `dampf.backend.Selection` — the pattern "LEA of (base + i*size) + K → emit indexed load with
  (base+K),X". `evaluate` of the 2026-11-27 study saves 3,010 master cycles a call this way;
  check `oam_add` and the game's pair loops for the same pattern.

- **Row 7 (medium, <1 %):** calling convention — first argument in A, `JMP` for tail calls.
  Entry: `dampf.backend.Selection.callSite` and the runtime's calling convention
  ([ADR-6FMATG2V]). `oam_add` saves about nothing (tail-calls none and reads its first parameter
  last); the gain is spread across many small callees. A revert is likely if the measurement
  does not bear out the 1-3 % older estimate; the revised <1 % is already pessimistic.

- **Row 14 (medium, 1.7–1.9 %):** pointer globals without a copy into the frame. Today a global
  pointer is copied into the direct page every call (`LDA [dp],Y` needs it there). For a
  pointer that provably points only into one object, it can become a 16-bit offset in the frame,
  the way `PointerParams` does for parameters. For the general case, a direct-page place of its
  own (what `DAMPF_DP` would ask for). Entry: `dampf.mir.PointerParams` (extend to globals) and
  `dampf.backend.PlaceColouring` (reserve DP for the pointer).

- **Row 15 (medium, 1.4 %):** loop-invariant code across a loop nest; invariant loads through a
  pointer parameter, unswitching on an invariant condition, skipping a loop nest when its inner
  loop runs 0 times. Entry: `dampf.mir.Licm` (today it moves only loads from the loop's head or
  of a global, and only instructions every round passes). The `evaluate` analysis of 2026-11-27
  is the concrete test: two field reloads, an inner loop bound recomputed every round, three
  invariant conditions tested every round.

- **Row 16 (medium, 1.1–1.3 %):** jump threading over flags and φs of constants past blocks
  that do other work, and conditions an earlier test already decided (correlated conditions).
  Entry: `dampf.mir.Simplify` — today it threads a branch on a φ of constants only where the
  block does nothing but branch. A chain of constant returns as a lookup table is a separate
  idea (89 master cycles in `oam_add`).

- **Row 9 (medium, 1–2 %):** value ranges from array bounds. An index into an array needs no
  range for its access since M9 (ADR-6F8NBESR), but the value ranges do not learn from that
  access yet. Entry: `dampf.mir.Ranges`. Also unlocks tighter loop bounds (a `for (i = 0; i <
  count; i++)` over an array of 32 is bounded by the counter's type, 255, where a walk with
  `&a[i] < &a[count]` gets 32). The gain is both runtime (fewer masks) and timing (tighter
  worst cases, which `DAMPF_BUDGET` can rely on).

- **Row 3 (high, about 0.5 %):** 8-bit stretches with B (the high byte of A) known to be 0.
  Today `HighByteZero` runs the 8-bit code where B is known 0 from the cut's result; the cut
  does not know B itself. Entry: `dampf.lir.Widths` and `dampf.lir.HighByteZero`. A `SEP` placed
  where B is known 0 lets later 8-bit code drop masks. Needs care: a 16-bit instruction can
  make B unknown that an 8-bit one would keep, so an exact cut has to count on B.

- **Row 2 (high, 2–4 %):** register allocation — values in A, X and Y across instructions
  instead of in direct-page places. Entry: `dampf.backend.PlaceColouring`,
  `dampf.backend.Selection.findXCounters` and `findYIndexes`,
  `dampf.backend.FrameLayout`. The remaining pieces are the counter beside an offset in a loop
  with a rare `switch`, stores whose value A loses before the block ends, values live across
  calls and long stretches, and a scheduling cost model. ADR-6FGF7X0N on `FrameLayout`'s
  predictions is the current constraint.

- **Row 5 (high, 2–4 %):** 8-bit index registers with arrays aligned to pages. Needs the X flag
  followed across the function and a memory-map pass that aligns arrays to 256 bytes where the
  code benefits. Entry: `dampf.lir.Widths` (X flag), `dampf.backend.VariableBanks` (alignment),
  `dampf.target.SnesTarget` (memory map). The row depends on row 3 (8-bit stretches) for the
  flag tracking.

- **Row 4 (high, 5–10 % in the bubble loops of the game):** arrays of structs as one array per
  field, `DAMPF_SPLIT`. Needs an HIR pass to do the transformation on types the hint names. The
  layout then differs from the PC, so a subset decision or a hint keeps it opt-in. For the
  examples, a loop that moves two fields of every element gains about 12 % (the spelling
  families `struct-fields` and `field-arrays`), but the game's pair loop and sorted list measured
  worse. Entry: a new MIR pass `SplitFields`, and the frontend macro `DAMPF_SPLIT`. The row is
  taken up when a measured loop asks for it, as the roadmap says.

- **Row 10 (high, 1–3 %):** superoptimizer for short hot sequences. A separate project. Entry:
  a new tool in `compiler/src/main/java/dampf/super/` that enumerates instruction sequences and
  checks them against a reference. The gain is spread thin.

- **Row 8 (low, measured 0.7 % slower):** the block layout by a profile by default. Today opt-in
  (`--block-counts`, `dampf bench --profile`). Measured slower on the game in a 2026-11-27 run;
  why is not known. Before this becomes the default, the regression has to be understood, which
  may uncover a bug in `BlockLayout` or `Weights`. Entry: `dampf.backend.BlockLayout`,
  `dampf.backend.Weights`.

Secondary M12 items, same approach:

- **32-bit arithmetic and ordered comparisons** going through registers instead of frame slots
  (the C style guide's `slow-32-bit`). Entry: `dampf.backend.ArithSelection` and its 32-bit
  paths; the runtime routines. Each 32-bit operator costs 300+ master cycles today.
- **Profile-guided inlining**, and code size spent for speed where the profile says it is hot.
  `oam_add` copied into its five hottest call sites takes 1.3 % off the work. Entry:
  `dampf.mir.Inline`; needs profile loading (`--block-counts` already exists for layout).
- **`--tune` option** that tries parameter sets (inlining limit, block order) on the user's
  program and keeps the fastest, each checked against the PC. Entry: a new driver in `dampf.util`.
- **Transforming hints**: `DAMPF_TABLE`, `DAMPF_PIN_X`, `DAMPF_LIKELY` / `DAMPF_UNLIKELY` and the
  others ([hints.md](../hints.md)). One pass each, taken up when the hint measures a gain.
- **Faster code for a register write** in the IRQ (`sdevkit_reg_write_twice`): `xba` instead of
  a second load. Takes 7 cycles off; a small change in the runtime assembly.
- **The CPU's hardware divider** (16 by 8 bits) for a division by a variable whose divisor fits
  a byte. Entry: `dampf.backend.ArithSelection` and the runtime. Replaces the intrinsics planned
  in M10 (dropped 2026-11-24). Few programs divide by variables on a hot path.
- **Subset decision 3**, 16-bit pointers into RAM ([subset.md](../subset.md)). A pointer that
  provably points only into bank `$7E` takes 2 bytes; more plumbing work than row 14, which
  does the same at the frame copy. Decided and built when a measured program shows the gain.
- **Subrange types** (`DAMPF_RANGED`, `DAMPF_AS`, [subrange-types.md](../subrange-types.md)).
  Only when a profile shows a hot value whose range dampf cannot infer.

**Alternatives.** Attempt all rows in one branch with shallow commits: rejected. The autonomous
runs protocol asks for a verified-and-measured commit per step ([memory: autonomous-runs]), and
several rows would need their own `./gradlew build` and `dev/bench_examples.sh` to measure, which
takes 10–15 minutes per attempt; batching them hides regressions and makes a revert costly. Drop
rows that measured zero on the game solo (rows 8, 7 of the 2026-11-27 estimate): rejected, since
each was re-measured after the November round of changes and may measure different today.

**Consequences.** The `m11-m12` branch merges M11's rows and this plan ADR; M12's rows are
picked up one at a time from fresh worktrees off `develop`, each with its own pull request and
benchmark numbers. The branch stays open until M12 is decided to be done enough for a release.
Rows that measure a loss are reported in their pull requests and their changes reverted; the
reasons are added here for the next person looking. Where a row needs a decision outside the
compiler (`DAMPF_SPLIT`, subset decision 3, which hints to build), the decision becomes its own
ADR as it is made.
