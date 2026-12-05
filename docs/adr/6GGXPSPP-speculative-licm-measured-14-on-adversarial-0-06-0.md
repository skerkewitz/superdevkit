# ADR-6GGXPSPP: Speculative LICM — 14 % on adversarial probe, 0.06–0.17 % regression on the examples

**Context.** ADR-6GGVXQK8 recorded that M12 rows 13, 14, 15, 16 could not be reproduced with
synthetic probes modelled closely after Blubber Blasen's `cpu.c`. The user asked for a "best
case" probe designed to expose each row's missed optimization and measure it directly. One such
probe was written: a non-inlined function that reads two array fields of a struct (`p->a[i]`,
`p->b[i]`) inside loops with conditional accesses, with several callers passing distinct roots
so `PointerParams` cannot compress the pointer. Inside, every `if`-branch that reaches `p->b[i]`
rebuilds the pointer `p + 10` (the offset of field `b`) — six bytes of arithmetic plus a store
to the frame — instead of hoisting the invariant computation once. `Licm` leaves it in place
today because its rule is strict: only instructions in blocks every round of the loop passes
through are hoisted.

**Decision.** `Licm` stays as it is: speculative hoisting from blocks only sometimes reached is
not a win on the kit's workloads, even though it would help a probe crafted against it. The
opportunity waits for profile-guided hoisting, where branch frequency decides.

The experiment: `Licm.movable` already lists the pure instructions (`ptradd`, cast, arithmetic
except multiplication and division, shifts by a constant). Removing the "only in `every`"
restriction for those instructions compiles. Measured:

| Program | Baseline (develop) | Speculative LICM | Delta |
| --- | --- | --- | --- |
| adversarial probe `licm_speculative.c` (MIR backend) | 94,586 mc | 81,164 mc | **−14.2 %** |
| catchme | 45,545 | 45,624 | +0.17 % |
| ertuep | 126,798 | 126,872 | +0.06 % |
| schach | 359,629 | 359,616 | −0.004 % |
| gruft, hello, mandelbrot, mode7, music, steinschlag | unchanged | unchanged | 0 |
| modes | 52,977 | 52,979 | +0.004 % (busiest: −0.33 %) |

Two existing tests enforce the conservative behaviour, correctly:

- `LicmTest.invariantCodeMovesBeforeTheLoop` asserts a `xor` in a rare branch is NOT hoisted
  (line 51: `assertTrue(!moved.contains("xor") ...)`).
- `BackendOutputTest` recorded 49 changed output hashes with the speculative change.

The regressions on catchme (+0.17 %) and ertuep (+0.06 %) come from exactly the trade-off the
`LicmTest` comment names: the hoisted work pays its cost on every loop entry even when the
branch is rarely taken.

**Alternatives.** Ship speculative LICM anyway, accept the small example regressions for a
large gain in some BB-shaped code. Rejected: the kit's rule is "correctness comes before
speed" ([ADR-6F0R64GD]) and the bar for a change that measures worse on any workload is high.
Add `DAMPF_LIKELY` / `DAMPF_UNLIKELY` and let the author mark hot branches, then hoist
speculatively only across `UNLIKELY` edges — a reasonable next step when the hints are built
([hints.md](../hints.md)). Add profile-guided LICM once a profile loader exists for the
inlining decisions ("also in M12" of [roadmap.md](../roadmap.md)): the same profile can drive
LICM, the examples would not regress because their profiles show the "rare" branches rarely.

**Consequences.** Row 15 of M12 ("loop-invariant code across a loop nest, unswitching on an
invariant condition, and a loop nest skipped when its inner loop runs 0 times") stays open for
the profile-guided variant. The adversarial probe and the LICM cycle numbers stay in this
record as the concrete reference for the next attempt. Together with ADR-6GGVXQK8, this
confirms: the game-side gains the roadmap measured in `evaluate` and `oam_add` come from
patterns the kit's examples do not have; a fix that helps the game without hurting the
examples needs profile data or a hint, not a static code change.
