# ADR-6GK64V8X: nullptr rejects non-pointer targets

**Context.** ADR-6GGQFFVD added `nullptr` as an integer constant with value 0 and
type `int32_t`, relying on the existing "integer 0 is a null-pointer constant" path
in `assignConvert` to turn it into a null pointer where the context demands one.
That record listed the loose typing as an open item: "A later record can tighten the
typing (point three of *Alternatives*) without rewriting these tests."

The looseness lets `int x = nullptr;` compile silently (dampf treats `nullptr` as
the integer constant 0, which assigns to an int fine). clang in `-std=c23` rejects
the same program with "cannot initialize a variable of type 'int' with an rvalue of
type 'nullptr_t'". Keeping the two sides aligned matters more now that the kit
encourages `nullptr` in game code.

**Decision.** `nullptr` carries a sentinel so `assignConvert` refuses it in any
non-pointer target. Concretely, the front end tracks every `Expr.Const(0, int32_t)`
that came out of the `nullptr` keyword, by identity, in
`AstBuilder.nullptrConsts`. Before `assignConvert` runs, it checks the set and
throws `'nullptr' can only be converted to a pointer or to 'bool', not to <T>` when
the target is anything else — an integer, an enum, a struct.

Pointer assignments (`T *p = nullptr;`) stay, and pointer comparisons (`p == nullptr`)
keep working through the existing `nullPointer` helper. The literal integer 0 is
unaffected and still converts to a null pointer in pointer contexts (C has that
decoration from the start).

This record amends ADR-6GGQFFVD's open item without changing anything else: `true`
and `false` remain plain integer constants, and the `bool`/`nullptr_t` type
distinction is still not modelled in dampf's type system.

**Alternatives.**

- *Carry `nullptr` as a distinct `Type.Nullptr`.* Cleanest in the type system, but
  requires touching every place that asks about an `Expr.Const`'s type (folding,
  code generators, the MIR emitter). The identity-set approach reaches the same
  behaviour with one Java field and one check.
- *Allow `nullptr` in `bool` targets (C23).* The C23 standard allows the
  conversion; it gives `false`. dampf's `bool` is `uint8_t` (ADR-6GGQFFVD), so
  allowing it would need an explicit case in the check. Game code that wants a
  boolean false writes `false`; `nullptr` has no meaning there.

**Consequences.**

- `int x = nullptr;` is an error. Game code that relied on it (none found in the
  kit) switches to `0`.
- A `?:` with one branch `nullptr` and the other an integer loses the sentinel on
  the combined expression (two different Expr.Const objects, one in the set, one
  not). The result is still `int32_t 0`, which converts to pointers. A pointer
  context stays correct; a non-pointer context after a `?:` escapes the check.
  This is noted but not fixed: `?:` promoting pointer and non-pointer is already a
  type error, so the gap does not change outcomes.
- The unit test `nullptrCannotBeAssignedToAnInteger` locks the rejection in; the
  existing `c23_nullptr.c` exec test continues to exercise pointer and comparison
  contexts.
