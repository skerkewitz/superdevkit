# ADR-6GF5DXN6: Unbounded loop patterns and what would bound them

**Context.** M11 of the roadmap listed "bounds for more loops: 37 of the game's functions have
none; `DAMPF_TRIPS` for loops without a counter (postponed)". Blubber Blasen left the repository
on 2026-11-19 ([ADR-6F60Z819](6F60Z819-blubber-blasen-is-a-repository-of-its-own-the.md)), so
the 37 cannot be looked at directly. The examples have their own unbounded functions
(`catchme`: `cats_move`, `game_tick`, `glyph`, `hud`, `mouse_move`, `music_load`, `title`,
`title_parade`, and others; `schach`: `attacked`, `book_find`, `console_turn`, `draw_board`,
`draw_level`, `draw_promotion`, `enter`, and more), from the same patterns.

**Decision.** `DAMPF_TRIPS` stays postponed (it needs a per-call counter on the PC that works
across inlining, [hints.md](../hints.md#as-built)); no new analysis rule is built in M11. The
patterns and what would bound each are recorded here for later, so the work of M12 or beyond can
pick one up without a fresh survey.

Patterns found in the examples:

- **Sentinel scan over constant data**: `while (FONT[i] != 0 && FONT[i] != c) i++;`
  (`glyph` in `maze.c`). One counter PHI in the head, stepped by `+1` on `uint8_t`; the exit
  test reads constant data through the counter and has no store. In C the counter wraps and the
  loop could run forever, but with only the counter as loop-carried state and the only reads
  going to constant ROM, iteration 257 reads what iteration 1 did: either the loop exits within
  `2^w` iterations or never. A rule "only loop-carried PHI, no stores in the body: bound is
  `2^w / gcd(step, 2^w)`" would bound this and the `while (s[n]) n++` strings the roadmap named.

- **Counter stepped at a value**: `while (a->sub >= 16) { a->sub = (uint8_t)(a->sub - 16); ... }`
  (`cats_move` in `actors.c`). The loop-carried state is a struct field in memory, which SSA
  does not thread as a PHI, so `CountedLoops` sees no counter. A rule that recognises a load,
  update, store pattern on the same memory place as a virtual counter would bound it; needs
  care that no other store aliases the place during the body.

- **While over a queue or list with a mutable tail**: `while (stage_next < stage_count)`, the
  queues in `sdevkit_commit`, `book_find`'s book walk. The loop-carried comparison reads two
  memory places; one is updated in the body, the other is updated outside. These need
  `DAMPF_TRIPS` (the author knows the upper bound; the compiler cannot without context across
  calls) or a per-call-site bound through the caller.

- **For (;;) in `main`**: the function never returns, which the report already shows as `never`
  and `unbounded`. These are deliberate, and the "unbounded" marking is correct.

**Alternatives.** Build the new "only loop-carried PHI, no stores" rule in `CountedLoops` now:
about a day of careful work (detect the single-PHI pattern, verify no stores, add the rule to
`headRuns`, add exec tests like `exec/sentinel_scan.c`). Rejected for M11: it bounds the
sentinel-scan pattern only, the gain for the examples is small (`glyph` and friends are short),
and building `DAMPF_TRIPS` properly lets the author name the bound without a conservative
pessimism. Build `DAMPF_TRIPS` now: rejected because the PC-side counter is not trivial across
inlining and across the macro rule (hints must expand to plain C on the PC, not to a hidden
state); postponed in [hints.md](../hints.md#as-built).

**Consequences.** The sentinel-scan, memory-counter and queue patterns stay unbounded; the
functions carrying them have no `DAMPF_BUDGET` because of it. A measured budget in `check.txt`
remains the way to guard their frames
([ADR-6GF58DQR](6GF58DQR-pair-loops-use-measured-budgets-dampf-at-most.md)). When one of these
loops costs a measured game its frame budget, the "only loop-carried PHI" rule is the cheapest
first improvement to try, followed by `DAMPF_TRIPS`. The roadmap moves the item from M11 to the
"open without a milestone" list, with the three patterns named.
