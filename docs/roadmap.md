# Roadmap

What comes next for superdevkit, grouped by topic. What is done and released is in
[history.md](history.md) (ADR-6FK7WP0H); an open question becomes an ADR when it is decided, not
before, so rows here cite ADRs and documents for the detail.

## Where things stand

M0 to M11 are concluded ([history.md](history.md#where-dampf-stands)); M10 was released as
0.10.0 on 2026-11-26, Rachael's further picture modes as 0.10.1 on 2026-11-27, music on the
SNES with the first rows of M12 as 0.10.2 on 2026-12-03, and M11 and a large batch of C23
features as 0.12.0 on 2026-12-06. During play the game took 0.594 frames of work per play tick
on 2026-11-27 alone and 0.932 with the CPU partner, its busiest ticks 1.48 and 2.11, against a
goal of 0.6 for the busiest scene, so the compiler work goes on while the game reduces its own
work in parallel ([optimizations.md](optimizations.md#where-things-stand)). Next: fine tuning
(M12).

## Versions

The version is the dev kit's; it is in `build.gradle.kts`, and `dampf --version` prints it. dampfr's
`--version` takes it from `compiler/dampfr/Cargo.toml`, which the build checks against `build.gradle.kts`
(the task `dampfrVersion`).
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
| M12 | Fine tuning: what was left of M4 and M9, until the frame budget is met | 0.12.0 | In progress; plan in [ADR-6GF8FHNB](adr/6GF8FHNB-m12-plan-per-row-state-at-the-start-of-the-branch.md) |

The order follows the likely gain and what each milestone needs from the one before.

## M12: fine tuning (0.12.0)

What was left of M4 and M9, until the frame budget is met. Rows 2 to 11 keep the numbers of the
plan made on 2026-11-17 (the rows not listed are done, [history.md](history.md#m3-and-m4)); rows
13 to 16 and the revised estimates of rows 3, 7, 8 and 9 come from the game's three hottest
functions compared with hand-written code on 2026-11-27
([optimizations.md](optimizations.md#the-games-hottest-functions-by-hand-2026-11-27)); row 12,
from the same study, is built ([history.md](history.md#built-after-0101-released-in-0102)). The order
follows the likely gain. The gains are estimates from the profile's shares unless a row says
measured, and several ideas that looked good measured zero
([optimizations.md](optimizations.md#tried-and-rejected)).

The plan per row (entry points in the code, order of attempt, measurement rules) is in
[ADR-6GF8FHNB](adr/6GF8FHNB-m12-plan-per-row-state-at-the-start-of-the-branch.md).

| # | Idea | Likely gain | Effort | Notes |
| --- | --- | --- | --- | --- |
| 3 | 8-bit stretches: the M flag followed (`REP`/`SEP`) across blocks, `uint8_t` code in 8-bit mode | about 0.5 % more | high | Fewer `AND #$00FF`, and 8-bit accesses are a cycle cheaper. Within a block and in loops over bytes since M9 ([history.md](history.md#m9)); since 2026-11-28 the switches are placed across blocks by a minimum cut (`Widths`), and 16-bit stretches run in 8 bits where the high byte of A is known to be 0 (`HighByteZero`): the examples 1.0 % less work, Blubber Blasen 1.0 % with the CPU partner and 1.1 % solo ([history.md](history.md#built-after-0101-released-in-0102)). Left: the switches placed where B, the high byte of A, is known to be 0, so that the 8-bit code after them may drop more masks (the cut does not know B today; a `SEP` after an `ADC` or a call leaves B unknown, and `oam_add` keeps most of its masks); a cut that counts on B is not exact any more, since a 16-bit instruction can make B unknown that an 8-bit one would keep. Measured on the game after both steps ([log](optimizations-log.md#the-high-byte-of-a-kept-at-zero-in-8-bit-code-2026-11-28-on-the-examples-and-blubber-blasen)): `AND #$00FF` is still 4.1 % of the CPU cycles, most of it in loops over arrays of structs that step their index in 16 bits (`TXA / CLC / ADC #23 / TAX`), where a pair of switches costs more than the mask; that part belongs to row 5. The study of 2026-11-27 put the whole row at 3-5 % ([optimizations-log.md](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen)); in `oam_add` a hand-written version stays in 8 bits from start to end and keeps B at 0, so that `TAX` and `TAY` zero-extend. |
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
| 11 | `<<8` as a byte store, unrolling by hint, small folds | <1 % each | low to medium | Large locally, small on the whole game. Built on 2026-11-28: a constant array's element at a constant index folded, `x * 256` as `XBA` ([history.md](history.md#built-after-0101-released-in-0102)). Built on 2026-12-06: `MVN` for a C struct assignment between two statically-banked addresses (`shadow[i] = sprites[i].visual;`): the new `metasprite` example 7.5 % faster, the others unchanged (ADR-6GHN6628). Other small folds found in [the study of 2026-11-27](optimizations-log.md#the-games-three-hottest-functions-by-hand-2026-11-27-on-blubber-blasen): `(v >> 6) & 1` is six `LSR`, and the start of an inner loop over a struct array, `(i + 1) * 23`, is multiplied by shifts in every round of the outer loop instead of stepped (470 master cycles a call in `separate`). Unrolling the 16 slots of `separate`'s outer scan would save 1,150 a call. |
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
- faster code for a register write, which the game's IRQ has about 25 cycles for after its wait
  ([ADR-6FRX1GYC](adr/6FRX1GYC-the-game-s-irq-runs-at-a-picture-row-and-writes.md)): `xba` in
  `sdevkit_reg_write_twice` instead of a second load and a register to keep it (7 cycles less: 22
  instead of 29 for a scroll register from a struct's field, measured before `Widths` stored
  both bytes in 8 bits, which took 6 cycles off already);
- subset decision 3, 16-bit pointers into RAM ([subset.md](subset.md); moved from M10 on
  2026-11-24): a pointer stored in a struct field, a global or an array takes 4 bytes today, and
  a pointer that provably points only into bank `$7E` could take 2, with cheaper loads and
  dereferences. A program cannot see the size (decision 5 rejects a `sizeof` that differs), so it
  is an optimization, decided and built when a measured program shows the gain; few pointers are
  stored today (the game has 4 pointer fields). Since variables that do not fit into `$7E` go to
  `$7F` ([history.md](history.md#built-after-0101-released-in-0102)), a 2-byte pointer also needs a proof of its bank.

The hint-shaped work that goes with M12 (transforming hints, subrange types) is under "Hints"
below.

The split of struct arrays (4) waits until a measured loop asks for it. The rest has to come
from the game doing less work: the pair loop of `separate` (8 % of the play work with the CPU
partner, 12 % solo, on 2026-11-27) and the CPU partner (the game's finding 1, forwarded to it),
as the [checkpoint after M2](history.md#checkpoint-after-m2) concluded.

## Hints

Not built hints, each taken up when a measured program asks for it
([hints.md](hints.md)):

- **`DAMPF_TRIPS(n)` for loops without a counter.** Postponed, since the PC-side counter is not
  trivial across inlining ([hints.md](hints.md#as-built)). The unbounded loop patterns in the
  examples (sentinel scan, counter stepped at a value, queue walks) and the analysis rule that
  would bound each are in ADR-6GF5DXN6.
- **`DAMPF_AT_MOST(N)`** for a branch taken at most N times per call, so pair loops with a rare
  path (hit kills, drop, pickup) get usable budgets (ADR-6GF58DQR). Measured pair loops today
  use `budget T1 T2` in `check.txt` instead.
- **`DAMPF_SPLIT`**, **`DAMPF_DP`**, **`DAMPF_TABLE`**, **`DAMPF_PIN_X`** and the other
  transforming hints ([hints.md](hints.md)). Each is one pass in the compiler, built when the
  row of M12 it belongs to asks for it. **`DAMPF_LIKELY`** / **`DAMPF_UNLIKELY`** are built
  (ADR-6GH54YWC, measured on the probe of ADR-6GGXPSPP at −14.0 % with no example regression):
  the enclosing branch carries the hint and Licm hoists pure invariants from the likely
  successor as if it were on every round. Open: block layout should also use the hint so the
  taken branch falls through.
- **Subrange types** (`DAMPF_RANGED`, `DAMPF_AS`): only when a profile shows a hot value
  whose range dampf cannot infer
  ([subrange-types.md](subrange-types.md),
  [ADR-6F0R6Q5P](adr/6F0R6Q5P-value-ranges-are-inferred-first-and-subrange-types.md)).

## Explorer and tooling

**dampf explorer** is built: a local two-pane web view (C on the left, 65816 on the right) with
backend and layout toggles, source/asm line map on hover, and autocompile
([explorer/](../explorer/README.md); run with `./gradlew :explorer:run`). It covers the "C
compared to the generated code" use case that godbolt is used for.

Open, in order of likely value:

- **Cycles per source line in the explorer,** best and worst case from the static timing
  analysis ([timing.md](timing.md)). With this the explorer shows what no godbolt instance
  does: the price of each line in master cycles.
- **MIR after each pass in the explorer**, so a user sees what the optimizer actually did at
  each step (a dropdown over the pass list). Useful for teaching the subset and judging a rule
  of the C style guide.
- **Run the code in `dampf.emu` from the explorer**, with the result and the measured cycles
  against gcc's result on the PC. A few days of work; worth it once the explorer covers "what
  was done" and the user needs "what it does".
- **godbolt.org integration.** A dampf adapter wrapping `dampf.Compiler.compile(Options)` is
  small ([explorer/README.md](../explorer/README.md#future-integration-with-the-real-compiler-explorer));
  it needs a stable release that installs unattended and a pull request to Compiler Explorer's
  `infra` repository. The local wrapper (`etc/config/c.local.properties`) is an afternoon's
  work if someone wants dampf next to gcc in a local godbolt first.

Later, bigger pieces (an ADR when decided):

- **`superdevkit studio`, the next steps.** The studio is a Rust server in `server/` and a React app in
  `studio/` on one project folder (ADR-6HB88C5F): files as a tree, code in an editor with highlighting,
  changes on disk shown at once, the game built and run with the kit's command (its output in a panel,
  errors linked to their lines, the web build in a tab), and the BRR Lab, which converts with the kit's
  converter in Rust (ADR-6HBDC88Z), so what is heard is what the SNES plays. Next, in this order: the Map Lab
  as a view of the app, in four stages (ADR-6HBMHPER), all built: the level converter in Rust
  and the API with the look of every cell, the Maps view with its explorer (since in a tab, ADR-6HJ8MJZV) and the editor's core
  (painting, filling, undo, the kinds and numbers of a level), the layer behind and the objects, which
  name the actors they spawn (ADR-6HEG22RP), and the panel of the rules, colours, pictures and new things,
  the levels and their numbers (ADR-6HFMBJQX), and a sprite file as a level's sheet (ADR-6HFKQTGA);
  Krautrecker as a
  package, its editor in a tab; the pixel art editor (ADR-6HCXJQ9H), in stages
  ([studio-pixel-editor.md](studio-pixel-editor.md)), of which four are built: the editor, which draws
  pictures and sprite files in layers and animates the sprites, the sprite file, whose sheet the build makes
  of its layers (ADR-6HE1YR61), the import of Aseprite's files (ADR-6HE5WV09), and selections, shading and
  frames moved; next what the artist asks for; and the Explorer view, a function of the project beside the
  code of the last build, built again on a change while it is shown (ADR-6HGBK23G; step 1 of the
  [brainstorm](archive/brainstorm/studio-compiler-explorer_2026-12-17.md), built; step 2, the function measured in
  the emulator, comes later); the assets in the Project view, a single asset in a tab of its own
  (ADR-6HJ8MJZV, from the [brainstorm's addendum](archive/brainstorm/studio-assets-addendum_2026-12-17.md)), both
  steps built: the list with the pixel art editor's tabs, then the level files, scenes and kinds of actor in
  tabs, the Maps view gone and the Game view the game file's; next a sprite kept once when several kinds use it, and the sprites packed per
  scene (the addendum's point 2). Every release has the studio, started by
  `superdevkit studio` (ADR-6HEFQG2N). Open: when `tools/brr_lab.html` and `tools/map_lab.html` go, the room the songs of Krautrecker's leave for the effects
  in the studio's check, and the browser window in app mode (`--app=` of Chrome and Edge).
- **Map Lab, the next steps.** The level editor ([tools/map_lab.md](../tools/map_lab.md)) handles the
  levels of CatchMe, Steinschlag and Er-Tüp (ADR-6H5QC81Y), and the build brings them into the games
  (ADR-6H6C4G77). One sheet serves several places, with palettes of the level file (ADR-6H6H47N1).
  CatchMe's mazes, with the house, the tunnels and the cheese, come from its file alone.
  The studio's Map Lab makes everything a level file holds, the numbers every level has, a wall of 16
  `edges` and the order of the kinds included (ADR-6HFMBJQX), which the page leaves to the file.
- **The studio's asset model.** Assets that build on each other (image, sprite, animation, actor, map
  with spawn points and triggers) and behaviour made from drop-downs (state machines, behaviours with
  numbers, "if … then …" rows), all compiled to C, each part optional and never slower than
  hand-written code; for someone who makes pixel art and does not program. First a thin slice:
  CatchMe made again in the studio, next to the hand-written one, then Steinschlag and Er-Tüp. The
  Map Lab's objects wait for it (ADR-6HCWVW94; [brainstorm](brainstorm/studio-asset-model_2026-12-16.md);
  the assets and how they relate: [studio-assets.md](studio-assets.md); the slice's plan, in four steps:
  [studio-catchme-slice.md](studio-catchme-slice.md)). Step 1, the data, is done: animations, kinds of
  actor, pools, spawn points, variables and save RAM as asset files ([studio-asset-files.md](studio-asset-files.md)),
  `examples/studio/catchme` built from them. Step 2, the behaviour, is done: states, events of rows with
formulas, the behaviour "walk" and the library of conditions and actions in `sdevkit/game/` (ADR-6HDA87MF,
ADR-6HDA8774); CatchMe's mouse and cats are rows. Step 3, the game, is done: scenes with states, texts and
fonts, change events of variables, touch events, the screen's setup, and the frame rhythm the build writes
(ADR-6HDNJ4W5); CatchMe has no C left. Step 4, the studio, is done: the Game view, with the scenes and kinds
of actor as pages, the rows as sentences with formula fields (ADR-6HDRD33B). Its sprites are a sprite file of the
pixel art editor now. Next: the person the studio is for tries it.
- **A level editor that compiles pictures to tiles,** the first big lab of the studio: levels
  built from smart objects (stretched like a 9-patch, with random variants and colour styles)
  placed to the pixel, and the build makes the tiles, palettes and maps or says why the SNES
  cannot show it ([studio-editor-proposal.md](studio-editor-proposal.md)).
- **A spec of the game, and the AI builds the game from it.** The kit gives no format for the
  spec, only the content tools and a way to check behaviour
  ([game-spec-proposal.md](game-spec-proposal.md)).

## Kit and library

- **The `superdevkit` command in Rust.** Java leaves the kit (ADR-6HBNK8N7), and with the compiler's tests
  moved the command is the Java that is left. [command-in-rust.md](command-in-rust.md) lists every class of
  `cli/` and every other piece of Java a release or the command needs, with its decision and where its Rust
  goes; then the order of the pull requests next to the test port, the release zip without a Java runtime, and
  what replaces Gradle. The plan waits for review; its open questions come first.
- **HDMA with indirect tables, when a game needs it.** Needs a call that builds the table per
  platform; direct HDMA does the same with larger tables
  ([ADR-6FSHCP06](adr/6FSHCP06-rachael-draws-modes-0-to-4-mosaic-and-extbg-the.md)).
- **The optional layers in the kit's NMI.** A game on the layers (`sdevkit_commit`, the queue,
  the shadow registers, the sprite list) keeps `game_vblank` in the loop, since their state is
  the tick's ([ADR-6FS0T4WB](adr/6FS0T4WB-the-kit-s-nmi-runs-the-vertical-blank-of-a-game.md)).
  The layers could publish their own state as a game publishes its struct, so their commit
  could run in the NMI too.
- **Blubber Blasen on the kit's desktop and web builds.** Both switches were handed over to
  the game with M7 and M8. Its own desktop frontend and its own web build go when it has
  switched; the tools its frontend needed are in the kit's window since 0.9.
- **More reference functions** ([reference/](../reference/README.md)), now that `DAMPF_ASM`
  measures them against the optimized code: candidates are the pair loop, Mandelbrot's
  iteration and Steinschlag's cave. Later, from the same brainstorm: `dampf eject`, which
  writes a function's optimized code as the start of a `.s` file, and arguments in registers
  together with M12's calling convention (row 7).

## Testing

- **dampf's tests moved to dampfr, then dampf deleted.** Java leaves the kit, and dampf goes once its tests
  are moved (ADR-6HBNK8N7). [test-migration.md](test-migration.md) lists every Java test class with its
  decision and the order of the pull requests: first the unit tests that need nothing new, dampfr-emu's
  API, and a runner with clang as the PC reference; the stored references last, while dampf is still there.
  The plan waits for review; its open questions come first.
- **A better check of hand-written functions that read globals.** The check of `DAMPF_ASM` and
  `--replace` keeps pointer globals as after start-up, fills the other globals with random
  bytes, which rarely make a state the program has, and makes hand-written code leave its own
  variables as it found them ([hints.md](hints.md#as-built)). It passed a hand-written
  `separate` with a wrong threshold and failed a correct `oam_add`. Ideas: pointer globals set
  to where the program's stores point, globals taken from states a recorded run passes through
  (a `check.txt` played to chosen ticks), the assembly's own BSS left out of the comparison.
- **Eight kinds of tests from the 2026-11-23 survey** of how the large compilers are tested.
  None is scheduled; each step's place in the code, its change and how to tell that it works
  are in [archive/testing-ideas.md](archive/testing-ideas.md).

  1. **[V1, stress runs](archive/testing-ideas.md#v1-stress-runs).** A seed makes the
     optimizer's legal choices at random: passes skipped or reordered, other inlining limits,
     arbitrary block counts. Not built; the pass limit it builds on exists.
  2. **[V5, programs changed where they never ran](archive/testing-ideas.md#v5-programs-changed-where-they-never-ran).**
     Code a run never reaches is changed, and the result must stay the same. Not built; needs
     block counts from dampf's emulator.
  3. **[V2, random joypad input on the examples](archive/testing-ideas.md#v2-random-joypad-input-on-the-examples).**
     The naive and the optimized build of an example play the same random input and must agree
     on every tick. Not built. First measure how much of each example its recorded input
     reaches; build the fuzzer only if that is little.
  4. **[V4, every rewrite on every input](archive/testing-ideas.md#v4-every-rewrite-checked-on-every-input).**
     Partly there: `SimplifyTest` checks `Simplify`'s rules on edge values. Open: all inputs
     for `i8`, and the LIR rewrites run on a bare CPU.
  5. **[V8, a second opinion for the reference](archive/testing-ideas.md#v8-a-second-opinion-for-the-reference).**
     Partly there: clang is the tests' reference on the PC
     ([ADR-6FD2DGP0](adr/6FD2DGP0-clang-is-the-tests-reference-on-the-pc.md)). Open: another
     compiler on a failure, to tell a wrong reference from a dampf bug, and the address
     sanitizer in the checked build.
  6. **[V6, a reducer for failing programs](archive/testing-ideas.md#v6-a-reducer-for-failing-programs).**
     A failing program shrinks to the lines that matter. Not built; `dev/bisect_passes.sh`
     already names the pass.
  7. **[V3, random MIR](archive/testing-ideas.md#v3-random-mir).** Random programs in the
     optimizer's own form, run in the MIR interpreter before and after the passes. Not built.
  8. **[V7, a mutation score](archive/testing-ideas.md#v7-a-mutation-score-for-each-pass).**
     PIT breaks one condition of a pass at a time and lists what no test notices. Not built;
     whether PIT runs on Java 25 class files and JDK 27 has not been checked. Mutation checks
     are done by hand until then.

## Build, docs, CI

- **`checkBook` in CI.** It runs by hand in a release's preparation
  ([ADR-6F60ZB4N](adr/6F60ZB4N-the-book-is-brought-in-step-before-a-release-not.md)); a CI
  step would catch stale pages before the release PR.
- **The block order checked on the examples.** It was chosen on Blubber Blasen
  ([optimizations-log.md](optimizations-log.md#optimizations-on-the-branch-optimise-2026-11-18));
  the inlining limits have been measured on the examples since
  ([history.md](history.md#m9)), the block order not yet. The documents say which set a
  measurement comes from.

## Compiler's own costs

- **Less memory for a compile.** Blubber Blasen took 1.8 GB. Moved out of M10 on 2026-11-24:
  dampf's own speed and memory are tuned once it is more or less feature complete.

## Future ideas

Pieces that would be nice but are not needed in practice today; they get moved out of this
section when a measured need shows up.

**Better C debugging in Mesen.** Mesen shows source lines and global names today; a richer
view would show C types, struct fields and function locals. The dampf side has shipped the
cc65-style hex type codes for the simple types (`A0` void, `81` uint8_t, `91` int8_t,
`82` uint16_t, `92` int16_t, `83` uint32_t, `93` int32_t, pointer `55 <inner>`;
ADR-6GF6JD3A). What is still open:

- **The MesenCE patch to read the new csym fields** (upstream, ADR-6GF6M5M8). A cool patch
  that also helps NES developers who use cc65, but we have not needed it ourselves (Rachael
  covers the debugging day-to-day), and it lives in a repository we do not control.
- **Struct and array encoding in csym**, and `offs` on direct-page locals. Would complete
  the type codes the patch reads.
- **`.dbg func`/`.dbg sym` from the MIR backend.** Only the naive backend emits them today;
  a MIR build shows no C symbols at all in Mesen. Needs AST type information threaded into
  `MirCodeGen` (MIR lost signedness).
- **HDMA at frame level in the timing report.** The "frame" section
  ([timing.md](timing.md#the-frame-as-a-whole-level-3)) counts DRAM refresh, the NMI once and
  the IRQ per invocation; HDMA channels are turned on at run time, so an HDMA-per-frame line
  would need a declaration like the IRQ's `SDEVKIT_IRQ_HDMA` (ADR-6FVWK4JE).

**The CPU's hardware divider (16 by 8 bits)** at `$4204`–`$4206`, for a division by a variable
whose divisor dampf's value ranges prove to fit a byte. 16 cycles against ~150–250 for the
software routine, but every real case we have divides by a constant (the multiplier handles
that since M9) or by a value over 255. The examples divide by a variable once (Schach's opening
book, cold path), and no in-repo workload makes the divider pay. Moved out of M12 on 2026-12-06;
built when a measured program divides by a byte-sized variable on a hot path.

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

## History

The concluded milestones, the changes to the plan and the answered questions are in
[history.md](history.md).
