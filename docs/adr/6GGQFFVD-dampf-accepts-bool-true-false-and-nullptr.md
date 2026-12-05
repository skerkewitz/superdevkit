# ADR-6GGQFFVD: dampf accepts bool, true, false and nullptr

**Context.** C23 makes `bool`, `true`, `false` and `nullptr` reserved keywords instead of
library macros: no `<stdbool.h>` is needed, `true` and `false` have type `bool`, and
`nullptr` replaces `NULL` as the typed null-pointer constant. The grammar already carried
the tokens (`Bool`, `True`, `False`, `Nullptr`), but the front end rejected them as
"not supported yet". The subset of ADR-6F0R64GD lists `_Bool` among the rejected types, out
of caution; it did not take a position on the predefined constants.

A game using the kit cannot write `bool is_open = true;` or `p = nullptr;` without either
dropping to `uint8_t is_open = 1;` and `(uint8_t *)0`, which lose the intent, or pulling in
`<stdbool.h>` and `<stddef.h>`, which brings macros instead of types. Both detours have
nothing to do with the SNES.

**Decision.** The front end accepts `bool` and `_Bool` as types, and `true`, `false` and
`nullptr` as primary expressions.

- `bool` and `_Bool` map to the same storage as `uint8_t`: one byte, unsigned. The two names
  are accepted only on their own; combining `bool` with `signed`, `unsigned`, `short`, `int`
  etc. is rejected with a clear message. On the PC with clang in `-std=c23`, a `bool` is
  also one byte, so a global or a struct field has the same layout bit for bit.
- `true` and `false` are integer constants with value 1 and 0 and type `int32_t` (the type
  of integer constants in dampf). An assignment to a `bool` object narrows to one byte, the
  same as any `int` constant assigned to a `uint8_t`.
- `nullptr` is an integer constant with value 0 and type `int32_t`. In a pointer context
  (initialiser, assignment, cast, equality or inequality with a pointer) the existing
  "integer 0 is a null pointer constant" path takes over (`assignConvert`, `nullPointer`),
  so `uint8_t *p = nullptr;` and `p == nullptr` compile to the same IR as `p = 0` and
  `p == 0`. Correctness to gcc on x86-64 (ADR-6F0R64GD) is not affected: a null pointer is
  an all-zero pointer on both sides.

ADR-6F0R64GD is not amended; its central rule (bit-for-bit match with gcc on x86-64) still
holds. The list of rejected types in that record stays as written, except that `_Bool` is no
longer rejected. The subset doc (`docs/subset.md`) is the authority on the current type list.

**Alternatives.**

- *Leave the subset without `bool`.* Game code keeps writing `uint8_t flag;` with the
  convention 0/1, and `#define TRUE 1`-style macros creep back in. The two-hour cost of
  wiring `bool` is far less than the readability loss across a growing game.
- *Make `bool` a distinct type from `uint8_t`.* C23 permits either: `bool` is a separate
  type, but its representation is implementation-defined (a 1-byte unsigned integer is the
  common choice). A distinct `Type.Int.BOOL` would let `_Generic` dispatch on it and would
  complain about `uint8_t b = -1;`-style sloppiness. Not worth the churn today: the game
  code has no `_Generic` yet, and `bool`-as-`uint8_t` is what clang gives us on the PC in
  practice.
- *Give `true`, `false` and `nullptr` their C23 types (`bool` and `nullptr_t`).* Needs a
  nullptr-sentinel marker in the AST so the type checker can refuse `int x = nullptr;` and
  still accept `p = nullptr;` on any pointer. The simple "int constant 0" form rejects a
  few programs clang warns about (`int x = nullptr;` compiles on dampf today), but no game
  code hits them. Can be tightened later without a source-code change in the game.
- *Add `<stdbool.h>` and `<stddef.h>` to dampf's bundled headers.* Would make the old C99
  spellings work (`bool` via `#define bool _Bool`, `NULL` via `#define NULL ((void*)0)`),
  but it is the wrong direction: C23 moves these into the language, so we follow.

**Consequences.**

- The subset (docs/subset.md) adds `bool` and `_Bool` to its type list and names `true`,
  `false` and `nullptr` as predefined constants.
- The exec tests `c23_bool.c` and `c23_nullptr.c` lock the feature in: every assignment,
  comparison and function call through a `bool` or `nullptr` must agree with clang on the
  PC. A later record can tighten the typing (point three of *Alternatives*) without
  rewriting these tests.
- The reference clang build already runs with `-std=c23` since ADR-6GEDNF5K, so no flag
  changes are needed.
- The game code may now say `bool is_open = true;` and `p = nullptr;` where it meant that.
  `#define TRUE 1` and `(uint8_t *)0` stay legal; the subset does not force a rewrite.
