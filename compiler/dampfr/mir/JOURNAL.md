# rust-mir journal

The honest log of what took how long and what hurt. Successor of `rust-spike/JOURNAL.md` for
the MIR track (Track C of the Java→Rust rewrite). Slice-1 ran under the slice-1 branch and is
captured in PR #177; this file starts with slice-2.

## What the compare_sum-opt slice ships

Closes the last `rustMirOptDiff` gap: `compare_sum` now matches Java's post-optimiser MIR
byte-for-byte. The list grows from 91 to 92 of 92. Two bugs, both in the CompareSum area of
the Rust port:

- `rust-mir/src/passes/compare_sum.rs` — `split()` repointed `b → fits` in the then/else
  blocks' `preds`, but `f.add(fits, branch)` (which updates successors' preds for new
  terminators, matching how the rest of the IR works) then added `fits` a second time. The
  verifier flagged the duplicate (`predecessor list [b45_fits, b45_fits, …]`) and the
  pipeline bailed out of optimise. The Java reference *removes* `b` from preds instead of
  repointing — the subsequent `fits.add(new Branch(...))` adds it back as one entry. Changed
  the one line to `preds.remove(k)` to match.
- `rust-mir/src/optimizer.rs` — the inner per-function pass loop must rerun after
  CompareSum changed a function, so the leftover 32-bit `sext`/`add` of the original compare
  are DCE'd and the new SLE/SGE limit test is canonicalised to SLT/SGT. Java's
  `if (r.pass("CompareSum", f, ...)) r.function(f);` does this; the Rust port called
  `compare_sum::run(f)` and ignored the return value, so the clean-up never ran. Now the
  return flag feeds a `function_rounds(m, i, &writes, true)` rerun.

### Changes

- `rust-mir/src/passes/compare_sum.rs` — `split()` drops `b` from the then/else preds
  instead of repointing it to `fits`. One-line change plus a 3-line comment on *why* it
  matches the Java reference.
- `rust-mir/src/optimizer.rs` — the CompareSum post-pass now reruns `function_rounds` on any
  function CompareSum changed, matching Java's `r.function(f)` in `Optimizer.run`.
- `rust-mir/opt-known-passing.txt` — adds `compare_sum`. The entry already sat in the three
  non-opt lists from earlier slices.

### Port gotchas

- **Pred-list bookkeeping convention.** Java keeps block preds in sync *through* `Block.add`
  / `Block.remove` of the terminator: the branch's successor edges are what `preds` reflects,
  so a transplant of a successor from `b` to `fits` is "remove the old pred, then add the new
  terminator — which adds the new pred for you." rust-mir's `Function::add` follows the same
  convention. The CompareSum port had repointed `preds[k] = fits` *and* let `f.add` add
  `fits` again — belt and suspenders on the same step, which is the duplicate-pred bug.
  Rule of thumb: when you're about to hand a successor block to a new terminator, only cut
  the old edge; the add call will supply the new one.
- **CompareSum needs its own clean-up round.** CompareSum splits a 32-bit compare into a
  16-bit range test + a 16-bit compare and drops the old compare, but the sext/add that fed
  the old compare stay behind — they're legal, just dead. Simplify's SLE→SLT canonicalisation
  and DeadCode's purge of the orphaned sext/add are what turn CompareSum's output into the
  byte-identical form Java emits; forget the rerun and both show up in the diff.

## What the Lower-rest slice ships

Closes the one Lower-local gap the frontend-gap slice left on the table
(`compound_side_effects` on the text diff) with a three-line constant-fold in
`promote_to_i32`. `rustMirTextDiff`, `rustMirRunDiff` and `rustMirAnalysisDiff` all grow from
88 to 89 of 92; `rustMirOptDiff` was already at 88/88 since the extra zext folds post-opt
anyway. The remaining 3 — `context_copies`, `interrupts`, `published` — are both-skipped on
every harness because they use `DAMPF_INTERRUPT(...)` handlers; the Rust frontend
(`rust/src/parse.rs`) only tracks a program-level `has_interrupt_handler` flag and both
`rust-mir`'s CLI and `java-side/Mir{Text,Globals}.java` exit 2 on it. Growing coverage past
this point needs frontend work — per-function interrupt kind, context-copy materialisation
(ADR-6FQ4NSHE), interrupt prologue/epilogue in Lower, dropping the driver skips, and for
`published` the `SDEVKIT_PUBLISH`/`SDEVKIT_PUBLISHED` macros — and belongs in a dedicated
frontend+interrupts slice. Deferred.

### Changes

- `rust-mir/src/lower.rs` — `promote_to_i32` constant-folds when its input is a
  `Value::Const`, matching Java's `Lower.convert` arm `if (x instanceof Value.Const k)`.
  Without the fold, a tracked constant index (e.g. `pair[k]` with `k = 0` after `k++`)
  emitted `zext i8 0 to i32` instead of `Value::Const(i32, 0)`. The post-optimizer text
  already matched because simplify folds the stray cast; only the pre-opt text diff
  surfaced the gap.
- `rust-mir/known-passing.txt`, `rust-mir/opt-known-passing.txt`,
  `rust-mir/analysis-known-passing.txt` — add `compound_side_effects`. Opt already had it
  from the frontend-gap slice.

### Port gotchas

- **promote_to_i32 vs. convert.** Java has only one integer-conversion helper, `convert`,
  and it folds Consts at the top. rust-mir split the index/offset promotion into
  `promote_to_i32` (called by `address_of` for `Index` and by `scaled` callers) and left
  the fold out, so any `Value::Const` index larger than 0 bytes wrote an extra `zext`/`sext`
  cast. Mirroring Java's fold in the single-use helper closes it without touching
  `convert`.

## What the frontend-gap slice ships

Closes the two frontend-gated divergences slice-7 left on the table (`compound_side_effects`
and `licm_likely`). `rustMirOptDiff` grows from 86 to 88 of 92 exec tests matching
byte-for-byte; the remaining 4 are the Lower coverage gaps noted in slice-7 (3 interrupt
tests + 1 Lower frontend-gap) and are out of scope for this slice. The work is on the Rust
frontend (`rust/src/`) and a one-liner on rust-mir (`loops.rs` walk order); no new passes.

### Changes

- `rust-mir/src/lower.rs` — the `BranchHint` arm of `branch` now reads the hint direction
  from the `Unsupported` node's `label` (`"likely"` / `"unlikely"`) and calls the new
  `tag_last_branch` to tag the just-emitted Branch with `BranchHint::True` or `False`.
  Mirrors Java `Lower.branch` + `tagLastBranch`. Before: the hint was dropped and
  `Licm`'s speculative-hoist path (which reads `BranchHint::True` / `False` to add the hot
  successor to its `speculate` set) never fired.
- `rust-mir/src/loops.rs` — `find` now walks the loop blocks FIFO (via `VecDeque`) rather
  than LIFO. Java's `Loops.find` uses `ArrayDeque.pop()` (removes from head) + `addAll`
  (adds to tail): FIFO. The DFS walk the Rust port had gave a different `lp.blocks` order
  on nested shapes, which surfaced on `licm_likely` as the Licm preheader hoisting
  `ptradd` before `zext` (Rust) vs. `zext` then `ptradd` (Java).
- `rust-mir/opt-known-passing.txt` — adds `compound_side_effects` and `licm_likely`.

### Port gotchas

- **Hint channel.** The rust-mir `Op::Branch { hint }` field already existed from slice-5;
  the missing link was the parser carrying `likely` vs. `unlikely` from `__dampf_likely` /
  `__dampf_unlikely` down to `Lower`. The AST's `Unsupported.label` already existed for
  `FunctionName`, so reusing it for the direction avoided an AST shape change (which would
  have dirtied the frontend diff).
- **Loops.find walk order.** The Rust port's `Vec::pop()` is LIFO; Java's `Deque.pop()` is
  FIFO. Both discover the same set of blocks, but downstream passes that iterate the
  `blocks` list (Licm's hoist order, visible in the preheader) depend on the order. The
  fix is a one-line type change to `VecDeque` + `pop_front`.

## What opt-slice-7 ships

Closes six of the eight divergences slice-6 left on the table: four small per-pass bugs on the
rust-mir side (`sink_compares`, `pointer_params`, `simplify` switch fold, `range_checks` phi
equality). `rustMirOptDiff` grows from 80 to 86 of 92 exec tests matching byte-for-byte, which
is the ceiling the current Rust frontend allows (92 minus 4 Lower-gaps minus 2 frontend-gated
divergences detailed below). No new ports — the slice is only bug fixes around the passes
already in place.

### Changes

- `rust-mir/src/passes/sink_compares.rs` — the sunk compare now carries the cmp's `pos`, not
  the branch's. Java (`SinkCompares.run`) uses `c.pos()` on the Cmp it copies; the Rust port
  mistakenly picked `f.nodes[tid.0].pos` (the branch's position). After GVN merges equivalent
  compares across blocks, this pass re-emits the merged compare in every branch's block, and
  the pos drift was visible on `signed_compare`, `pointer_index`, `regress_y_index_range` as a
  one-line SourcePos difference per sunk compare.
- `rust-mir/src/passes/pointer_params.rs` — the `ptradd @root, offset` inserted at a callee's
  entry now carries the function's own `pos` (Java's `f.pos()`, the function definition
  line), falling back to the first instruction's `pos` only when the function has none. The
  rust-mir `Function` has a `pos: Option<SourcePos>` field already populated by `lower_function`.
- `rust-mir/src/passes/simplify.rs` — switch fold wraps the constant operand's bits before
  comparing them to each case. Java's `Value.Const` constructor wraps `bits` to the type's
  width, so its `type.wrap(case) == const.bits` compare is wrapped vs. wrapped; Rust stores
  `Value::Const::bits` unwrapped, and a negative i32 literal like `-100000` would never
  match a case of the same value. Fixes `control`'s inlined `big_switch(-100000)`
  constant-fold from `0` back to `-1`.
- `rust-mir/src/passes/range_checks.rs` — phi operand equality now matches Java's reference
  identity for the "both arms feed the same value" check. Java writes `p.op(ai) != p.op(bi)`:
  `Value.Const` is a record with a fresh instance per lowering site, so two phi arms with
  the same literal are different objects and the check rejects the merge. The Rust port used
  `Value::same`, a structural compare, which accepted two `Value::Const(i8, 1)` in `afloat_s`
  as "same" and merged `x == 2 || x == 3` into `(x & ~1) == 2` — a fine optimisation Java
  leaves unperformed in that function. Restricting the identity to `Value::Instr` and
  `Value::Param` (the two kinds Java reuses) mirrors Java's conservativeness.
- `rust-mir/opt-known-passing.txt` — adds 6 entries: `control`, `pair_loops`, `pointer_index`,
  `regress_phi_copy_flags`, `regress_y_index_range`, `signed_compare`.

### What remains frontend-gated

(Closed by the frontend-gap slice above: both tests now pass and sit in
`opt-known-passing.txt`. The notes below stayed for context.)

Two divergences stay. Both need changes under `rust/src/` (the Rust-side C frontend), not
`rust-mir/`, so they're left for a frontend slice:

- `compound_side_effects` — the global `static const int16_t *walk[2] = { WORDS, WORDS + 3 };`
  lowers wrong on the Rust side. Expected: `global @_walk : 8 = [0: ptr @_WORDS, 4: ptr
  @_WORDS+6]`. Actual: `global @_walk : 8 const = [0: ptr @_WORDS, 4: i32 0]`. Two issues —
  the `WORDS + 3` pointer-plus-constant initialiser folds to zero instead of carrying the
  byte offset, and the array is tagged `const` even though only its elements are
  pointer-to-const (not the array itself). Both are in the frontend's global-initialiser
  lowering (`rust/src/`), not in any MIR pass.
- `licm_likely` — `__dampf_likely` / `__dampf_unlikely` reach `rust-mir`'s `Lower` as
  `Expr::Unsupported { name: "BranchHint", operands: [cond] }` with no direction recorded on
  the node. `rust-mir/src/lower.rs` (lines 797–807) recurses into the condition and drops the
  hint onto a `BranchHint::None` branch, so `Licm`'s speculative-hoist path (which reads
  `BranchHint::True` / `False` to add the hot successor to its `speculate` set) never fires.
  To fix, the Rust frontend has to carry the direction — either split into two `Unsupported`
  names (`BranchHintLikely` / `BranchHintUnlikely`) or attach a bool to the node; then
  `Lower` can translate to `BranchHint::True` on the if-true edge (likely) or `False`
  (unlikely).

### Port gotchas

- **Sink-compares pos.** Java's `SinkCompares` names the field it reads as `c.pos()` on the
  Cmp — easy to miss when porting because the surrounding body also has access to the
  branch and its own pos. The one-liner regression would have surfaced sooner with a dump
  of SourcePos-only diffs; instead it hid behind GVN appearing not to merge in the output.
- **Switch fold wrapping.** Java hides the signed/unsigned-i32 matching trap by wrapping
  `bits` at `Value.Const` construction. Rust's `Value::Const` keeps the raw i64 and
  relies on individual passes to call `ty.wrap` / `ty.signed` on read. For comparisons the
  pass has to wrap both sides.
- **Range-checks identity vs. structural equality.** Java's `p.op(ai) != p.op(bi)` is
  ref identity on records: it rejects semantically-safe merges where two `Const(1)` arms
  would have been equal structurally. The Rust port with `Value::same` was more aggressive
  (and semantically correct) but diverged on `pair_loops`. For byte-for-byte parity the
  port has to copy Java's conservativeness, not improve on it. `Value::Instr` (same
  `InstrId`) and `Value::Param` (same `ParamId`) are the two kinds Java reuses per
  definition; all other `Value` kinds come from fresh records, so treating them as never
  "same" matches Java's identity check.

## What opt-slice-6 ships

Models `Value.Param.known` and `Instr.Phi.known` on the rust-mir side as two side-channel
maps on `Function` (`param_known: HashMap<ParamId, Range>` and `phi_known: HashMap<InstrId,
Range>`), wires them through every consumer and writer, and unstubs `ParamRanges` and
Induction's `phi.known` deferrals. `rustMirOptDiff` grows from 69 to 80 of 92 exec tests
matching byte-for-byte: 11 new entries.

### Changes

- `rust-mir/src/range.rs` — new module, pulls `Range` out of `analysis::ranges` so `mir.rs`
  can carry it without a dependency cycle. `analysis::ranges` re-exports it for every
  existing import.
- `rust-mir/src/mir.rs` — `Function` gains `param_known` and `phi_known` HashMaps. Not
  printed (Java's `Printer` leaves `known` off the MIR text too), not parsed — the field is
  in-memory state only.
- `rust-mir/src/analysis/ranges.rs` — `both()` and `prior_of()` now read `param_known` when
  the value is a `Value::Param`; the Phi branch of `eval()` meets `phi_known` into the
  computed range, matching Java `Ranges.eval`.
- `rust-mir/src/passes/param_ranges.rs` — direct port of `dampf.mir.ParamRanges`, replacing
  the scaffold stub. Builds the call graph, processes callers before callees (reverse
  postorder), joins each callee's k-th argument's range across all call sites, meets with
  any prior `param_known`, writes back when narrower.
- `rust-mir/src/passes/pointer_params.rs` — the new i16 offset parameter gets
  `param_known = 0..size(root)`.
- `rust-mir/src/passes/index_params.rs` — the scaled parameter gets
  `param_known = 0..255 * scale`.
- `rust-mir/src/passes/pointer_offsets.rs` — the new i16 offset phi gets
  `phi_known = 0..size(root)` (within the object, or just past its end).
- `rust-mir/src/passes/induction.rs` — twins merges the known ranges of its two counters;
  reduce writes `phi_known` on every new induction variable (the signed range of `a*i+b`
  from the counter's range, as `Affine::range_of` builds it), joining ranges when a leaf
  shares an existing variable.
- `rust-mir/src/passes/inline.rs` — a copied Phi carries the callee's `phi_known` onto the
  new phi in the caller.
- `rust-mir/src/passes/collapse.rs` — clears `phi_known` for the outer and inner counter
  phis (Java: `o.known = null; x.known = null;`), since their induction-time ranges no
  longer hold after the loops collapse.
- `rust-mir/src/passes/split_words.rs` — `candidate()` now rejects a Phi that carries
  `phi_known` (Java's `p.known == null` guard): a pass that reasoned about its range would
  be broken if we split it into halves.
- `rust-mir/src/optimizer.rs` — matches Java's wiring more closely: `ParamRanges` returning
  true now re-runs the per-function loop, and the second module-level block re-runs the
  per-function loop after `PointerParams` and `ParamRanges` each if either narrowed
  something.
- `rust-mir/opt-known-passing.txt` — adds 11 entries: `asm_functions`, `bank_7f_pointers`,
  `c23_generic_dispatch`, `c23_unreachable`, `enum_objects`, `hint_range`,
  `induction_tests_moved`, `loop_collapse`, `pointer_to_array`, `register_part_of_loop`,
  `returns`.

### Which eight remain, and why

`compound_side_effects` and `control` have divergences in the Rust frontend's
globals/initializer lowering, unrelated to the optimizer. `pair_loops`, `pointer_index`,
`regress_phi_copy_flags`, `regress_y_index_range`, `signed_compare`, `licm_likely` still
diverge at structural rewrites not covered by slice-5's six passes — some of them look
like Induction's affine key choice (the shared-variable key differs on edge-case leaves)
or PointerOffsets reaching through a chain the Rust fixpoint resolves differently. They
fit a follow-up slice.

### Port gotchas

- **Range location.** The `analysis::ranges::Range` type was lifted into `src/range.rs` so
  `mir.rs` can carry `known` fields without a dependency cycle. `analysis::ranges`
  re-exports the type, so every existing `use crate::analysis::ranges::Range` keeps
  working.
- **Side-channel over variant-field.** Java's `Param.known` and `Phi.known` are fields on
  the Param/Phi objects. Rust-mir uses `Op::Phi { from }` as a variant with 133 call sites
  that destructure `from` directly; adding a `known` field would ripple through every one.
  A `HashMap<InstrId, Range>` on `Function` is less invasive and gives the same reads /
  writes with no match changes elsewhere.
- **Inline's phi.known transfer.** Right after `f.nodes.push(new_instr)` for a cloned
  Phi, the new InstrId is known; a lookup of `callee.phi_known.get(ciid)` gives the
  value to copy to `f.phi_known`. No separate pass needed.
- **ParamRanges cache invalidation.** Java caches `Ranges` per caller inside the pass,
  relying on reverse-postorder (callers first) so a caller's `Ranges` is computed from
  its already-finalised `param_known`. The Rust port keeps that invariant and also
  invalidates the cache on any own-param change — belt-and-braces (Java's order makes
  this unnecessary but it is cheap).
- **Optimizer re-run wiring.** With `ParamRanges` now a real pass, the Rust optimizer
  needed to match Java's Java `r.functions()` re-runs after each module-level change.
  Three new re-run points were added (first `ParamRanges`, second `PointerParams`,
  second `ParamRanges`) so narrower ranges reach every Ranges-driven pass.

## What opt-slice-5 ships

Ports the remaining per-function and module-level passes of the Java `Optimizer` pipeline:
**DeadLoops**, **Collapse**, **PointerOffsets**, **CompareSum**, **PointerParams**, and
**IndexParams** — all byte-for-byte. **ParamRanges** is a scaffold stub that returns false
(the rust-mir `Param` has no `known` field yet, so there would be no downstream consumer;
the pipeline slot is wired for the day the field is added). `rustMirOptDiff` grows from 64
to 69 of 92 exec tests matching byte-for-byte: 5 new entries.

### Changes

- `rust-mir/src/passes/dead_loops.rs` — direct port of `dampf.mir.DeadLoops`. Removes a loop
  whose body has no effect, no value used after it, one way out, and a proof it ends from
  constants or from Ranges.
- `rust-mir/src/passes/collapse.rs` — direct port of `dampf.mir.Collapse`. Two nested loops
  over the rows of a table collapse into one; preconditions (one exit per loop, no reads
  across the nest beyond E and the φ starts, END fits the type) match Java step for step.
- `rust-mir/src/passes/pointer_offsets.rs` — direct port of `dampf.mir.PointerOffsets`. A
  pointer φ based in one object becomes a `ptradd object, offset` of a new 16-bit offset
  φ. The structural rewrite matches Java; `φ.known` is omitted (no field in rust-mir),
  same deferral as Induction's.
- `rust-mir/src/passes/compare_sum.rs` — direct port of `dampf.mir.CompareSum`. A branch on
  a 32-bit compare of 16-bit values and a constant splits into a 16-bit test and a
  fit-in-range guard that routes to the known answer when it overflows.
- `rust-mir/src/passes/pointer_params.rs` — direct port of `dampf.mir.PointerParams`. A
  pointer parameter all callers fill from one global becomes a 16-bit offset into that
  object; callers pass two bytes, the callee re-adds the object at its entry. No
  `param.known` (same deferral as above).
- `rust-mir/src/passes/index_params.rs` — direct port of `dampf.mir.IndexParams`. A byte
  parameter whose only uses are `zext → mul(C)` plus unsigned compares becomes the 16-bit
  product; callers pre-multiply. No `param.known`.
- `rust-mir/src/passes/param_ranges.rs` — scaffold stub (returns false). Reasoning in its
  module doc comment: without `Value.Param.known` on the rust-mir side, computing ranges
  would have no consumer. The pipeline slot and Java call order are preserved.
- `rust-mir/src/optimizer.rs` — wires the new passes at the Java slots. Every
  `// MISSING: <Pass>` marker is gone.
- `rust-mir/src/passes.rs` — exports `collapse`, `compare_sum`, `dead_loops`,
  `index_params`, `param_ranges`, `pointer_offsets`, `pointer_params`.
- `rust-mir/opt-known-passing.txt` — adds 5 entries: `dead_loops`, `pointer_offsets`,
  `pointers`, `regress_x_two_entries`, `switch_table`.

### Why only five new entries

The six structural passes all fire; the remaining 19 "not yet passing" tests are
pre-existing divergences, blocked on `Param.known` / `Phi.known` not being modelled on
the rust-mir MIR. Without the narrower parameter ranges that Java threads through its
Ranges analysis, Narrow leaves signed compares as `slt` where Java rewrites them to `ult`,
RangeChecks does not merge adjacent equality branches on a narrowed byte, and so on.
`pointer_index`, `pointer_to_array`, `licm_likely`, `returns`, `signed_compare` and
several others sit in this pile. `hint_range` and `asm_functions` wait on a full `Hints`
analysis port (only `Hints.strip` is wired, not the branch-folding Java does right before
Ranges). `loop_collapse` keeps the pre-existing Induction over-reach from slice 4b, where
the inner-loop's column offset becomes a fresh counter and the collapse pattern no longer
matches. `compound_side_effects` and `control` have divergences in the Rust frontend's
globals/initializer lowering, unrelated to the optimizer.

### Phi.known / Param.known is still the unlock

The deferred side-channel from slice 4b is now clearly the next biggest step: six to
eight more tests should fall in line once the rust-mir MIR carries `Instr.Phi.known` and
`Value.Param.known` and the Ranges analysis reads them (plus a short ParamRanges port
over that). The scaffolded `param_ranges::run` becomes a direct port at that point.

### Port gotchas

- **Collapse**'s outer-phi iteration uses `oh.instrs()` scan order to mirror Java's
  insertion order into `pairs`; Java itself uses a `HashMap` so the output ordering of
  new exit phis depends on JVM identity hashes. In every current test the pairs set has
  one entry (the accumulator), so determinism is not observable.
- **PointerOffsets** resolves the root of each pointer φ to a fixpoint before building
  offsets. The Rust port writes the new offset φ into the block with
  `Function::add` (which also updates predecessor-list metadata) rather than letting the
  phi land in nodes without a block.
- **PointerParams** uses the first-instruction's `SourcePos` for the inserted
  `ptradd @root, offset` at entry, matching Java's `f.pos()` without carrying a
  function-level pos field around.
- **IndexParams** replaces a byte parameter in place (overwrites slot `k`), so every use
  of `Value::Param(k)` keeps working with the same index — only the type changes.

## What opt-slice-4b ships

Ports **Induction** — `dampf.mir.Induction`, 835 LOC Java — on top of slice 4a's Inline.
Wired into `optimizer.rs` at the Java slot inside the per-function loop (right after Licm,
before PointerOffsets). `rustMirOptDiff` grows from 34 to 64 of 92 exec tests matching
byte-for-byte: 30 new entries.

### Changes

- `rust-mir/src/passes/induction.rs` — direct port of `dampf.mir.Induction`. Three stages,
  as Java has them:
    - **twins**: two counters of one loop with the same type, step and start values collapse
      to one — the second's uses are redirected to the first.
    - **reduce**: for every counter and every leaf value it feeds (`a * i + b` built from
      zero-extensions, `+`, `*`, `<<`), a new 16-bit φ in the loop head takes its place and
      steps by `a * c` per round (an Add in the counter's step block). Leaves with the same
      `a * i + b` share one new variable; leaves that differ only by a constant go to a
      cheap Add on top of the base.
    - **sibling**: an 8-bit counter read only by its step and its test, next to a 16-bit
      counter of the loop that is `a * i + b` for constants, moves the test to the sibling
      and goes.
    - **moveTest**: an 8-bit counter without derived variables, with one unsigned/equality
      test against a constant and a 16-bit sibling `o = zext(i) * F`, moves the test to
      `o < N * F`.
- `rust-mir/src/optimizer.rs` — calls `induction::run` at Java's slot between Licm and
  PointerOffsets. The `// MISSING: Induction` marker is gone.
- `rust-mir/src/passes.rs` — exports `induction`.
- `rust-mir/opt-known-passing.txt` — adds 30 entries: `bank_7f`, `byte_loops`, `c23_embed`,
  `compare_zero`, `const_elements`, `divide_known_sign`, `global_index_offset`,
  `indexed_pointer`, `inlined_everywhere`, `inlined_outer_loop`, `loop_bounds`,
  `loop_test_moved`, `mul_by_256`, `multiply_runtime`, `pointer_to_int`,
  `regress_branch_phis`, `regress_branch_reads_phi`, `regress_byte_high_byte`,
  `regress_signed_compare_value`, `regress_x_step_address`, `romdata`, `shift_constant`,
  `split_words`, `string_h`, `strings`, `switch_narrow`, `tables`, `unstored`,
  `x_counters`, `x_stepped`.

### Phi.known is still unmodeled

`dampf.mir.Instr.Phi.known` carries a range the Java Induction pass attaches to every new
variable (so the code generator knows the induction variable never goes negative, and
indexed addressing can use it). The rust Phi representation has no such field, and the
rust `Ranges` analysis does not read one (it even has a comment on that). The port omits
every `phi.known` write: a successor slice will add a side-channel when a downstream pass
needs it. The 30 new tests all match byte-for-byte without it; the 25 that remain are
split between `PointerOffsets`, `CompareSum`, `DeadLoops` and `Collapse`.

### A port gotcha: borrow of `loops` across `reduce`

Java's `reduce` takes a `Loop` and a `Counter` by reference and calls into them and `f` at
the same time. The rust port can't hold a `&l.counters[ki]` across `f: &mut Function`
calls. The fix is to snapshot every scalar out of the counter / loop at the start of
`reduce` (`i_phi`, `step_iid`, `k_c`, `head`, `loop_blocks`, `test`) and pass the `loops`
slice and the two indices (`li`, `ki`) through to the places that still need to read it
(the latch, sibling counters). The outer loop in `run` also collects `(li, ki)`
candidates up front for the same reason.

### Follow-ups

- `PointerOffsets` is the next big unlock; many of the 25 remaining mismatches are
  pointer-into-array rewrites visible in `pair_loops`, `pointer_index`, `pointer_offsets`,
  `pointer_to_array`.
- `CompareSum`, `DeadLoops` and `Collapse` are the remaining per-function slots after
  that.
- Phi.known side-channel (see above) blocks a handful of ranges-dependent tests from
  matching byte-for-byte; add it when the first consumer needs it.

## What opt-slice-4a ships

Ports the module-level **Inline** pass — `dampf.mir.Inline`, 271 LOC Java. Wired into
`optimizer.rs` at the slot Java calls it from (between ParamRanges and PointerParams, with
the follow-up per-function loop that Java runs when anything was inlined). `rustMirOptDiff`
grows from 16 to 34 of 92 exec tests matching byte-for-byte.

Induction (the other half of slice 4 in the original plan) is deferred to slice 4b because
it alone is 835 LOC and worth its own review.

### Changes

- `rust-mir/src/passes/inline.rs` — direct port of `dampf.mir.Inline`. A call of a small
  function is replaced by a copy of its body; callees are visited bottom-up (DFS on the
  call graph, leaves first). Inlined are functions of at most 60 instructions, and
  single-site callees of at most 150 (600 if the call lies in a loop and the callee has no
  loop of its own), as long as the caller stays below 1500. Carries no `phi.known` across
  the copy because rust-mir's Phi has no such field yet; the rust-mir `Ranges` analysis
  also does not read one, so there is no consumer to feed.
- `rust-mir/src/passes.rs` — exports `inline`.
- `rust-mir/src/optimizer.rs` — calls `inline::run` at Java's slot with a `simplify`
  callback that runs the per-function round loop on the freshly-inlined caller (Java's
  `r::function`, ConstLoads still off because the module-level ConstLoads block has not run
  yet). The `// MISSING: Inline` marker is gone.
- `rust-mir/opt-known-passing.txt` — adds 18 entries: `arith32`, `banks`, `bit_select`,
  `c23_bool`, `c23_empty_parens`, `c23_fallthrough`, `c23_maybe_unused`, `c23_nodiscard`,
  `c23_nullptr`, `calls`, `constexpr_objects`, `eight_bit_stretches`, `enums`,
  `fixed_point`, `flags_after`, `locals`, `regress_do_conditional`, `typedef_struct_tag`.

### Why those 18

Each of them had the same MIR difference as its unoptimised form: a `call @helper` where
Java inlines the helper and goes on to see both sides at once (loads folded across the
inlined body, comparisons merged with their caller branches, etc.). Inlining unblocks
them at once because the surrounding per-function passes (Simplify, Gvn, DeadCode,
ConstLoads, …) were already ported in earlier slices.

### A port gotcha: the simplify callback and the borrow checker

Java's Inline.run takes a `Consumer<MFunction>` that Run passes as `r::function`. On the
Rust side the callback has to run `function_rounds(m, i, …)`, which needs `&mut Module`;
but we are mid-walk inside Inline over the module's functions. The clean split: Inline
puts its caller back into the module before calling the callback, and the callback's
signature is `FnMut(&mut Module, usize)` — the index into `m.functions` — so
`function_rounds` can be called directly with no borrow gymnastics on the caller side.

### Follow-ups

- `Induction` + `PointerOffsets` are the next big unlock (slice 4b); the 55 remaining
  mismatching tests are mostly loop-counter rewrites or pointer-offset forms that neither
  Inline nor the slice-3 passes can produce on their own.
- `CompareSum` and `DeadLoops` + `Collapse` are the remaining per-function slots.
- Phi.known is still unmodeled on the rust side. Induction will need a side-channel for
  it (either a field on Instr or a `HashMap<InstrId, Range>` on Function); decide when
  that slice starts.

## What opt-slice-3 ships

Ports the four "small pattern-match" passes that the Java `Optimizer` calls every
per-function round on top of `Simplify` — **ConstLoads + RangeChecks + BitSelect + AbsDiff**,
about 520 LOC of Java in `dampf.mir`. All four are wired into `optimizer.rs` at the exact
slots Java calls them (ConstLoads gated on the same `constLoads` flag Java raises after its
module-level inlining block, which is also now scaffolded here). `rustMirOptDiff` grows from
14 to 16 of 92 exec tests matching byte-for-byte.

### Changes

- `rust-mir/src/passes/const_loads.rs` — direct port of `dampf.mir.ConstLoads`. A load from a
  read-only global at a constant offset, with the access entirely inside the object and not
  crossing an address byte, becomes the folded constant. Handles chains of `ptradd`
  constants on the address; skips volatile loads, pointer-typed loads, and offsets outside
  `[0, global.size)`. Not called in the first per-function round; called at module level
  after the (still MISSING) inline block, and then in every subsequent per-function round —
  the same two-phase gating Java has.
- `rust-mir/src/passes/range_checks.rs` — direct port of `dampf.mir.RangeChecks`. Merges two
  back-to-back branches that test the same value against neighbouring constants into one
  range check. The pass does a manual in-place terminator swap (rather than
  `replace_terminator`) to match Java's edge bookkeeping: cut `a → b`, splice the new
  compare before the old branch, replace the old terminator in the block's instr list,
  append `a` to `out.preds` and copy b's phi operand into the new slot.
- `rust-mir/src/passes/bit_select.rs` — direct port of `dampf.mir.BitSelect`. Rewrites
  `(x & M) ? K : 0` and its inverted form as `x & M` shifted from M's bit to K's bit
  (plus a `xor` first for the inverted case). The φ at the merge becomes the masked bit;
  the branch above goes away when Simplify runs next round.
- `rust-mir/src/passes/abs_diff.rs` — direct port of `dampf.mir.AbsDiff`. A φ that chooses
  `a - b` on one side of a signed compare and `b - a` on the other becomes one `abds a, b`
  (with a constant operand forced to the right-hand side as the code generator wants).
  Recognises `v < 0 ? -v : v` as `abds v, 0`.
- `rust-mir/src/passes.rs` — exports `abs_diff`, `bit_select`, `const_loads`, `range_checks`.
- `rust-mir/src/optimizer.rs` — adds `const_loads_enabled: bool` to `function_rounds` and
  calls the four passes at their Java slot order. The `run` driver now mirrors Java's
  module-level block: a module-level ConstLoads sweep after the (still missing) Inline
  group, with a re-run of the per-function loop when anything folded. SplitWords' rerun
  path now also passes `const_loads_enabled: true`.
- `rust-mir/opt-known-passing.txt` — two new entries: `c23_binary_literals`,
  `c23_digit_separators`. Both read `static const` masks that ConstLoads now folds.

### Why only two new entries

The four passes fire on very specific MIR shapes; most remaining mismatching tests are
blocked on the still-missing `Inline` (callees stay as calls, so BitSelect / AbsDiff never
see their φ-of-two-constants shape, and ConstLoads never sees the loads inside the inlined
body) or on `Induction` (loop-counter rewriting into `mul`). Where the patterns do appear
in top-level code without those blockers, the passes match Java byte-for-byte. The 60-line
diff on `bit_select.c` itself, for example, disappears entirely in the body of the test's
inlined helper — but the surrounding caller block stays a `call @_attr_byte` because Inline
is unported.

### A port gotcha: don't use replace_terminator in RangeChecks

`mir::Function::replace_terminator` detaches every old pred edge and re-adds new ones in
one shot. That is wrong for RangeChecks' in-place swap: the old branch targeted `{in, b}`
and the new one targets `{in, out}`. `replace_terminator` would strip `a` from `in.preds`
and re-append it at the tail, but phi operand indices in `in` still point at `a`'s old
slot — the pred/phi lists desynchronise. The port does the Java-exact dance instead: first
`cfg::remove_edge(a, b)` (also strips phi operands in b), then push the new terminator
into `nodes`, swap it into the block's last-instr slot, and manually append `a` to
`out.preds` with the matching phi operand copied from b's index.

### Follow-ups

- The 76 remaining mismatching tests are mostly blocked on `Inline`. The next big
  unlock is the module-level block (`ParamRanges` + `Inline` + `PointerParams` +
  `IndexParams`), after which the slice-3 passes will fire on many more tests without
  any further change to them.
- `Induction` + `PointerOffsets` are the second-biggest blocker, and the one that fixes
  loops' counter-into-pointer rewrites visible in `tables`, `switch_narrow`, and the
  regress tests.
- `CompareSum` and `DeadLoops` + `Collapse` are the remaining per-function slots.

## What slice-2 ships

- **rust/ crate as the frontend.** The vendored copy under `rust-mir/src/frontend/` is gone;
  `rust-mir` now depends on `dampf-rs` at `../rust` through a path dependency. The old slice-1
  `rustMirDiff` shell harness and `scripts/diff.sh` are gone with it — replaced by two typed
  Gradle tasks.
- **MIR text printer.** `rust-mir/src/printer.rs` is a direct port of `dampf.mir.Printer` and
  matches its output byte-for-byte on every file both sides can lower.
- **`rust-mir mir <file.c>` CLI subcommand.** Prints the MIR text (no passes). The `run`
  subcommand is unchanged in intent; its skip conditions now mirror `MirGlobals.java` more
  closely (requires a defined `test_main`).
- **Two Gradle diff harnesses** under the `rustFrontendDiff` pattern:
  - `rustMirTextDiff` — diffs `rust-mir mir` output against `MirText` (a tiny Java helper
    using `dampf.mir.Lower` + `dampf.mir.Printer`) byte-for-byte on every exec test.
  - `rustMirRunDiff` — diffs `rust-mir run` output against the slice-1 `MirGlobals` helper on
    every exec test.
  - Both are gated on `rust-mir/known-passing.txt`: a listed test must match, a test not yet
    listed is reported informationally. Wired into `check` so a regression on a known-passing
    test fails CI.
- **Label translation.** Java's `AstBuilder` labels every definition as `_<name>`; dampf-rs
  uses kind-tagged prefixes (`_g_`, `_f_`, `_l_`, `_sl_`). `rust_mir::lower::mir_label`
  normalises to the Java shape before MIR sees a label; the same helper is used by the `run`
  CLI so the printed names match.
- **Cargo tests.** `tests/printer_format.rs` asserts the printer's output exactly on a tiny
  hand-built module (so `cargo test` catches a printer regression even when the Java side is
  unavailable). `tests/wrap_semantics.rs` was updated to the new dampf-rs AST.

9 of 92 exec tests are now in `known-passing.txt` for both harnesses:
`bitops`, `c23_binary_literals`, `c23_digit_separators`, `c23_static_assert`, `c23_typeof`,
`compare`, `regress_phi_overlap`, `regress_phi_through_cast`, `wrap8`.

## What opt-slice-2 ships

Ports the three passes that read `Ranges` and together rewrite 32-bit arithmetic back into
8- or 16-bit arithmetic — **Narrow + RangeNarrow + ByteLoads**, about 680 LOC of Java in
`dampf.mir`. All three are wired into `Optimizer::run` at the exact slot Java calls them, and
`rustMirOptDiff` grows from 4 to 14 of 92 exec tests matching byte-for-byte.

### Changes

- `rust-mir/src/passes/narrow.rs` — direct port of `dampf.mir.Narrow`. Width narrowing from
  the types alone: demanded-bits on `trunc (tree) to N`, extended-operands on binaries and
  comparisons, cast-of-cast collapsing, `trunc` on ptradd offsets. The demanded-bits rule goes
  through `φ`s used only by the truncation.
- `rust-mir/src/passes/range_narrow.rs` — direct port of `dampf.mir.RangeNarrow`. Width
  narrowing from the `Ranges` analysis: i32 arithmetic whose operands (and result where it
  matters) fit 16 bits is done in 16 bits; comparisons the ranges decide become constants;
  signed comparisons of non-negative values become unsigned.
- `rust-mir/src/passes/byte_loads.rs` — direct port of `dampf.mir.ByteLoads`. A non-volatile
  i16 load whose uses are high-byte shifts or low-byte truncations becomes two i8 loads at the
  original address and address+1 (little-endian).
- `rust-mir/src/passes.rs` — exports `byte_loads`, `narrow`, `range_narrow`.
- `rust-mir/src/optimizer.rs` — calls ByteLoads, Narrow, RangeNarrow in that order inside the
  per-function round, replacing the three `// MISSING:` markers.
- `rust-mir/opt-known-passing.txt` — ten new entries: `bitops`, `c23_anon_struct`, `c23_typeof`,
  `compare`, `regress_byte_dec`, `regress_local_array_index`, `regress_phi_overlap`,
  `regress_phi_through_cast`, `regress_pointer_index_sum`, `wrap8`.

### A port gotcha: constant bits are pre-wrapped on Java side

Java's `Value.Const` constructor wraps `bits` to the type's width, so `Const(i16, -1)` ends up
storing 65535. The Rust port of `Lower` currently stores the raw i64 (so `-1` stays `-1` in
`Value::Const { ty: I16, bits: -1 }`); the printer calls `ty.signed(bits)` and that normalises
output, which is why `rustMirTextDiff` stayed green. The narrow pass's `zeroWidth` test
`k.bits() < 0x100` compares the stored bits to the unsigned range directly, so to match Java
byte-for-byte the Rust port wraps to the value's type before testing (and wraps the result
when building a new `Const`). Only Narrow + RangeNarrow care today; if a future pass starts
reading `bits` directly it will need the same treatment.

### Follow-ups

- The remaining 75 mismatching tests are mostly blocked on module-level passes
  (`ConstLoads` substitutes `_MASK_HI` etc.; `Inline` folds single-use calls) and on
  `Induction` (loop-counter rewriting into `mul i16 %i, k`). Those are opt-slice-3 and
  opt-slice-5 territory.
- The slice-2 passes do not need the `Hints` output yet — Java's branch-probability-driven
  variants fire during RangeNarrow when the hint drops a cmp outcome entirely, which `Hints`
  already achieves by rewriting `br` to `jump` before `Ranges` runs. No slice-2 change needed.

## What opt-slice-1 ships

Ports the three analyses the slice-plan called out as prerequisites for every narrowing pass
and for the Rust codegen's FrameLayout/Timing — **Ranges + CountedLoops + Hints**, about 1400
LOC of Java in `dampf.mir`. The analyses are read-only, so no pass has new behaviour yet and
`rustMirOptDiff` is unchanged; they are available as `rust_mir::analysis::{Ranges, CountedLoops,
Hints}` for the follow-up slices to call.

### Changes

- `rust-mir/src/analysis/ranges.rs` — direct port of `dampf.mir.Ranges`. Signed and unsigned
  interval for every integer value; joined over φ, iterated to fixpoint with widening after
  `WIDEN_AFTER` changes, then narrowed; conditions on branches tighten operands in the
  dominated subtree; `counted` feeds `CountedLoops` back in as the counter bound. `Value.Param`
  / `Instr.Phi` carrying a `known` interval are not modelled yet — the passes that set those
  (`ParamRanges`, `PointerParams`, `Collapse`, `Inline`, `PointerOffsets`) are out of
  opt-slice-1's scope and the Rust Lower never sets them.
- `rust-mir/src/analysis/counted_loops.rs` — direct port of `dampf.mir.CountedLoops`. Each
  loop of `loops::find` gets its counters (φs of the head whose way back is `add φ, c`), its
  exits (branches on `cmp counter, bound` that every round passes through), and the `runs /
  head_runs / exact_runs / interval` queries built from them. Oracle is a `trait` with a
  `Constants` impl and a `FnOracle` wrapper; Ranges plugs itself in during φ evaluation.
- `rust-mir/src/analysis/hints.rs` — direct port of `dampf.mir.Hints`. Runs Ranges first (so
  the hint ranges land), then folds every `br cmp → unreachable` to a `jump` to the surviving
  side; calls `cfg::remove_unreachable` + `dead_code::run` on the changed function.
- `rust-mir/src/analysis/mod.rs` — public re-exports.
- `rust-mir/src/main.rs` — new `rust-mir ranges <file.c>` subcommand. Lowers, runs
  `Hints::strip`, prints each function's per-instruction `s=... u=...` ranges in block order
  followed by each counted loop's head/counters/exits. Same skip rules as `mir` / `mir-opt`.
- `rust-mir/java-side/RangesDump.java` — matching Java-side driver: runs `Lower.lower`,
  `Hints.strip`, `CountedLoops.find` and prints the same text format. Separate from `MirText`
  / `MirOptText` so those stay unchanged.
- `build.gradle.kts` — `rustMirAnalysisDiff` task registered via the existing
  `registerRustMirDiff` helper; gated on `rust-mir/analysis-known-passing.txt`. Wired into
  `check`.
- `rust-mir/analysis-known-passing.txt` — 88 of 92 exec tests where the two sides' dump
  matches byte-for-byte (3 skip on both sides for interrupt handlers / missing `test_main`,
  the same `compound_side_effects` as on the other three harnesses is blocked on the slice-5
  frontend-const gap).

### Follow-ups

- Slice 2 (`Narrow + RangeNarrow + ByteLoads`) and slice 5 (`Induction`) can now call
  `Ranges::analyze` / `CountedLoops::find` directly. Both will read Ranges at a specific block
  via `at` / `at_unsigned`.
- `Value.Param.known` and `Instr.Phi.known` are still unmodelled. When slice 6 ports
  `ParamRanges`/`PointerParams`/`Inline`, those passes need a Rust-side `known` field on param
  and phi plus matching reads in `Ranges::both` and `Ranges::prior_of`.
- The analyses do not yet participate in the Rust `Optimizer.run`. Wiring them in happens
  when the first narrowing pass that needs them lands.

## What the optimizer scaffold ships

A scaffold that lets a Rust `Optimizer` run on a lowered module, a Java-side driver that dumps
post-optimizer MIR, a third diff harness (`rustMirOptDiff`) wired into `check`, and a plan for
growing coverage one pass at a time. Byte-for-byte parity on **4 of 92 exec tests** today; the
other 85 need passes still to be ported.

### Changes

- `rust-mir/src/optimizer.rs` — direct port of `dampf.mir.Optimizer.run`'s control flow. The
  per-function round loop, the module-level block, the outside-the-loop `SplitWords`→rounds
  cycle, and the final `SinkCompares`+`Schedule`+`Verifier` all call the Rust ports where they
  exist and carry a `// MISSING: <PassName>` marker where they don't. A missing pass is a
  trivial diff for a future slice; it does not rearrange the surrounding code. The
  split-borrow trick (`std::mem::replace` with a placeholder Function) lets Gvn and Licm hold
  `&Module` and `&mut Function` at the same time without cloning the module.
- `rust-mir/src/main.rs` — new `rust-mir mir-opt <file.c>` subcommand. Same input shape as
  `mir`, runs `optimizer::run` on the lowered module before printing. An optimizer panic
  becomes an exit-2 skip.
- `rust-mir/java-side/MirOptText.java` — Java-side driver mirroring `MirText` but calling
  `Optimizer.run(m)` between `Lower.lower` and `Printer.print`. Separate file so `MirText`
  stays unchanged and can still produce pre-opt output for `rustMirTextDiff`.
- `build.gradle.kts` — `registerRustMirDiff` gained a `knownPassingFileName` parameter; new
  `rustMirOptDiff` task uses it to gate on `rust-mir/opt-known-passing.txt`. Wired into
  `check`. `rustMirTextDiff` and `rustMirRunDiff` keep their existing `known-passing.txt` and
  stay green on their 88 entries.
- `rust-mir/opt-known-passing.txt` — four entries where post-opt Java matches post-opt Rust
  byte-for-byte: `c23_enum_underlying`, `c23_generic`, `c23_static_assert`, `sizeof_types`.

### What still needs porting

The scaffold's `function_rounds` inner loop runs Simplify, Licm (with load hoisting), Gvn,
StrengthReduce, DeadCode in Java's order, and `run` runs SplitWords, SinkCompares, Schedule,
Verifier outside it. Everything else Java's Optimizer calls is still `// MISSING:` in
`optimizer.rs`:

| Call slot (where in Java's Optimizer)        | Pass             | Java LOC |
|----------------------------------------------|------------------|----------|
| ~~Per-function round, slot 2~~ (opt-slice-3) | ~~`ConstLoads`~~ | 97       |
| ~~Per-function round, slot 3~~ (opt-slice-3) | ~~`RangeChecks`~~ | 182     |
| ~~Per-function round, slot 4~~ (opt-slice-3) | ~~`BitSelect`~~  | 123      |
| ~~Per-function round, slot 5~~ (opt-slice-3) | ~~`AbsDiff`~~    | 118      |
| ~~Per-function round, slot 6~~ (opt-slice-2) | ~~`ByteLoads`~~  | 93       |
| ~~Per-function round, slot 7~~ (opt-slice-2) | ~~`Narrow`~~     | 346      |
| ~~Per-function round, slot 8~~ (opt-slice-2) | ~~`RangeNarrow`~~ | 243     |
| Per-function round, slot 10                  | `Induction`      | 835      |
| Per-function round, slot 11                  | `PointerOffsets` | 156      |
| Per-function round, slot 15                  | `DeadLoops`      | 135      |
| Per-function round, slot 16                  | `Collapse`       | 228      |
| Module-level, after first round              | `ParamRanges`    | 101      |
| Module-level, after ParamRanges              | `Inline`         | 271      |
| Module-level, after Inline                   | `PointerParams`  | 121      |
| Module-level, after PointerParams            | `IndexParams`    | 175      |
| ~~Module-level, after IndexParams~~ (opt-slice-3) | ~~`ConstLoads`~~ | (shared) |
| Outside the loop, between SplitWords and SC  | `CompareSum`     | 150      |

Analyses depended on by the above:

| Analysis                                     | Java LOC | Used by                                 |
|----------------------------------------------|----------|-----------------------------------------|
| ~~`Ranges`~~ (opt-slice-1)                   | 742      | Narrow / RangeNarrow / FrameLayout / Timing |
| ~~`CountedLoops`~~ (opt-slice-1)             | 602      | Induction / FrameLayout / Timing        |
| `Reachable`                                  | 115      | Compiler driver (not Optimizer) + Inline |
| ~~`Hints`~~ (opt-slice-1)                    | 46       | Narrow / RangeNarrow (branch probability) |
| `PointerRemat`                               | 145      | PointerParams / IndexParams             |

`Returns` is already ported and is not part of this pipeline — Java's `Selection` (codegen)
calls it just before code generation, and the Rust codegen slice will do the same.

### Suggested porting order for follow-up slices

Each slice should pick one or two passes, port them with their dependencies, measure how many
new tests land, and append them to `opt-known-passing.txt`. In rough dependency order:

1. ~~**Ranges + CountedLoops + Hints**~~ — landed as opt-slice-1. 88 of 92 exec tests in
   `analysis-known-passing.txt` match byte-for-byte on the new `rustMirAnalysisDiff` harness
   (3 skip, 1 blocked on the same frontend const-handling gap as `compound_side_effects` on
   other harnesses). The analyses are not yet wired into any pass, so `rustMirOptDiff` is
   unchanged.
2. ~~**Narrow + RangeNarrow + ByteLoads**~~ — landed as opt-slice-2. 14 of 92 exec tests on
   `rustMirOptDiff` now match byte-for-byte (up from 4): the newly covered 10 are `bitops`,
   `c23_anon_struct`, `c23_typeof`, `compare`, `regress_byte_dec`, `regress_local_array_index`,
   `regress_phi_overlap`, `regress_phi_through_cast`, `regress_pointer_index_sum`, `wrap8`.
   The three passes are wired into `optimizer.rs` at the exact slots Java calls them. Most
   remaining mismatches are blocked on module-level passes (ConstLoads, Inline) and on
   Induction, not on the slice-2 trio.
3. ~~**ConstLoads + RangeChecks + BitSelect + AbsDiff**~~ — landed as opt-slice-3. 16 of 92
   exec tests on `rustMirOptDiff` now match byte-for-byte (up from 14). The four passes are
   wired at the exact Java slots; ConstLoads is also wired at the module-level slot Java calls
   it from. The remaining mismatches are mostly blocked on `Inline` (keeps the patterns these
   passes look for behind calls) and `Induction` (loop-counter rewriting).
4. **DeadLoops + Collapse + CompareSum** — the remaining per-function and loop-postlude slots.
   DeadLoops drops loops whose body has no side effects; Collapse is the last reducer.
5. **Induction + PointerOffsets** — the loop-variable passes. Needs CountedLoops from slice 1.
   `Induction` is the single biggest pass at 835 LOC, so it may want its own slice.
6. **ParamRanges + Inline + PointerParams + IndexParams + PointerRemat** — the module-level
   block. Inline is the hard one: it changes the function set, which affects writes_memory,
   which affects Gvn/Licm. PointerParams + IndexParams change function signatures across
   calls; PointerRemat is the helper that keeps callers consistent.

After each follow-up slice, re-run `./gradlew rustMirOptDiff` and append whatever landed in
`newly passing (add to known-passing.txt): ...` to `opt-known-passing.txt`. The harness is
the measurement; each slice's PR description reports the before/after count.

## What slice-5 ships

Slice-5 grows rust-mir's Lower + the Rust frontend's AST to consume the full Init tree and
the remaining expression shapes needed to lower every exec test that Java itself does not
skip. Both `rustMirTextDiff` and `rustMirRunDiff` match byte-for-byte on 88 of 92 exec
tests (up from 22).

Frontend growth (rust/src/):

- **`Program` exposes struct_sizes, struct_fields, enum_sizes.** Populated at the end of
  `program()` from the parser's internal tables. MIR lowering consults these for byte-size
  and member-offset computations.
- **Auto-sizing enums.** The parser picks the narrowest signed/unsigned integer that fits
  every enumerator (matches Java `EnumDef.valueType()`, ADR-6FKZFDJ3). Typedef renaming
  of `<anon-enum>` moves the size entry to the alias.
- **`Stmt::Range` carries the variable + bounds.** DAMPF_RANGE(v, lo, hi) now lowers to
  the same `cmp + unreachable` hint Java emits (`range_hint` in Lower).
- **`Expr::Unsupported` keeps its children.** Adds `operands: Vec<Expr>`, `const_value:
  Option<i64>` and `label: Option<String>`. The AstDump output does not descend into
  Unsupported, so adding fields doesn't change AST dumps. MIR lowering now reproduces:
  `PointerCast` (int-to-ptr + ptr-to-ptr no-op), `PointerToInt`, `PointerDiff`,
  `BranchHint`, `String`, `FunctionName` (via `label` for `_Generic(...)(x)` static
  dispatch).
- **Local brace-init hidden globals.** `uint8_t table[] = { ... };` inside a function
  materialises a `_<func>__<var>__init` hidden global in ROM with the full Init tree,
  matching Java's `AstBuilder.initialize`.
- **String literals** get a `_g__str<n>` label whose MIR-side rendering is `__str<n>`
  (matches Java). Each string's hidden global carries an Init tree with the bytes.
- **Pointer const.** `T *const p` now marks `p` read-only (previously consumed silently).
- **Address init** also handles `Expr::Var` of array type (implicit array-to-pointer
  decay in a global initialiser), `&arr[i]` with constant index, and a string literal's
  hidden-global reference.
- **`[[dampf::interrupt(...)]]`** sets `Program.has_interrupt_handler`; the CLI skips
  these files with exit 2, matching Java's MirGlobals/MirText skip rule.

Lower growth (rust-mir/src/lower.rs):

- `Lowerer` holds a `TypeSizes` reference for size + field-offset lookups. `mtype_of`,
  `pointee_size`, `promote_to_i32`, and the globals pass all pick their widths from the
  per-program tables.
- Non-scalar globals lower to the matching MIR Datum list byte-for-byte: address items
  become `ptr @sym+off` with `mir_label` applied to the target.
- `Expr::Member` lowers to `&base + field_offset`.
- `Expr::EnumConst` / `ToEnum` / `Convert` pick MIR type + source int width from
  `enum_sizes`.
- A bare `Var` / `Index` / `Member` / `Deref` of array or struct type in a value context
  returns its address (implicit decay).
- `pointee_size(Pointer<T>)` is `sizeof(T)` for every T; `stepped(ptr, step)` scales by
  pointee size.
- `range_hint` ports `dampf.mir.Lower.rangeHint`.
- `remove_unreachable` skips op remaps on instructions in dead blocks (used to panic when
  a switch case was dropped as unreachable).
- `assign()` of a struct `Copy` returns `None`; the enclosing `value()` propagates that
  `None` rather than `expect`-ing a value.

Coverage: 88 of 92 exec tests match byte-for-byte on both diffs.
The 4 remaining:

- `context_copies`, `interrupts`, `published` — all skipped (interrupt handler, per Java
  MirRunner's rule — see MirText.java / MirGlobals.java).
- `compound_side_effects` — blocked on frontend-level const handling for
  `static const int16_t *walk[2] = { WORDS, WORDS + 3 };`: the `const` qualifies the
  pointee not the array, and the address-of-array initialiser with an inner `+3` is still
  not fully recovered.

### Log

#### 2026-12-09 — slice-5

- First probe showed 22/92 passing; the globals pass panicked on every non-scalar type.
  Added `struct_sizes` + `struct_fields` + `enum_sizes` to `Program`, rewrote the globals
  pass to iterate the Init tree directly.
- First build after the rewrite: 60 of 92 on text diff, 61 on run diff. Decided to grow
  Lower feature-by-feature from there.
- Enum underlying types: MType was hardcoded to I32 for Enum. Walked through the
  EnumConst/ToEnum/Convert paths and made each pick the width from `enum_sizes`.
- `remove_unreachable` panic in `enums`: a switch case block that became unreachable from
  an earlier simplification was being remapped unconditionally. Skip the op remap when
  the enclosing block is dead.
- `Stmt::Range` grew real arguments + variable reference; `range_hint` ports Java's rule
  of only emitting a side when the range narrows the type's full range.
- Enum auto-sizing: the Rust parser was always picking 4 bytes for an untagged enum. Walk
  min/max across enumerators + any-negative flag to pick int8/int16/int32.
- `Unsupported` lossless: realised that making every `Unsupported` carry its real
  operands (and the `label` for `FunctionName`) buys us PointerDiff, PointerCast,
  PointerToInt, BranchHint, String and `_Generic(...)(x)`. Added the field, moved every
  caller.
- `pointee_size` had an "element size for pointer-to-array" workaround that was always
  wrong; removed it. `t++` on `uint8_t (*)[4]` now steps by 4 bytes.
- `stepped(ptr, 1)` used raw 1 instead of 1 * sizeof(*p); fixed to scale by pointee.
- String literals needed three fixes: label format (`__str<n>`), the Init tree with the
  bytes, and `address_init_item` for `Unsupported { name: "String" }` to reach the hidden
  global. Also `address_of` for lvalue use in local declarations.
- `[[dampf::interrupt(...)]]` wasn't tracked anywhere. `skip_attributes` now flags it on
  the parser, exposed via `Program.has_interrupt_handler`; the CLI's prepared check now
  mirrors MirText.java's skip rule exactly.
- Final tail: 4 remaining — 3 interrupt skips (both sides) + 1 mismatch
  (`compound_side_effects`, blocked on the frontend's const-pointer-array handling).

## What slice-4 ships

Slice-4 grows the Lower / interpreter / passes to the next practical boundary: everything that
exec tests with *scalar* globals need. Non-scalar globals (arrays, structs, enums) stay a
skip — the Rust frontend AST still represents globals as `Vec<(Variable, i64)>` (one scalar
initial value per variable), so Lower has no layout to work from. Growing that is a separate
frontend slice; coordinator will dispatch it as its own worker.

Lower growth (rust-mir/src/lower.rs):
- Calls with arguments, direct only. Indirect calls (`_Generic(...)(x)` whose selection is a
  function expression) panic — Java's Lower doesn't support them either.
- Address-taken detection (`collect_address_taken`) so `&v` demotes a scalar from SSA to a
  frame slot.
- `Index`, `Deref`, `AddressOf`, `Decay`, `PointerAdd` (with scaling + subtract). An index
  value is promoted to i32 before scaling so MIR matches Java's `zext i8/i16 to i32` form.
- `Switch`/`Case`/`Fallthrough`/`Unreachable`. `Range` is parsed but skipped: the Rust
  frontend's `Stmt::Range` drops the target variable, so the range-check hints Java emits
  cannot be reproduced. Range hints are advisory and do not affect run-time semantics, so the
  interpreter diff stays honest.
- `EnumConst` and `ToEnum` collapse to i32 at MIR level.
- `Member` with non-zero field offsets still panics (frontend's `struct_defs` are not
  exposed on the AST).

Frontend growth (rust/src/parse.rs, rust/src/check.rs, rust/src/ast.rs):
- `Expr::Call` now carries `label: Option<String>` (the function's `_f_<name>` for a direct
  call) and `param_types: Option<Vec<Type>>`. Added by the parser, consumed by the checker to
  insert implicit Convert nodes on the actual arguments so each lands at its parameter type.
  The dump never descends into Call, so this doesn't change AstDump output.
- `check_stmt` now descends into `Stmt::Switch`'s body (so a `return <expr>` inside a case gets
  its implicit Convert to the function's return type).
- Switch parser was a stub returning an empty body; now it parses the scrutinee and the
  flat body-with-case-labels. Scrutinee is wrapped in a Convert to i32 (C integer promotion).
- C23 `[[fallthrough]];` and `[[unreachable]];` statements in statement position now parse to
  `Stmt::Fallthrough` / `Stmt::Unreachable`; other `[[...]];` attributes become an empty
  block. Fixes a parse error that had been hitting any switch body with a fallthrough marker.
- Local variable labels include the function name (`_funcname__varname`), both for ordinary
  locals and static locals. Matches Java's `AstBuilder.uniqueLabel("_" + ...)` output so MIR
  slot and global names line up byte-for-byte.

Passes (rust-mir/src/passes/):
- **Gvn** — new file `gvn.rs`, direct port of `dampf.mir.Gvn`. Walks the dominator tree,
  numbers pure instructions (Bin/Cmp/Cast/PtrAdd) with canonicalisation for commutative ops,
  forwards non-volatile loads through straight-line code, kills overlapping entries on
  Store/Copy/Call. Alias analysis (`locate`, `may_overlap`) is exported for Licm. Four unit
  tests in `tests/passes.rs` (redundant add, redundant load, store-kills, commutative).
- **Licm** — the no-load variant from slice-3 is now `run(f)`; the full variant is
  `run_with_loads(m, f, writes)`, which uses `gvn::may_overlap` to decide whether a load may
  move. Two new unit tests (load hoists when loop writes nothing; load stays when a store sits
  in the loop).

Interpreter: already covered Load / Store / PtrAdd / Call / Switch / Copy in slice-3.
No changes needed — every new Lower output ran as-is on the exec tests.

Coverage: `rust-mir/known-passing.txt` grows from 9 to 22 of 92 exec tests. Both
`rustMirTextDiff` and `rustMirRunDiff` match byte-for-byte on every listed entry.

- arith32 (scalar globals + calls, i16/i32 arithmetic)
- bit_select, c23_bool, c23_empty_parens, c23_generic, c23_maybe_unused, c23_nodiscard
  (scalar + calls)
- c23_fallthrough, c23_unreachable, control (switch with fallthrough / unreachable)
- calls, locals (scalar globals + direct calls)
- regress_local_array_index (local arrays, pointer arithmetic)

The remaining 70 tests are blocked on array/struct/enum globals; they all panic in the
globals pass of Lower with `global <label> has non-scalar type <type>`, exit 2, both sides
skip.

### Log

#### 2026-12-09 — slice-4 (continued)

- Finished up journal + PR after the previous session's stream died mid-finish.

#### 2026-12-08 — slice-4

- First pass: carried the function label on Expr::Call and grew Lower to emit Op::Call. 4
  tests popped (bit_select, c23_empty_parens, c23_generic, locals); several more showed as
  text mismatches where the Rust side emitted `call ... i32 4660` but Java emitted
  `i16 4660` — Java's AstBuilder inserts implicit Convert on call arguments based on the
  function's parameter types.
- Extended the parser's `functions` map from `HashMap<String, Type>` (return type only) to
  `HashMap<String, (Type, Vec<Type>)>` (return + params), and carried the parameter types on
  the Call AST node so the checker can insert the Convert nodes where expression types have
  settled (the parser's Binary type is a wider-than-final default).
- Switch parsing: the slice-2 parser returned an empty `Stmt::Switch` with a placeholder
  scrutinee, since the dump never descends into switches. Grew it to parse the real body
  (statements interleaved with case/default labels) and wrapped the scrutinee in a Convert
  to i32 (C integer promotion rule). After this, `c23_fallthrough`/`c23_unreachable`/
  `control` pass the text diff (modulo a few more frontend fixes).
- `[[fallthrough]]` as a statement: C23 attribute-in-statement-position needs its own
  handling in the parser. Initial attempt had a depth-counting scheme that consumed only
  the first `]` of the closing `]]`; fixed by special-casing the closing pair.
- Local variable labels: Java's AstBuilder gives a local `v` in function `f` the label
  `_f__v` (via `uniqueLabel("_" + name)` with disambiguation when two functions share a
  local name); the Rust parser used `_l_<name>`, which became `_<name>` after `mir_label`.
  Changed local and static-local labels to `_l_<funcname>__<varname>` and
  `_sl_<funcname>__<varname>`, so MIR slot and global names line up.
- Return-value conversion moved to the checker: initially I added it in the parser, but
  expression types in the parser are preliminary (`Expr::Binary`'s ty is parse-time, wider
  than the final). Doing the conversion at check time, when types have settled, is both
  simpler and fixes a false Convert that was showing up on `return p + q` where p and q
  are already int32_t.
- `check_stmt` needed to descend into `Stmt::Switch` so case bodies with `return` get their
  implicit Convert. The slice-3 version passed the body through unchanged.
- Gvn port: straightforward. Needed `Module: Clone` for a test-side workaround (can't borrow
  `&m` and `&mut m.functions[0]` at once); added `Clone` to Module/Function/Block/Param/Slot.
  The key abstraction (`HashedValue`) mirrors Java's object-identity hashing for the
  structural pieces of `Value` — Rust's `Value` holds strings and isn't Hash+Eq directly.
- Licm load-hoisting: shared the existing loop/preheader/speculation machinery and added a
  `load_movable` check driven by `gvn::may_overlap`. No new scoping bugs since the pure
  variant already handled the hard case (one fixpoint that keeps moving as moved instructions
  make dependents invariant).

## What slice-3 ships

Slice-3's original brief asked for Verifier, MirParser, Lower growth, interpreter growth, and
seven passes, with the diff harnesses covering every exec test the Rust frontend accepts. On
the first inspection the coordinator and I agreed that exec-coverage growth is blocked at a
different layer (see below), so slice-3 scopes down to: port the pass machinery and the
non-growing bits.

- **Verifier** — `src/verifier.rs`. Port of `dampf.mir.Verifier` with the same four checks:
  block structure (phis first, one terminator at the end), predecessor/phi-operand coherence,
  reachability and dominance, and per-instruction type rules + SSA dominance. `verify()` panics
  on a violation (mirrors Java's `throw IllegalStateException`); `check()` returns the error
  list. Dominators sit next to the verifier as `verifier::dominators`.
- **MirParser** — `src/parser.rs`. Port of `dampf.mir.MirParser`. Reads what `printer::print`
  writes. Forward references are placeheld as `Value::Undef` and patched at end of function.
  `tests/parser.rs` round-trips every slice-2 known-passing exec test through
  `print → parse → print` and asserts byte-for-byte identity.
- **Pass helpers** — `src/cfg.rs` (edge/dominator helpers from Java `Cfg`), `src/dead_code.rs`
  (`DeadCode`), `src/loops.rs` (`Loops`), `src/snes_target.rs` (just `isPlainRegister` for
  Schedule). Extra `Function` mutators (`insert_before`, `remove_from_block`,
  `replace_terminator`, `position`) added to `src/mir.rs`.
- **Seven MIR passes**, in `src/passes/`:
  - `sink_compares` — direct port, trivial. 10 LOC of real logic.
  - `returns` — direct port with the shim-block case for Branch/Switch predecessors.
  - `strength_reduce` — mul/div/rem by constants, NAF multiplication.
  - `split_words` — 32-bit AND/OR/XOR + loads/stores into two 16-bit halves.
  - `licm` — no-load variant only. The `run(m, f, writes)` form that also hoists loads depends
    on Gvn (alias analysis) and is deferred — Gvn itself is 217 LOC and brings a separate pipe.
  - `schedule` — single-use reorder, phi-only-to-end, store/load adjacency. Uses
    `snes_target::is_plain_register` for the PPU/CPU-register volatile-store case.
  - `simplify` — the big one. Constant folding, algebraic identities (C1/C2/C10), canonical
    comparisons (C3), ptradd canonicalisation (C9), pointer-offset comparisons (C6), branch
    and switch folding, switch narrowing, block merging, jump threading, phi-constant
    threading, trivial-phi cleanup.

Pass tests sit in `tests/passes.rs` (28 tests across the seven passes) and exercise each on
hand-authored MIR text. The parser's own round-trip test also indirectly exercises the
printer-parser pair on the nine known-passing exec tests.

## Why MIR coverage didn't grow in slice-3

The brief asked to grow `known-passing.txt` to cover every exec test the Rust frontend
accepts. On inspection the Rust frontend (crate at `rust/`, pulled in as a path dep) emits a
deliberately lossy AST: `Expr::Call` carries only `{ty, pos}` — no callee label, no argument
list; `Expr::Unsupported {name, ty, pos, side_effects}` collapses every other advanced
construct (Index, Member, Deref, AddressOf, Decay, PointerAdd, PointerDiff, PointerCast,
PointerToInt, BranchHint) with children dropped; `Stmt::Unsupported {name, pos}` does the
same for Switch, Case, Range, Fallthrough, and Unreachable. That is by design — the Rust
frontend's purpose is to reproduce Java's `AstDump` output byte-for-byte, not to feed a real
lowerer. So `rust_mir::lower::lower` has no AST nodes to lower a call's arguments or a
`t[i]` from, and growing the Rust `Lower` alone cannot pass more exec tests.

The coordinator confirmed the scope split: slice-3 ports Verifier + MirParser + the seven
passes (what the brief listed), exercising them on hand-authored MIR text and on Java-produced
MIR text round-tripped through MirParser. Exec-test coverage growth waits on a separate
slice that grows the Rust frontend to emit real Call/Index/Member/Deref/PointerAdd/etc.
nodes.

## What slice-2 did NOT port (deferred to slice-3)

The slice-2 brief originally listed eight MIR passes plus interpreter growth plus full
coverage. After reviewing scale, the coordinator agreed to split: this slice establishes the
plumbing (text printer, dependency on `rust/`, both diff harnesses on a known-passing gate)
with a tiny coverage; slice-3 grows coverage by porting passes and expanding Lower/interpret
for the remaining shapes.

Specifically deferred:

- `dampf.mir.Verifier` (324 LOC Java) — unported.
- `dampf.mir.Simplify` (634 LOC) — unported.
- `dampf.mir.SplitWords` (230 LOC) — unported.
- `dampf.mir.StrengthReduce` (149 LOC) — unported.
- `dampf.mir.Schedule` (194 LOC) — unported.
- `dampf.mir.SinkCompares` (36 LOC) — unported.
- `dampf.mir.Returns` (67 LOC) — unported.
- `dampf.mir.Licm` (161 LOC) — unported.
- `dampf.mir.MirParser` (488 LOC) — unported. (MIR text in → MIR tree; Lower already produces
  the same tree, so the parser is only needed for golden tests that take MIR text as input.)
- `dampf.mir.Interpreter` features beyond slice-1: `observe`, port writes, the `--check-ranges`
  path, block-count map variant used by `ExecutionTest`.
- Lower growth: anything beyond slice-1's integer/scalar subset — pointers, arrays, structs,
  enums, calls, string literals, static locals (`_sl_`), lvalue compound assignment, etc.
  The unsupported branches panic with a `slice-2 scope` message, `main.rs` catches and
  reports a skip.

## Log

### 2026-12-08 — slice-3

- Asked the coordinator up front: the task's "grow Lower across pointers/arrays/structs/
  calls/enums" bullet collided with the Rust frontend's lossy AST. Decision was to port
  Verifier, MirParser and the seven passes, exercise them on hand-authored MIR and on
  Java-produced MIR round-tripped through the parser, and leave coverage growth to a later
  slice that grows the frontend.
- Ported Verifier first: shortest file, gave me a reliable "did I break the invariants?"
  check I could call from every subsequent pass test. Then MirParser.
- Helper ports (Cfg, DeadCode, Loops, SnesTarget::isPlainRegister) came in with the first
  pass that needed them. Added `Function::insert_before`/`remove_from_block`/
  `replace_terminator`/`position` so pass code could manipulate blocks without reaching into
  internal state.
- Passes ported in increasing order of complexity: SinkCompares (36 LOC in Java), Returns,
  StrengthReduce, SplitWords, Licm (no-load variant), Schedule, Simplify (634 LOC — biggest).
  28 pass unit tests cover identities, folds, canonical forms, cfg transformations, phi
  cleanup.
- Licm ships only the no-load variant. The full `run(m, f, writes)` form depends on Gvn
  (alias analysis via `Gvn.locate` + `Gvn.mayOverlap`), which is 217 LOC on its own and lands
  in slice-4.
- One pass test caught a merge-and-fold interaction: a constant-fed branch gets folded to a
  Jump, then `merge_blocks` dissolves the single-successor target into its predecessor. The
  test had to assert the final shape (one block with a Ret) rather than the intermediate
  Jump — the intermediate form is gone by the time `simplify::run` returns.

### 2026-12-08 — slice-2

- Rebased the slice-2 branch onto `origin/develop` (which already carries slice-1).
- Swapped vendored `rust-mir/src/frontend/*` for `dampf-rs = { path = "../rust" }`. One
  unexpected cleanup: dampf-rs' `Variable` has an extra `const_value` field; the hand-built
  test module in `tests/wrap_semantics.rs` had to add it.
- Added catch-all arms to lower.rs matches on `Type` / `Stmt` / `Expr` so the new AST shapes
  compile (they panic cleanly, which `main.rs` turns into an exit-2 skip).
- Wrote `printer.rs` (260 lines) matching `dampf.mir.Printer`'s logic point-for-point; the
  trickiest part was the padding rule (`max(1, 44 - text.length())`) because Java measures
  the instruction's *rendered* text (not including the 4-space indent) and I miscounted on
  the first draft of the printer_format test.
- Ran a one-shot shell loop over all 92 exec tests: 9 passed byte-for-byte at the MIR text
  level on first try, none failed, 83 were skipped by one or both sides. That set became
  `known-passing.txt`.
- `MirText.java` (slice-2) and `MirGlobals.java` (unchanged from slice-1) are both compiled
  on demand by the Gradle harness; they report exit 2 for the skip conditions that mirror
  Rust's side (interrupt handler, no `test_main`).
- Wrote `registerRustMirDiff` in the root `build.gradle.kts` as the shared harness for both
  tasks. The pattern mirrors `rustFrontendDiff` (same known-passing semantics, same build
  flow, same output tree under `build/<task>/`).
- `cargo test` green (4 tests). `./gradlew rustMirTextDiff` green (9/9 known-passing).
  `./gradlew rustMirRunDiff` was initially red because `cmd_run` printed `g.label`
  (`_g_u8a`) while the interpreter's symbol table keyed on `_u8a`; fixed by routing the
  label through `mir_label` in both places and re-using it for the printed name.

### 2026-12-11 — rust-frontend-interrupts

- Ported `dampf.check.ContextCopies` (ADR-6FQ4NSHE) as `rust_mir::context_copies`. Runs
  in `prepare` before `lower`, mutating the AST: new `Rc<Variable>` nodes for every
  reached helper's params/locals, `Expr::Call.label` rewritten per context, originals
  owned by a handler (not reached by main) kept as-is. Copy labels match Java:
  `__<kind>_<mir-label-without-prefix>` (`__irq_helper`), copy names are `f@<kind>`.
- Picked up `[[dampf::interrupt(kind)]]` per-function: the parser's `skip_attributes`
  now records the kind in `pending_interrupt`, which `function_def` attaches to the
  `Function` it builds. The program-level `has_interrupt_handler` flag stays for
  anything else that wants it.
- Removed the "skip: interrupt handler" branch in `cmd_run` / `cmd_mir` / `cmd_ranges`
  and in all four java-side drivers (`MirText`, `MirGlobals`, `MirOptText`,
  `RangesDump`); the java-side drivers now also call `dampf.check.ContextCopies.of`
  before `Lower.lower`, so both sides go through the same pre-lower pipeline.
- The casted `(volatile uint8_t *)addr` pattern that interrupt code uses now reaches
  Lower with `Pointer.volatile_target = true`. The old parser consumed the `volatile`
  keyword inside the cast parens but never propagated it; the fix threads an initial
  volatility state into `maybe_pointer_level_with_quals_initial`.
- Both `interrupts.c` and `context_copies.c` match Java byte-for-byte on text, opt-text
  and ranges diffs. On the run diff they hit the 200M-instruction interpret limit (on
  both sides — the preprocessor defines `__DAMPF__`, taking the busy-wait branch), so
  both the Rust panic and Java's `IllegalStateException` are now caught and turned
  into exit 2; the run harness treats them as "both skipped". A dedicated
  `rust-mir/run-known-passing.txt` keeps text/opt/ranges at 91/92 and run at 89/92
  without listing the two there.
- `published.c` is still in the "both skipped" bucket (needs more work on the
  struct-via-pointer paths through Lower + its NMI expansion of `SDEVKIT_PUBLISH`);
  deferred to a follow-up slice per the coordinator's scope decision.
- `cargo test` green in both `rust/` and `rust-mir/`; four new ContextCopies unit
  tests and three new interrupt-attribute parser tests cover the pass and the flag.

### 2026-12-11 — rust-frontend-published

- Audit of `published.c` turned up one gap: array-shaped function parameters
  (`const uint16_t pad[SDEVKIT_PADS]`) did not decay to pointers in the Rust parser,
  so Lower panicked with `mtype_of: uint16_t[2] has no MIR value type`. Fix landed
  in the frontend (see `rust/JOURNAL.md`); nothing else on the Lower, opt, or
  analysis side needed changes — the SDEVKIT_PUBLISH macro already expands to the
  struct copies / interrupt-handler shapes that the interrupts + ContextCopies
  slices covered.
- All four Rust-MIR diffs match Java byte-for-byte on `published.c`: text (92/92),
  opt (91/91 on opt-known-passing, with 1 both-side skip), analysis (92/92), and
  run both-side-skipped (the test busy-waits for a hardware NMI on `__DAMPF__`,
  so both runners hit the 200M-instruction interpret guard and exit 2, same as
  `interrupts.c` and `context_copies.c`).
- `published` added to `rust-mir/known-passing.txt`,
  `rust-mir/opt-known-passing.txt`, and `rust-mir/analysis-known-passing.txt`;
  left out of `rust-mir/run-known-passing.txt` the same way as the other two
  interrupt-dependent tests.
- Lower coverage lands at 92 of 92; opt-text at 91 of 91; analysis at 92 of 92;
  run at 89 of 92 (the three interrupt-dependent tests both-side-skipped).

### 2026-12-12 — constants wrapped to their type, arguments converted after a prototype

Two wrong results, found while comparing generated code, that were already in the MIR.

- **Constants.** Java's `Value.Const` wraps its bits when it is made; `Value::Const` held whatever
  was put in. An i8 -1 became `lda #$FFFF`, and a callee takes the high byte of a byte parameter
  to be 0: `uint16_t low(int8_t x) { return (uint8_t)x; }` returned $FFFF for `low(-1)`. The text
  gates could not see it, since the printer writes the signed number on both sides.
  `Value::constant(ty, v)` now wraps and is the only way to make one: the variant has a field of
  a type only `mir.rs` can construct, so a literal elsewhere does not compile (two
  `compile_fail` doctests). Patterns read `Value::Const { ty, bits, .. }` as before.
- **The readers.** Each place that reads a constant's bits, in `rust-mir` and in `rust-codegen`,
  was compared with its Java counterpart. All that need the sign already use `ty.signed(bits)`
  where Java does, so none had to change; two that wrapped again themselves (`Narrow`,
  `Simplify::fold_terminator`) read the bits directly now. A switch's cases stay plain numbers
  that their readers wrap, as in Java.
- **Prototypes.** The parser recorded a function's parameter types only after its body, so a call
  between a prototype and the body passed its arguments as they were: no sign extension, 300 for
  a `uint8_t`. It records the signature where the parameter list ends. The return type was
  right. `_Generic(...)(x)` looks in the same table and had the same fault; calls through a
  function pointer do not exist in dampf.
- **Enum and pointer parameters** were not converted in any call, after a body either: a
  conditional went to an enum parameter as an i32, a 0 to a pointer parameter as an i32, which
  the verifier rejects after the optimizer. Assignment, return and argument now share
  `assign_convert` (Java's `assignConvert`).
- A prototype may leave a parameter's name out; a definition may not.
- New exec test `prototypes` (25 results). Java dampf, clang and gcc agree on all of them. The
  old parser gets 6 of them wrong in the MIR interpreter, with the names written out.
- Left as it is: an enum with a fixed 16-bit type converts to `int16_t` over i32 (`sext`, then
  `trunc`), where Java emits nothing. Same value, and the optimizer removes both.
