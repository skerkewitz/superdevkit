# ADR-6GEDNF5K: dampf's constexpr supports scalar integer objects only

**Context.** C23 adds `constexpr` as a storage-class specifier that turns a declared object
into a typed named compile-time constant: `constexpr uint8_t MAX_LIVES = 3;` replaces
`#define MAX_LIVES 3` with a type the compiler and the debugger see. In a game of the kit,
many `#define` numbers are candidates (BG mode flags, palette indexes, screen dimensions,
starting values); keeping them untyped macros hides mistakes until the preprocessor has
already pasted the wrong thing. C23 further allows `constexpr` on pointers, arrays, structs
and compound types; it does not allow `constexpr` on functions (the function-level feature
remains C++ only). A call to a function, inline or not, is still not a constant expression.

**Decision.** dampf accepts `constexpr` on an object declaration whose type is a scalar
integer (`uint8_t`, `int8_t`, `uint16_t`, `int16_t`, `uint32_t`, `int32_t`, an enum, a
`typedef` of one). The declaration must have an initializer that folds to a compile-time
constant (literals, enumerators, other `constexpr` names, and arithmetic, casts and `?:` on
them); `fold()` in the front end does the work. The name is then an integer constant
expression wherever one is needed: an array size, a `case` label, another `constexpr`
initializer, the initializer of a `static const` object. It is allowed at file scope and at
block scope; in both places it reserves one slot in ROM for the folded value, so taking its
address is well-defined.

Arrays, structs and pointers with `constexpr` are rejected ("constexpr is only supported for
scalar integer types"), because the fold is written for scalar integers and the storage
layout of a constant aggregate is already covered by `static const`. Mixing `constexpr` with
another storage-class specifier (`static constexpr`, which C23 allows) is rejected, so there
is one form of the keyword to recognise in review: plain `constexpr`.

The sanitized reference build runs with `-std=c23` instead of `-std=c99`, so clang sees the
same `constexpr` and checks dampf's result against its own.

**Alternatives.**

- *Do nothing, keep `#define`.* Macros stay untyped, keep their expansion-time surprises and
  stay invisible to the debugger. The two-day cost of the typed form is worth more than
  that.
- *Implement C23 `constexpr` in full (pointers, arrays, structs, compound literals).* Much
  more surface in the folder, little use in the game code the kit has today: constant
  tables already have a home (`static const`) and the fold's job would duplicate the
  initializer path of `staticInit`. Can be added later without changing the rule above.
- *Implement constexpr functions (not C23, dampf-only).* Would solve the other half of the
  macro-to-inline conversion: the four function-like macros (`SDEVKIT_RGB5`, `SDEVKIT_RGB8`,
  `SDEVKIT_OAM_ATTR`, steinschlag's `PAL`) that stay macros because they are used in
  file-scope static initializers. Needs an AST-level inliner for pure helper functions, or a
  small MIR interpreter: a separate feature, kept for a later decision.
- *Allow `static constexpr`.* C23 allows the combination at block scope to pin the storage.
  dampf locals already have static storage, so the combination adds nothing and would be a
  second syntactic form of the same thing. Rejected for now, easy to add if a game needs it.

**Consequences.**

- Typed named constants are the preferred replacement for `#define` numbers.
  `BODY_MIN_CX 22`, `MAX_LIVES 3`, `SCREEN_W 256` etc. should be written as `constexpr`
  declarations.
- An existing `#define` number stays legal; the subset does not force a rewrite. The
  function-like macros that resist conversion to `static inline` (initializer context) stay
  as macros until the constexpr-function path above is decided.
- `fold()` now substitutes any `constexpr` variable it meets as an `Expr.Var`, so expressions
  that reference one are foldable whenever the usual rules allow.
- The reference clang build runs with `-std=c23`. Exec-test programs may use any C23 feature
  as long as dampf accepts it too; adding a feature to this list is the point of a future
  record.
