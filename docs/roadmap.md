# Roadmap

What comes next for superdevkit: the milestones still open and what is left of them, the work
without a milestone, and ideas. What is done and released is in
[history.md](history.md) (ADR-6FK7WP0H).

## Where things stand

M0 to M10 are concluded ([history.md](history.md#where-dampf-stands)); M10 was released as
0.10.0 on 2026-11-26, and Rachael's further picture modes as 0.10.1 on 2026-11-27. During play
the game took 0.594 frames of work per play tick on 2026-11-27 alone and 0.932 with the CPU
partner, its busiest ticks 1.48 and 2.11, against a goal of 0.6 for the busiest scene, so the
compiler work goes on while the game reduces its own work in parallel; the numbers and how they
were measured are in [optimizations.md](optimizations.md#where-things-stand). Next: timing and debugging (M11), then
fine tuning (M12).

## Versions

The version is the dev kit's; it is in `build.gradle.kts`, and `dampf --version` prints it.
Milestone N is released as version 0.N.0; between milestones the last number rises for every
change worth naming, features included. Every version before 1.0 is a pre-release: the subset,
the command line and the files dampf writes may change from one to the next. What 1.0 needs is
an open question: the frame budget met, the last subset decision taken (16-bit pointers, in
M12), or a set of users. The rule is ADR
[ADR-6F3CJT1P](adr/6F3CJT1P-milestone-n-is-version-0n0-and-the-first-public.md), amended by
[ADR-6F3CJX8T](adr/6F3CJX8T-superdevkit-is-the-project-and-dampf-is-its.md) and
[ADR-6F60ZDMF](adr/6F60ZDMF-m5-is-concluded-as-060-and-a-version-between.md). When a milestone
is concluded, it moves to [history.md](history.md).

## Milestones

| Milestone | Goal | Version | State |
| --- | --- | --- | --- |
| M11 | Timing and debugging: bounds for more loops, locals and types in Mesen | 0.11.0 | Next |
| M12 | Fine tuning: what was left of M4 and M9, until the frame budget is met | 0.12.0 | Planned |

The order follows the likely gain and what each milestone needs from the one before.

## M11: timing and debugging (0.11.0)

Timing ([timing.md](timing.md#not-built-yet)):

- the costliest path per C line, in the report and in budget errors, and best and worst case in
  the comments of lines with a branch;
- bounds for more loops: 37 of the game's functions have none; `DAMPF_TRIPS` for loops without
  a counter (postponed, [hints.md](hints.md));
- the measured cycles of budgeted functions checked in the emulator tests;
- worst cases of pair loops: a path that is rare in every pair (a hit that kills, drops an item,
  is collected) is counted in every pair, so Er-Tüp's `collide` is 5.4 million cycles at worst
  and a few thousand in play; its frame is guarded by a measured budget in `check.txt` instead
  (`budget T1 T2`, ExamplesTest). To be looked into: a hint for how often a path runs per call
  (`DAMPF_AT_MOST`, [hints.md](hints.md)), or a bound per call chain, would make budgets usable
  there. This is how impossible path combinations get expressed, a question
  [timing.md](timing.md#open-questions) left open until the bounds turned out too pessimistic;
- level 3: DRAM refresh, HDMA and interrupts at frame level. The refresh alone makes a
  function's measured cycles about 3 % more than the cycle comments add up to (40 master cycles
  of each line's 1,364; `oam_add` 2,268 a call measured against 2,201 summed over the same
  instructions, [log](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)). Open is how the budget learns
  which HDMA channels a game has on, since a game turns them on at run time
  (`sdevkit_hdma_enable`); the IRQ's window takes it from the game's declaration of its line,
  which Rachael checks
  ([ADR-6FVWK4JE](adr/6FVWK4JE-the-build-checks-the-irq-s-writes-after-the-wait.md)).

Better C debugging in Mesen: Mesen shows the C source and the names of global variables from
the `.dbg` file, and that is all. Of a C symbol (`csym`) it reads only the name and the assembly
symbol it belongs to, and the type that cc65 and dampf write is always `"00"`. dampf's users
would gain from variables shown with their C type (`uint8_t`, signed `int16_t`), struct fields,
and the locals of a function in their direct page places; open is how Mesen shows a place that
several values share at different times. The cc65 format already has fields
for part of this (a storage class `sc` and an offset on `csym`) that Mesen ignores. The plan:
dampf first fills what the format has, then a small patch teaches Mesen to read it, offered to
MesenCE, where Mesen is maintained now ([ADR-6F3CK1V6](adr/6F3CK1V6-mesence-is-the-emulator-for-the-console-checks.md)); NES developers who use cc65 would gain from it too. The patch waited
until the dev kit was public, since a patch from a compiler with users is easier to argue for. With it, the code from MIR
writes the processor state line in the assembly as the naive code generator does.

## M12: fine tuning (0.12.0)

What was left of M4 and M9, until the frame budget is met. Rows 2 to 11 keep the numbers of the
plan made on 2026-11-17 (the rows not listed are done, [history.md](history.md#m3-and-m4)); rows
13 to 16 and the revised estimates of rows 3, 7, 8 and 9 come from the game's three hottest
functions compared with hand-written code on 2026-11-27
([optimizations.md](optimizations.md#the-games-hottest-functions-by-hand-2026-11-27)); row 12,
from the same study, is built ([history.md](history.md#built-after-0101)). The order
follows the likely gain. The gains are estimates from the profile's shares unless a row says
measured, and several ideas that looked good measured zero
([optimizations.md](optimizations.md#tried-and-rejected)).

| # | Idea | Likely gain | Effort | Notes |
| --- | --- | --- | --- | --- |
| 3 | 8-bit stretches: the M flag followed (`REP`/`SEP`) across blocks, `uint8_t` code in 8-bit mode | about 0.5 % more | high | Fewer `AND #$00FF`, and 8-bit accesses are a cycle cheaper. Within a block and in loops over bytes since M9 ([history.md](history.md#m9)); since 2026-11-28 the switches are placed across blocks by a minimum cut (`Widths`), and 16-bit stretches run in 8 bits where the high byte of A is known to be 0 (`HighByteZero`): the examples 1.0 % less work, Blubber Blasen 1.0 % with the CPU partner and 1.1 % solo ([history.md](history.md#built-after-0101)). Left: the switches placed where B, the high byte of A, is known to be 0, so that the 8-bit code after them may drop more masks (the cut does not know B today; a `SEP` after an `ADC` or a call leaves B unknown, and `oam_add` keeps most of its masks); a cut that counts on B is not exact any more, since a 16-bit instruction can make B unknown that an 8-bit one would keep. Measured on the game after both steps ([log](optimizations-log.md#the-high-byte-of-a-kept-at-zero-in-8-bit-code-2026-11-28-on-the-examples-and-blubber-blasen)): `AND #$00FF` is still 4.1 % of the CPU cycles, most of it in loops over arrays of structs that step their index in 16 bits (`TXA / CLC / ADC #23 / TAX`), where a pair of switches costs more than the mask; that part belongs to row 5. The study of 2026-11-27 put the whole row at 3-5 % ([optimizations-log.md](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)); in `oam_add` a hand-written version stays in 8 bits from start to end and keeps B at 0, so that `TAX` and `TAY` zero-extend. |
| 2 | Register allocation: values in A, X and Y over several instructions instead of a direct page place each | 2-4 % more | high | Loads and stores of direct page values are the largest share of the cycles: 10 to 39 % of the examples' work, measured on 2026-11-27 ([log](optimizations-log.md#where-the-direct-page-traffic-goes-2026-11-27-on-the-examples)). With one accumulator, choosing what lives where is the hard part. Places get their addresses on the LIR and go to X or Y by cost since M9 ([history.md](history.md#m9)); since 2026-11-27 a load of what another register holds is a transfer, the block weights come from the branches, a value may take X or Y for the common part of a loop, and a store only a rare way reads moves onto it (the examples 1.3 % less work, Steinschlag 4.5 %, Er-Tüp 2.9 %), and no function's worst case grows (a part of a loop that would make one larger is not taken: with them it was 1.8 %). Left: the counter beside an offset in a loop with a rare `switch` (Er-Tüp's `draw_enemies`, Steinschlag's `cave_scan_rows`, `INC p` and a load each round), stores whose value A loses before the block ends (Schach 2.6 % of its work), values live across calls and long stretches (Schach 8.7 %); the choice of the index register is still selection's (`findXCounters`, `findYIndexes`; without the first the pair loops cost up to 0.9 % more, without the second up to 1.8 %), `FrameLayout`'s predictions for selection (kept until a model of the whole function replaces them, ADR-6FGF7X0N), and `Schedule`'s order for a computed value stored at an index into a global, which needs a cost model (value last makes `hud_lives` 12 % faster and Schach's `next` slower); `findForwards` and `Schedule` are still needed (2026-11-22: without them the examples are 1.6 and 0.5 % slower); registers across calls were measured at 0.35 % at most and are not built. On the game (2026-11-27) frame stores are 13.0 % and loads 11.5 % of all work, and `oam_add` parks values in the frame for 168 master cycles a call ([optimizations.md](optimizations.md#the-games-hottest-functions-by-hand-2026-11-27)). The estimate was 10-20 % until 2026-11-27, from the share of the direct page traffic; after the first four steps the rest is put at 2-4 %, since much of that traffic cannot move into three registers: the rare ways of a loop compete for X, and values live across calls stay in memory. |
| 5 | 8-bit index registers, arrays aligned to pages | 2-4 % | high | `LDA abs,X` a cycle cheaper; needs the X flag followed and the alignment in the memory map. Most of the game's remaining `AND #$00FF` (4.1 % of its CPU cycles) are byte tests in loops over arrays of structs that step a 16-bit index; with an 8-bit index A could stay in 8 bits there ([row 3](optimizations-log.md#the-high-byte-of-a-kept-at-zero-in-8-bit-code-2026-11-28-on-the-examples-and-blubber-blasen)). |
| 4 | Arrays of structs as one array per field (catalogue D, `DAMPF_SPLIT`), with HIR to do it in | 5-10 % in the bubble loops | high | `separate`, `bubbles_update` and `bubbles_draw` are 30 %. Needs a subset decision or a hint, since the layout then differs from the PC. Measured against it: in the game's pair loop (its finding 9) one array per field was 16 % slower for the counted loop and 1 % slower for the sorted list, and in `exec/pair_loops.c` 1.9 % slower for the counted loop; a loop that moves two fields of every element gains about 12 % (the spelling families `struct-fields` and `field-arrays`). The game reaches its objects through pointers (1,516 `->`), so a split needs to know where each pointer points. Taken up when a measured loop gains clearly, as the hint `DAMPF_SPLIT`. |
| 14 | Pointer globals without a copy into the frame: a direct page place of their own, or an offset into the one object they point into | 1.7-1.9 % | medium | A function that reads through a global pointer copies its 4 bytes into its frame first (`LDA [dp],Y` needs it in the direct page), at every call: 124 master cycles a call of `oam_add`. The game's level cell pointer (33 sites, `level_on_ground` with 33,012 calls) and `oam_add`'s table pointer take 1.7 % of the work with the CPU partner and 1.9 % solo ([the study of 2026-11-27](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)). Where every store to the pointer is into the same object (`p = &table[k]`, the whole program known), it can become a 16-bit offset, as `PointerParams` does for parameters; otherwise a direct page place (what `DAMPF_DP` would ask for). |
| 15 | Loop-invariant code across a loop nest and for loads through pointer parameters, unswitching on an invariant condition, and a loop nest skipped when its inner loop runs 0 times | about 1.4 % | medium | `Licm` moves a load only from the loop's head or of a global, and an instruction only from the blocks every round passes. In `evaluate` the outer loop reloads two fields through the pointer parameter, recomputes the inner loop's bound from a global no store changes and tests three invariant conditions every round: 2,530 master cycles a call; when the danger list is empty (one call in five) the outer loop runs for nothing, 1,830 a call; invariant summands added in every pair, 440. Together about 1.4 % of the work with the CPU partner; other sites not measured ([the study of 2026-11-27](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)). |
| 16 | Jump threading over flags and φs of constants past blocks that do other work, and conditions an earlier test already decided | 1.1-1.3 % | medium | In `oam_add` a flag written on each path (up to three times) and tested twice later, and an inlined callee that tests again what the caller decided, cost 251 master cycles a call: 1.1 % of the work with the CPU partner, 1.3 % solo, from this one function ([the study of 2026-11-27](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)). `Simplify` threads a branch on a φ of constants only where the block does nothing but branch; here the flag is tested after other work, and a condition an earlier test decided is tested again (correlated conditions). A chain of constant returns that is a table (`if (p == 3) return 1; ...`) as a lookup in a constant table would save 89 more. |
| 13 | A constant field offset as the displacement of an indexed access (`LDA a+10,X`) instead of a 24-bit pointer built for each access | 0.9 % measured, up to 2-3 % | low to medium | In `evaluate` the first of two array fields of a struct, at offset 0, indexed by a variable is `LDA a,X`, and the second, at offset 10, a 24-bit pointer to the element built in the frame every pair, plus 10 into a second pointer and `LDA [dp],Y`: 3,010 master cycles a call, 0.9 % of the work ([the study of 2026-11-27](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)). A 24-bit pointer into bank `$7E` is built at run time 349,447 times in that run and 277,141 times solo; if those sites share the cause, 2-3 %; not checked per site. |
| 9 | Value ranges from array bounds | 1-2 % | medium | More 8-bit narrowing, fewer masks. An index into an array needs no range for its access since M9 (ADR-6F8NBESR), but the value ranges do not learn from that access yet. Also for the timing: a loop `i < count` over a global array of 32 is bounded by the counter's type, 255 rounds, where a walk with a pointer up to `&a[count]` gets 32 (`evaluate`'s worst case 2.45 million master cycles against 0.30 million, [the study of 2026-11-27](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)). |
| 10 | Superoptimizer for short hot sequences | 1-3 % | high | Gains spread thin. |
| 7 | Calling convention (catalogue C): the first argument in A, `JMP` for tail calls | <1 % | medium | `ground_px` is called 12,000 times in 800 ticks. For the game's hottest callee, `oam_add` (74,737 calls in 5,730 ticks), it saves about nothing ([the study of 2026-11-27](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)): no call of it is a tail call, and its first parameter is the last it reads, so the callee stores it at once (0 to 8 master cycles a call). The whole call costs it 241 a call, 1.0 % of the work (1.35 % solo), which only inlining saves. The estimate was 1-3 % until then. |
| 11 | `<<8` as a byte store, `MVN` for copies (and `memcpy`), unrolling by hint, small folds | <1 % each | low to medium | Large locally, small on the whole game. Built on 2026-11-28: a constant array's element at a constant index folded, `x * 256` as `XBA` ([history.md](history.md#built-after-0101)). Other small folds found in [the study of 2026-11-27](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen): `(v >> 6) & 1` is six `LSR`, and the start of an inner loop over a struct array, `(i + 1) * 23`, is multiplied by shifts in every round of the outer loop instead of stepped (470 master cycles a call in `separate`). Unrolling the 16 slots of `separate`'s outer scan would save 1,150 a call. |
| 8 | The block layout by a profile by default | none: measured 0.7 % slower | low | Opt-in today (`--block-counts`); needs a profile of the program (`dampf bench --profile`). Measured on the game ([the study of 2026-11-27](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)): with the block counts of the same run the work with the CPU partner grew 0.7 %, and `separate`'s worst case 6 %, although `separate` itself took 0.3 % less. Why is not known; to be understood before it becomes the default. The estimate was about 1 % until then. |

Also in M12:

- 32-bit arithmetic and ordered comparisons, which still go through frame slots (the rule
  `slow-32-bit` of [lib/C_STYLE.md](../lib/C_STYLE.md));
- profile-guided inlining, and code size spent for speed where the profile says it is hot.
  Measured on the game
  ([log](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)):
  `oam_add`'s body copied by hand into its five hottest call sites (80 % of its calls) took 1.3 % off the work with the CPU partner and 2.3 % solo,
  for 1,727 bytes. dampf never inlines it: about 133 MIR instructions and 45 call sites, where a
  callee with several sites may have 60 (`Inline.SMALL`). `level_on_ground`, `vacuum_move` and
  `add_danger` pay the same call of about 240 master cycles 10,000 to 33,000 times a run;
- a tuning option (`--tune`) that tries the parameters chosen today on one game (the inlining
  limit, the block order) on the user's own workload and keeps the fastest build, each candidate
  checked against the PC's results ([optimizations.md](optimizations.md));
- `DAMPF_TABLE`, `DAMPF_PIN_X`, `DAMPF_LIKELY`/`DAMPF_UNLIKELY` and the other transforming
  hints ([hints.md](hints.md));
- faster code for a register write, which the game's IRQ has about 25 cycles for after its wait
  ([ADR-6FRX1GYC](adr/6FRX1GYC-the-game-s-irq-runs-at-a-picture-row-and-writes.md)): `xba` in
  `sdevkit_reg_write_twice` instead of a second load and a register to keep it (7 cycles less: 22
  instead of 29 for a scroll register from a struct's field, measured before `Widths` stored
  both bytes in 8 bits, which took 6 cycles off already);
- the CPU's hardware divider (16 by 8 bits) for a division by a variable whose divisor dampf's
  value ranges prove to fit a byte, chosen automatically, built when a measured program divides
  by variables on a hot path (the examples do it once: Schach's opening book). It replaces the
  intrinsics planned in M10 (dropped on 2026-11-24): the multiplier is used for every product
  since M9, a division by a constant is a multiplication, DMA and the wait for the vertical
  blank are console API calls, and dampf places constant data in its banks itself;
- subset decision 3, 16-bit pointers into RAM ([subset.md](subset.md); moved from M10 on
  2026-11-24): a pointer stored in a struct field, a global or an array takes 4 bytes today, and
  a pointer that provably points only into bank `$7E` could take 2, with cheaper loads and
  dereferences. A program cannot see the size (decision 5 rejects a `sizeof` that differs), so it
  is an optimization, decided and built when a measured program shows the gain; few pointers are
  stored today (the game has 4 pointer fields). Since variables that do not fit into `$7E` go to
  `$7F` ([history.md](history.md#built-after-0101)), a 2-byte pointer also needs a proof of its bank;
- subrange types (`DAMPF_RANGED`, `DAMPF_AS`), only when a profile shows a hot value whose range
  dampf cannot infer ([subrange-types.md](subrange-types.md), ADR
  [ADR-6F0R6Q5P](adr/6F0R6Q5P-value-ranges-are-inferred-first-and-subrange-types.md)).

The split of struct arrays (4) waits until a measured loop asks for it. The rest has to come
from the game doing less work: the pair loop of `separate` (8 % of the play work with the CPU
partner, 12 % solo, on 2026-11-27) and the CPU partner (the game's finding 1, forwarded to it),
as the [checkpoint after M2](history.md#checkpoint-after-m2) concluded.

## Open without a milestone

- **Krautrecker's songs on the desktop and the web.** The SNES plays them, the desktop and the
  web are silent for them; Rachael is to run the real thing, not the preview's WAVs
  ([ADR-6G3QXFJ0](adr/6G3QXFJ0-the-desktop-plays-krautrecker-s-songs-by-running.md)). In this
  order, each step with its check:
  1. **An SPC700 in C** for Rachael: built on 2026-11-30, `lib/rachael/spc700.c` and `apu.c`
     (the I/O registers, the timers and the ports of `dampf.emu.Apu`, without the boot ROM),
     checked against the SingleStepTests suite and against dampf's SPC700
     (`RachaelSpc700Test`, [testing.md](testing.md)). Not used by the library yet.
  2. **The library through the ports on Rachael**: built on 2026-11-30. `lib/rachael/sfx.c`
     writes the ports and runs her SPC700 until the driver answers; the SPC700 and the DSP run
     together, 32 cycles a sample, and what they make during a wait is played next
     ([sound.md](sound.md#on-rachael)). The driver is the kit's forwarding driver in every game,
     since Krautrecker's writes ADSR, echo and looped samples, which her DSP does not play yet, so
     it moved to step 4. The examples' effects sound as before, 5 to 10 samples later, and
     `sound.txt` is the same.
  3. **The rest of the DSP** in `lib/rachael/dsp.c`, which the driver uses and the effects did
     not: ADSR and GAIN's other modes, a sample's loop, noise, pitch modulation, echo with its
     FIR filter and feedback, and the five samples' delay after key on. Each moves out of the
     `unheard` count when it is built. Checked against Krautrecker's S-DSP model, whose preview
     the zip carries (the WAVs of a song made for the check), and against a recording of Mesen,
     for `dev/music_check` and `examples/music`.
  4. **Krautrecker's driver on her SPC700**, in place of the forwarding driver in a game with
     songs: the song plays, the effects pass through it as on the SNES, and the loads and
     commands go through the ports. Checked by the music examples' desktop checks (`unheard 0`)
     and against a recording of Mesen.
  5. **Then** `examples/music` goes into the site's gallery (`dev/build_site.py`).
- **HDMA with indirect tables, when a game needs it.** It needs a call that builds the table per
  platform; direct HDMA does the same with larger tables
  ([ADR-6FSHCP06](adr/6FSHCP06-rachael-draws-modes-0-to-4-mosaic-and-extbg-the.md)).
- **`checkBook` in CI.** It runs by hand in a release's preparation (ADR
  [ADR-6F60ZB4N](adr/6F60ZB4N-the-book-is-brought-in-step-before-a-release-not.md)).
- **The block order checked on the examples.** It was chosen on Blubber Blasen
  ([optimizations-log.md](optimizations-log.md#optimizations-on-the-branch-optimise-2026-11-18));
  the inlining limits have been measured on the examples since
  ([history.md](history.md#m9)), the block order not yet. The documents say which set a
  measurement comes from.
- **Blubber Blasen on the kit's desktop and web builds.** Both switches were handed over to the
  game with M7 and M8. Its own desktop frontend and its own web build go when it has switched;
  the tools its frontend needed are in the kit's window since 0.9.
- **More reference functions** ([reference/](../reference/README.md)), now that `DAMPF_ASM`
  measures them against the optimized code: candidates are the pair loop, Mandelbrot's
  iteration and Steinschlag's cave. Later, from the same brainstorm: `dampf eject`, which writes
  a function's optimized code as the start of a `.s` file, and arguments in registers together
  with M12's calling convention (row 7).
- **The optional layers in the kit's NMI.** A game on the layers (`sdevkit_commit`, the queue,
  the shadow registers, the sprite list) keeps `game_vblank` in the loop, since their state is
  the tick's
  ([ADR-6FS0T4WB](adr/6FS0T4WB-the-kit-s-nmi-runs-the-vertical-blank-of-a-game.md)). The layers
  could publish their own state as a game publishes its struct, so their commit could run in the
  NMI too.
- **A better check of hand-written functions that read globals.** The check of `DAMPF_ASM` and
  `--replace` keeps pointer globals as after start-up, fills the other globals with random
  bytes, which rarely make a state the program has, and makes hand-written code leave its own
  variables as it found them ([hints.md](hints.md#as-built)). It passed a hand-written
  `separate` with a wrong threshold and failed a correct `oam_add`. Ideas: pointer globals set to
  where the program's stores point, globals taken from states a recorded run passes through (a
  `check.txt` played to chosen ticks), the assembly's own BSS left out of the comparison.
- **Less memory for a compile.** Blubber Blasen took 1.8 GB. Moved out of M10 on 2026-11-24:
  dampf's own speed and memory are tuned once it is more or less feature complete.

## Not scheduled for the dev kit

The ROM on a real SNES or a flash cartridge, on NTSC and PAL, and the DMA margin
(`SETUP_LINES`) measured there, until there is hardware (from M5;
[superdevkit-transition.md](archive/superdevkit-transition.md#57-on-a-console-needs-the-hardware)).
macOS (raylib runs there; nobody can test it now), `superdevkit bundle` (one folder with every
target, ready to publish), the desktop running the ROM in an emulator and Mesen as the desktop.
Function pointers in constant tables, which ADR-6F0R668G allows: they were built on the branch
`m10-function-tables` and not merged on 2026-11-24, since no example and no game uses them and a
`switch` on an enum does the same (PR #59 has the example and the reasons); the branch stays for
when a game asks for them.

## Future ideas

Ideas without a milestone; one becomes a step of a milestone when it is decided.

- **dampf in Compiler Explorer.** A local Compiler Explorer (godbolt) knows extra compilers from
  `etc/config/c.local.properties`; a wrapper script takes its gcc-style arguments (`-S -o out.s
  input.c`), calls dampf and turns `.dbg line, "file", N` into the `.file`/`.loc` directives
  Compiler Explorer maps the source lines with. That gives dampf next to gcc, diffs and links
  for an afternoon's work. On godbolt.org itself after publishing: it needs a stable release
  that installs unattended and a pull request to Compiler Explorer's `infra` repository.
- **`dampf explore`.** A local page served by dampf itself, compiling in the JVM, for what
  Compiler Explorer cannot show: the cycles per source line and per function (best and worst
  case, from the timing analysis), the MIR after each pass, the naive and the MIR backend side
  by side, and running the code in `dampf.emu` with its result and cycles against gcc's result
  on the PC. A few days for a first version; worth it once the cycle column is missed in
  Compiler Explorer.
- **`superdevkit studio`.** The CLI serves the labs (BRR Lab first, later graphics, tilemaps,
  sprites) from a small local server (the JDK's own, no dependencies) and opens them in a
  browser window in app mode (`--app=` of Chrome and Edge), which looks like an app without
  Electron or Tauri. A REST API reads and writes the files of the game's folder, so uploading and
  downloading go away, and it runs the kit's own conversions: the lab plays the BRR bytes of
  `superdevkit sfx` instead of its own JavaScript encoder, so what is heard is what the SNES
  plays. A lab only edits the files the CLI reads, so a human in the lab and an agent in the
  files work on the same source; changes on disk reach the open page by server-sent events.
  Needed from the start: listen on `127.0.0.1` only, a random token in the opened URL, every
  path confined to the project folder. The labs stay usable as plain pages. Under WSL the
  browser is started through `wslview` or `cmd.exe /c start`. Tauri is the step after, if a
  native app is wanted, since it wraps the same pages; `dampf explore` could share the server.
  A decision about the kit's shape, so an ADR record when it is taken.
- **A level editor that compiles pictures to tiles,** the first big lab of the studio: levels
  built from smart objects (stretched like a 9-patch, with random variants and colour styles)
  placed to the pixel, and the build makes the tiles, palettes and maps or says why the SNES
  cannot show it ([studio-editor-proposal.md](studio-editor-proposal.md)).
- **A spec of the game, and the AI builds the game from it.** The kit gives no format for the
  spec, only the content tools and a way to check behaviour
  ([game-spec-proposal.md](game-spec-proposal.md)).

### Tests dampf does not have yet

Eight kinds of tests from the survey of how the large compilers are tested, in the order proposed
on 2026-11-23. None is scheduled. Each step's place in the code, its change and how to tell that it
works are in [archive/testing-ideas.md](archive/testing-ideas.md), written on 2026-11-20; where
the two differ, this list is current.

1. **[V1, stress runs](archive/testing-ideas.md#v1-stress-runs).** A seed makes the optimizer's
   legal choices at random: passes skipped or reordered, other inlining limits, arbitrary block
   counts. Not built; the pass limit it builds on exists. The back end was rewritten without it.
   Its choices for selection's patterns and `FrameLayout` stay in the step, since those stay in
   the compiler (`findXCounters`, `findYIndexes`, ADR-6FGF7X0N).
2. **[V5, programs changed where they never ran](archive/testing-ideas.md#v5-programs-changed-where-they-never-ran).**
   Code a run never reaches is changed, and the result must stay the same. Not built. It should
   start from the execution tests and the random programs, which the sanitizer has checked,
   instead of the examples as the step says. It needs block counts from dampf's emulator.
3. **[V2, random joypad input](archive/testing-ideas.md#v2-random-joypad-input-on-the-examples).**
   The naive and the optimized build of an example play the same random input and must agree on
   every tick. Not built. First measure how much of each example its recorded input reaches, and
   build the fuzzer only if that is little: a difference can also be the game's own undefined
   behaviour, which someone then has to tell from a compiler bug.
4. **[V4, every rewrite on every input](archive/testing-ideas.md#v4-every-rewrite-checked-on-every-input).**
   Partly there: `SimplifyTest` checks `Simplify`'s rules on edge values. Open: all inputs for
   `i8`, and the LIR rewrites run on a bare CPU.
5. **[V8, a second opinion for the reference](archive/testing-ideas.md#v8-a-second-opinion-for-the-reference).**
   Partly there: "clang is the tests' reference on the PC"
   ([ADR-6FD2DGP0](adr/6FD2DGP0-clang-is-the-tests-reference-on-the-pc.md)) ended gcc's false
   bounds reports. Open: another compiler on a failure, to tell a wrong reference from a dampf
   bug, and the address sanitizer in the checked build.
6. **[V6, a reducer](archive/testing-ideas.md#v6-a-reducer-for-failing-programs).** A failing
   program shrinks to the lines that matter. Not built; `dev/bisect_passes.sh` already names the
   pass.
7. **[V3, random MIR](archive/testing-ideas.md#v3-random-mir).** Random programs in the optimizer's
   own form, run in the MIR interpreter before and after the passes. Not built.
8. **[V7, a mutation score](archive/testing-ideas.md#v7-a-mutation-score-for-each-pass).** PIT
   breaks one condition of a pass at a time and lists what no test notices. Not built, and whether
   PIT runs on Java 25 class files and JDK 27 has not been checked. Mutation checks are done by
   hand until then.

## History

The concluded milestones, the changes to the plan and the answered questions are in
[history.md](history.md).
