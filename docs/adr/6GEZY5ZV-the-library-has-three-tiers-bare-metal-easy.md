# ADR-6GEZY5ZV: The library has three tiers: bare metal, easy, optional

**Context.** The kit's headers live in `lib/include/sdevkit/`. Until now they came in two shapes:
the console API's core in `sdevkit/snes.h` and `sdevkit/loop.h`, and a set of optional layers in
flat sibling files (`shadow.h`, `sprites.h`, `queue.h`, `input.h`, `publish.h`, plus the umbrella
`easy.h` that includes four of them). ADR-6FNPPCSX established that split: the core is the
hardware at once, the layers sit on top. In practice two kinds of "optional" quietly lived in
that one bag: pieces that *mediate* the hardware and have a faster direct path (the shadow,
sprites, queue and input layers), and reference implementations the kit cannot pick for a game
but where the version here is as good as any (fixed-point arithmetic, data tables). Grouping
them together meant a newcomer could not see from the include path whether a layer cost cycles
or not.

At the same time, every SNES game needs fixed-point arithmetic — the 65816 has no FPU — and each
of the kit's examples carried its own: `ertuep` 12.4, `mandelbrot` 4.12, `mode7` and `modes` 8.8
with a duplicated sine table. Blubber Blasen has a working `fixed.h`. The roadmap item that
triggered this record is "Optional fixed-point headers: 8.8, 4.12 and 12.4"
(`docs/archive/brainstorm/fixed-math-api_2026-12-05.md`). The brainstorm asked where the new headers
should live, and the answer settled the shape of the whole library.

**Decision.** This amends ADR-6FNPPCSX. The headers in `lib/include/sdevkit/` sit in three tiers:

- **`sdevkit/`** — bare metal. The hardware itself and the main loop. A game cannot go faster
  than this. Members: `snes.h`, `loop.h`, `irq.h`.
- **`sdevkit/easy/`** — convenience. Each piece mediates the hardware and has a faster direct
  path through `snes.h`. Members: `shadow.h`, `sprites.h`, `queue.h`, `input.h`, `commit.h`
  (which was `sdevkit_commit()` inside the old `easy.h`), `publish.h`. The top-level
  `sdevkit/easy.h` stays as the umbrella: `#include "sdevkit/easy.h"` pulls `shadow.h`,
  `sprites.h`, `queue.h`, `input.h` and `commit.h`. `publish.h` is in the tier but not in the
  umbrella: it redefines `game_tick`/`game_vblank`, which a game that only wants the register
  shadow does not want.
- **`sdevkit/optional/`** — reference implementations. The kit cannot pick for a game what
  format of fixed-point to use, but once one is picked the kit's version is as good as any.
  Members: `fixed8_8.h`, `fixed4_12.h`, `fixed12_4.h` (each with signed and unsigned type, a
  compile-time constant macro, `_from_int`/`_to_int`/`_mul`/`_div` as `static inline`), and
  `sintab8_8.h` (a 256-entry sine table in 8.8 as `static const`). Nothing in the core or in
  `easy/` depends on anything in `optional/`.

Each piece is opt-in by `#include`: a game that does not include a header pays nothing for it.
The sine table is `static const` so each translation unit that includes it gets its own copy
(opt-in by inclusion, no trust in dampf's dead-data pass).

The examples move to the new tiers in the same release: `ertuep` to `fixed12_4.h`, `mode7` and
`modes` to `fixed8_8.h` + `sintab8_8.h`, and `mandelbrot` is split into `examples/mandelbrot/`
(uses the `sdevkit_fx4_12` type from `fixed4_12.h`) and `examples/mandelbrot_handrolled/` (keeps
the inline `int16_t` and the hand-written shifts). The two sibling folders produce the same
picture, so `dev/bench_examples.sh` reports the cycles of each and the header's cost can be
measured.

**Alternatives.**

- A flat `sdevkit/` with every optional header as a sibling, as before. A newcomer cannot see
  from an include path whether a layer costs cycles or is only a vocabulary; the convention
  "optional means two different things" is implicit.
- Fixed-point as macros in a single header. Macros do not type-check their arguments and have
  the parenthesisation traps C has known for decades; `static inline` has neither problem now
  that dampf inlines at every call (ADR-6FVMCY48). When Blubber Blasen's `fixed.h` was written,
  inlining did not drop the body, so macros were the right choice there.
- The sine table as a separate `.c` file in `lib/`. The kit's C sources live per-target
  (`lib/snes/`, `lib/desktop/`, `lib/web/`); a target-independent `.c` would need either three
  copies (one per target, with drift risk) or a new `lib/optional/` concept with build-system
  plumbing in three places. A `static const` inside the header has one source of truth, no
  build changes and no new convention. Reconsider if a future optional module ships code (not
  just data) that cannot fit in `static inline`.
- Full math suite (`fx_abs`, `fx_min`, `fx_max`, `fx_floor`, `fx_round`, `fx_ceil`). The kit's
  C_STYLE guide wants plain operators where they work (`a + b`, not `fx_add`), so wrapping them
  adds names without adding value. Only `_mul` and `_div` have a real reason to exist in the
  header: the `int32_t` cast and the shift are where real games get fixed-point wrong.

**Consequences.** Every example and every piece of the kit library updated its `#include` lines
in the same change: `#include "sdevkit/shadow.h"` is now `#include "sdevkit/easy/shadow.h"` (and
likewise for `sprites.h`, `queue.h`, `input.h`, `publish.h`). `#include "sdevkit/easy.h"` is
unchanged; it is still the umbrella. The examples that use fixed-point gain a new include; the
others are untouched. Blubber Blasen will replace the body of its `src/game/fixed.h` with
`#include "sdevkit/optional/fixed8_8.h"` after the release that ships this; its replay tests
are the final check that the shape matches BB's needs.

The scanning tests (`LibApiTest`, `LibCostTest`, `LibDocTest`, `LibNamesTest`,
`SnesHardwareGuideTest`) and the Doxyfile walk the headers recursively; the cost table in
`lib/README.md` lists every function in the easy tier as before. `AdrTest` keeps the table and
the files in agreement.
