# Fixed-point math API for superdevkit — brainstorm 2026-12-05

Branch: `skerkewitz/Provide-optional-fixed-math-api`. Roadmap item 21.

## Problem

Every game on the SNES needs fixed-point arithmetic, because the 65816 has no FPU.
The kit ships none, so each example writes its own:

- `examples/ertuep/src/ertuep.h:20` has 12.4 with `FX(px) ((px) * 16)` and
  `PX(v) ((v) >> 4)`.
- `examples/mandelbrot/src/mandelbrot.c` does 4.12 inline, with an `int32_t`
  product and an explicit `>> 12`.
- `examples/mode7/src/mode7.c:20` and `examples/modes/src/modes.c:34` both carry
  the same 8.8 sine table and reduce products with `>> 8`.
- Blubber Blasen's `src/game/fixed.h` has signed 8.8 (`int16_t`) with
  `FX(i, frac256)`, `FX_INT`, `FX_FROM_INT`, plus an unsigned 8.8 (`uint16_t`)
  for playfield positions (`PX`, `TO_POS`).

Three formats across four files, zero shared code. A newcomer who reads the
examples learns three conventions and finds no header to include.

Constraints:

- Correctness first: every behaviour matches gcc on x86-64 bit for bit
  (ADR-6F0R64GD).
- `>> 8` on a 16-bit value stays a `>> 8` in the C, so dampf's ByteLoads keeps
  firing (`docs/inside/optimizations.md`).
- Multiply by a constant stays a `*` in the C (`lib/C_STYLE.md`'s
  `slow-hand-shifts`), not a hand-shift.
- The new code is optional: the core of the kit does not depend on it.

## Who is affected

- A newcomer reading `examples/` sees ad-hoc conventions and no header to
  `#include`. The reference implementation is for them.
- An experienced author with their own fixed-point code is fine as they are.
  The headers are opt-in; nothing forces a game off its own types.
- Blubber Blasen has its own `fixed.h`. After this lands, BB replaces the body
  of its header with an `#include` and the replays stay green.
- dampf itself gains an in-repo test of its optimiser's fixed-point paths
  (ByteLoads, `slow-hand-shifts`, `fast-multiply-bytes`). Today only the
  examples and BB exercise them.
- A user picking a format gets one place that covers the three common ones.
  Writing a custom format stays open for anyone who wants it.

## The three tiers (settled during the session)

The kit reorganises `lib/include/sdevkit/` into three tiers:

| Tier | Meaning | Members |
|------|---------|---------|
| `sdevkit/` | Bare metal. The hardware itself and the main loop. You cannot go faster than this. | `snes.h`, `loop.h`, `irq.h`, `publish.h` (verify before the move) |
| `sdevkit/optional/` | Reference implementations. The kit cannot pick for you, but once you have picked, this version is as good as any. | `fixed8_8.h`, `fixed4_12.h`, `fixed12_4.h`, `sintab8_8.h` (new) |
| `sdevkit/easy/` | Convenience. Mediation that has a faster direct path. | `shadow.h`, `sprites.h`, `queue.h`, `input.h`, `commit.h` (new; see below) |

`sdevkit/easy.h` stays as the umbrella at the top level (same convention as
`SDL.h`, `curl.h`, `raylib.h`): `#include "sdevkit/easy.h"` pulls the whole
`easy/` tier. `sdevkit_commit()`, which `easy.h` declares today, moves to a new
`sdevkit/easy/commit.h`; `easy.h` becomes a pure aggregator.

Every example and Blubber Blasen's game code updates its `#include` lines in the
same PR.

## Shared background for the ideas below

- dampf inlines `static inline` functions at every call (ADR-6FVMCY48), so a
  function form of the operations is viable. When Blubber Blasen's `fixed.h`
  was written, it was not; BB uses macros for that reason.
- `>> 8` on a 16-bit value compiles to a byte load. The headers keep that form.
- `a * 16` outruns `a << 4` after folding (`slow-hand-shifts`): the headers
  multiply by the factor rather than shift.
- Each format ships two signednesses. BB's experience: 8.8 velocities are
  signed `int16_t`, 8.8 positions are unsigned `uint16_t` (playfield 0 to 255).
  The kit follows the same convention.

## Ideas

### API surface for one format header

**A. Vocabulary only.** Type, `SDEVKIT_FX8_8(i, frac)` constant macro,
`_from_int`, `_to_int`. The user still writes `((int32_t)a * b) >> 8` themselves.

How it works: the header is about 20 lines. Signed and unsigned types side by
side. Nothing more.

Why it's a good idea: smallest possible footprint. The kit takes no position on
what fixed-point math means beyond the type.

**B. Vocabulary + `mul`.** A plus `sdevkit_fx8_8_mul(a, b)` as `static inline`.

How it works: multiply is where games get it wrong (missing `int32_t` cast,
wrong shift, sign extension). Divide is rare enough to leave to the user.

Why it's a good idea: covers the single mistake class the kit can eliminate
for everybody.

**C. Vocabulary + `mul` + `div`.** B plus `sdevkit_fx8_8_div(num, den)` as
`static inline`. Add and subtract stay as `+` and `-`.

How it works: `mul` uses `(int32_t)a * b >> shift`; `div` uses
`((int32_t)num << shift) / den`. One pair per signedness per format. Add/sub
stay plain C because `lib/C_STYLE.md` wants them that way.

Why it's a good idea: matches the "reference implementation" promise — the two
operations where the kit's version is objectively as good as any.

**D. Full math suite.** C plus `fx_abs`, `fx_min`, `fx_max`, `fx_floor`,
`fx_round`, `fx_ceil`, maybe `fx_sign`.

How it works: one `static inline` per operation. About 100 lines per header.

Why it's a good idea: nothing left for the user to invent.

**E. Mirror Blubber Blasen's `fixed.h` for 8.8; invent 4.12 and 12.4 the same
way.** BB's shape is vocabulary-only.

How it works: copy the signed+unsigned types and the macros out of BB, follow
the same pattern for the other two formats.

Why it's a good idea: lowest design risk. The shape has run in production for
months; the replay tests validated it.

**F. One header `fixed.h` with all three formats.**

How it works: a single `sdevkit/optional/fixed.h` defines all three types and
all operations.

Why it's a good idea: one include covers a game's lifetime, even if the game
changes format mid-prototype.

**G. (wild) `_Generic` dispatch.** One `sdevkit_fx_mul(a, b)` that picks the
right implementation from the argument type.

How it works: C11 `_Generic` selects `fx8_8_mul` or `fx4_12_mul` by type. First
needs confirming that dampf accepts `_Generic`.

Why it's a good idea: shorter call sites. Format disappears from the call.

**H. (drops the requirement) Ship a book chapter, no headers.** "Fixed-point on
the SNES" in `docs/book` with the three patterns. Each example keeps its own
three-line defines.

How it works: no code changes to the kit. One new doc page.

Why it's a good idea: zero maintenance burden. New users copy three lines from
the book.

### Sine tables

**E1.** `fixed8_8.h` ships `SDEVKIT_FX8_8_SIN[256]` as `extern const int16_t`.
Needs trusting that dampf drops unused const arrays.

**E2.** Tables stay with each example. The duplication between `mode7.c` and
`modes.c` stays.

**E3.** Separate `sdevkit/optional/sintab8_8.h` (declaration) and
`lib/src/sintab8_8.c` (definition). One axis per header; a game opts in by
`#include` rather than by trusting dead-data elimination.

### Mandelbrot

**M1.** Switch the one `mandelbrot.c` to `fixed4_12.h`. The inline multiply and
shift disappear.

**M2.** Keep `mandelbrot.c` hand-rolled, add a comment pointing at
`sdevkit/optional/fixed4_12.h`. The example teaches how to roll your own; the
header exists for games that do not want to.

**M3.** Two sibling folders: `examples/mandelbrot/` (uses the header) and
`examples/mandelbrot_handrolled/` (keeps today's inline math). Both compile,
both have a replay check, both run under `dev/bench_examples.sh`. Graphics and
menu duplicate; benchmark numbers come for free.

## Ratings

| Idea | Realistic | Cost | Fragility | Solves it | Works for others | New problems | Reversible | Fits plans |
|------|-----------|------|-----------|-----------|------------------|--------------|------------|------------|
| A vocab only | Yes | hours | None | Partly, hard op stays outside | Beginners still write mul wrong | Users keep making the same bug | Trivial | Fits optional tier but under-delivers on "reference" |
| B +mul | Yes | hours | Low; test mul against gcc | Mostly | Works for most games | "Where's div" stays | Trivial | Matches promise minus one op |
| C +mul +div | Yes | half a day per header | Low; test both against gcc | Yes for the common ops | Works for all three formats, signed and unsigned | Users will ask for abs/min/max next | Trivial | Matches the promise |
| D full suite | Yes | day per header | Maintenance per op | Over-solves | Works for everyone, at the cost of C_STYLE's "write plain operators" | Wraps `+`/`-`/`abs` that gain nothing from wrapping | Trivial | Conflicts with C_STYLE's rules |
| E BB's shape | Yes | hours | Low | Partly; no mul/div | Works for BB; under-covers 4.12 and 12.4 | 4.12 and 12.4 shapes are invented, not validated | Trivial | Lower ambition than the roadmap item |
| F one header | Yes | half a day | Low | Yes | Works for any game | Every game pays include cost for three types | Medium; splitting later breaks includes | Conflicts with "optional means pick" |
| G `_Generic` | Unknown; needs dampf support check | Unknown | Format disappears from call site | Partly | Shorter call sites | Reader cannot see format at call site | Trivial if supported; impossible if not | Unknown |
| H book chapter | Yes | hours | None | No; does not deliver a header | Works for copy-paste users | Every game still writes its own | Trivial | Contradicts the roadmap item |
| E1 table in header | Yes | hours | Depends on dampf's dead-data pass | Yes if verified | Works for all 8.8 users | A game using 8.8 without sine pays 512 bytes until verified | Trivial | Fits if verified; open risk if not |
| E2 tables in examples | Yes | none | None | Partly; duplication stays | No change for games | Duplication stays | Trivial | Status quo |
| E3 sintab8_8.h separate | Yes | hours | None | Yes | Works for all 8.8 users | None | Trivial | Fits; one axis per header |
| M1 full switch | Yes | hours | None | Yes for coverage; loses teaching | Works for header users | Teaching value dropped | Trivial | Fits but at a teaching cost |
| M2 keep hand-rolled | Yes | minutes | None | Partly; no in-repo test of 4.12 header | Works for everyone | No measurement of header overhead | Trivial | Teaches but does not test |
| M3 two folders | Yes | medium; graphics/menu duplicate | Low | Yes; teaches, tests, measures | Everyone gets a benchmark number | Graphics and menu duplicate | Easy to merge later | Best fit for the kit's "measure everything" rule |

## Recommendation

**C** for the API surface, **E3** for sine, **M3** for mandelbrot, inside the
three-tier directory restructuring, in one PR.

Trade-off: the PR is wide. It touches every example, Blubber Blasen's `#include`
lines, and introduces a new tier as a concept. The payoff: the kit has a
reference implementation for the one piece of arithmetic every SNES game needs,
in the one place the examples agree to look. And M3 turns the "is the header as
fast as hand-rolled" question from an opinion into a cycle count.

## Decision

The user picked, during the session:

- Three tiers: `sdevkit/` (bare metal), `sdevkit/optional/` (reference), `sdevkit/easy/` (convenience).
- **C**: vocabulary + `mul` + `div` per format, as `static inline`. Macros only for compile-time constants.
- Signed and unsigned types in the same header per format (`sdevkit_fx8_8` and `sdevkit_ufx8_8`; same for 4.12 and 12.4).
- **E3** for sine: separate `sdevkit/optional/sintab8_8.h` + `lib/src/sintab8_8.c`.
- **M3** for mandelbrot: two sibling example folders, benchmarkable through `dev/bench_examples.sh`.
- `sdevkit/easy.h` stays as the umbrella at the top level; `sdevkit_commit()` moves to `sdevkit/easy/commit.h`.
- All examples migrate to the new include paths in the same PR.
- One PR covers the restructuring and the fixed-point addition.

## Open questions

- Does dampf's C subset accept `static inline` in headers the way GCC does?
  Expected yes per ADR-6FVMCY48; worth confirming before writing the headers.
- Does `>> 8` on an `int32_t` (as in `(int16_t)(((int32_t)c * zoom) >> 8)` in
  `mode7.c:175`) get the same ByteLoads treatment, or only on 16-bit? Needs
  reading `dampf.backend` before relying on it inside `_mul`.
- For `_div`: is `((int32_t)num << shift) / den` the right form for all three
  formats, or does 4.12 need something different given its narrow range?
- Is `publish.h` really bare metal, or does it belong in `easy/`? Verify its
  contents before placing it.
- Blubber Blasen's follow-up: a BB PR that replaces the body of
  `src/game/fixed.h` with `#include "sdevkit/optional/fixed8_8.h"` after the
  release that ships this. Not this PR.
