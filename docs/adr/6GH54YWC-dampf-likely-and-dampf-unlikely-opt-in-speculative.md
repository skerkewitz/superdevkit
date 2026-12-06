# ADR-6GH54YWC: DAMPF_LIKELY and DAMPF_UNLIKELY: opt-in speculative LICM

**Context.** ADR-6GGXPSPP measured speculative loop-invariant code motion on an adversarial
probe: 14 % faster on the probe but a 0.06–0.17 % regression on the examples, because
unconditional speculation taxes every loop entry whether the hint helps or not. The project
rule is "correctness comes before speed" (ADR-6F0R64GD) and the bar for a change that measures
worse on any workload is high, so the always-on form was rejected. ADR-6GGXPSPP named
`DAMPF_LIKELY` / `DAMPF_UNLIKELY` as the right next step: the author marks a branch, the
compiler speculates only across the marked edge, the examples stay unchanged.

**Decision.** `DAMPF_LIKELY(cond)` and `DAMPF_UNLIKELY(cond)` are built as hints from
`<dampf.h>`, following the shape of `DAMPF_RANGE`:

- The macros expand to `__dampf_likely(cond)` / `__dampf_unlikely(cond)` on dampf and to
  `__builtin_expect(!!(cond), 1 or 0)` on gcc/clang (plain `(cond)` otherwise). The source
  stays valid C, the hint also benefits host-compiler block layout where it recognises the
  built-in.
- The front end (`AstBuilder.call`) recognises the two built-ins and wraps the argument in a
  new `Expr.BranchHint` node; the value is the inner expression, used anywhere a scalar goes.
- The MIR lowering (`Lower.branch`) unwraps the hint when the condition is lowered and tags the
  resulting `Instr.Branch` with `Instr.Hint.TRUE` (DAMPF_LIKELY) or `Instr.Hint.FALSE`
  (DAMPF_UNLIKELY). A hint in a non-branch context (`x = DAMPF_LIKELY(y > 0)`) just carries the
  value; the Branch tag only lands on the branch that actually chooses between the true and the
  false path.
- `dampf.mir.Licm` reads the hint: a block that is the likely successor of a tagged branch in
  an already-speculatable block is itself speculatable, so pure invariants (`ptradd`, cast,
  arithmetic without multiplication or division, shifts by a constant — `movable`) are hoisted
  from it to the preheader. Loads still need the stricter "every round" rule, since an extra
  read before the loop runs could touch memory the loop would not.
- A wrong hint changes nothing but the cost of the speculation (the hoisted work runs on every
  loop entry; if the branch is almost never taken, that is a small waste), never behaviour.
- The naive backend ignores the hint.

**Measured.** The adversarial probe from ADR-6GGXPSPP with `DAMPF_LIKELY` on each conditional
drops from 94,586 to **81,344 master cycles (−14.0 %)** — essentially the full gain of
always-on speculation, without touching workloads that do not use the hint. The eleven examples
(`catchme` through `steinschlag`) all match the baseline to the master cycle; the MIR-backend
output hashes (`BackendOutputTest`) change only for `exec/licm_likely.c`, the new exec test
that exercises the hint. All 1293 compiler tests pass.

**Alternatives.** Keep the always-on speculative LICM of ADR-6GGXPSPP. Rejected: the 0.06–0.17 %
example regression is a loss on code that already works, which violates the project rule.
Build profile-guided LICM instead (read per-block counts and only speculate where the branch is
hot). Not rejected: it is the natural next step and reuses the same `Instr.Hint` field (a
profile loader would set the tag automatically); the hint ships first because it is small,
useful immediately for the game, and lets the author say "I know this branch is hot" without
having to run a profile. Build `__builtin_expect` only (no custom name). Rejected: the rest of
the hints are named `DAMPF_*`, consistency matters for a user reading the catalogue.

**Consequences.** M12 gains a per-hint lever instead of a per-pattern code change. The game
can mark the hot branches of `oam_add`, `evaluate` and the bubble loops with the hint and
measure the gain directly; where the hint matches the real frequency, the pointer-rebuild cost
inside `if`s disappears. The follow-up open on the dampf side: block layout should also use
the hint so the taken branch falls through without a jump. The existing
`LicmTest.invariantCodeMovesBeforeTheLoop` keeps its conservative assertion (no `xor` hoisted
from the untagged rare branch); a new test
(`LicmTest.aLikelyBranchLetsInvariantHoistFromTheRareSuccessor`) covers the opt-in case. The
exec test `exec/licm_likely.c` plays the hint through dampf and the PC.
