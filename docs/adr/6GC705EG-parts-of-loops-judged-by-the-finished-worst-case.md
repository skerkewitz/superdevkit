# ADR-6GC705EG: Parts of loops judged by the finished worst case, each on its own

**Context.** `RegisterChoice.runParts` keeps a value in X or Y for the free blocks of a loop,
loaded on the ways in and stored on the ways out where another use of the register sits (its
`parts()`). Each part is accepted only where the function's worst case does not grow, and the
first version counted that worst case on the LIR as it stood after the plan was applied, by
`Timing.of`. The second rollback, in `MirCodeGen.chooseRegisters`, then ran the full LIR
pipeline (RedundantLoads, Peephole, ByteStretches, ByteLoops, Widths, HighByteZero, KnownCarry,
DeadStores) on both forms and discarded every part applied where the finished worst case was
larger with them than without.

The two measurements can disagree, and did: in the kit-finding #20 reproducer
(`docs/kit-bench/outer_loop.c` in Blubber Blasen) `_predict`'s outer-loop phi `%0` went to Y for
its common path, saving 928 cycles over the loop, which the per-plan check saw; the post-passes
then recovered around 850 of them on the form without the parts applied, by removing redundant
loads and sinking dead stores. The finished worst case ended up 76 cycles larger with the parts
than without, and the second rollback threw all the parts away. The outer-loop header came out
as `lda frame+0 / cmp #$0094` instead of `cpy #$0094`, and in the game `predict_dangers` cost
1,558 master cycles a tick more with `Danger { xy[10] }` than with `Danger { x[5], y[5] }`.

**Decision.** The per-plan check uses the finished worst case itself. `MirCodeGen` passes
`finishedWorst` as the `worst` function to `RegisterChoice.runParts`, so every part is kept only
where the finished code's worst case does not grow. The second rollback goes: it compared the
same two forms the per-plan check now compares, and each part accepted was already judged by it.

**Alternatives.** A softer threshold on the second rollback — keep the parts where
`withParts - without` is small enough — would not know which part is at fault, and would mask
the right answer: every part should stand on its own. An `AT_MOST` hint on the outer loop would
move the decision onto the game author, which the register allocator is meant to take. Running
the full pipeline per part costs compile time (the only passes `finishedWorst` skips are the
pass-limit counters), and `runParts` is called with the parts of each loop once; the examples'
build grew by under one second on this machine.

**Consequences.** The outer loop of `_predict` keeps `%0` in Y across the free blocks, the
header is `cpy #$0094`, and the step is `tya / adc #$15 / tay`, where it was `lda / cmp` and
`lda / adc / sta`. In the examples, four of `steinschlag`'s functions get faster in the static
worst case (`_blast`, `_crawl`, `_fall` by 616 cycles each, `_cave_scan_rows` by 491,568), and
nothing else moves. The dynamic benchmark (`dev/bench_examples.sh`) is unchanged within
measurement noise, because none of the examples' hot paths exercises the pattern. The game, the
intended user of the fix, is where the 1,558 cycles a tick of `predict_dangers` come back
(game finding 20, docs/game-findings.md; the game measures it).
