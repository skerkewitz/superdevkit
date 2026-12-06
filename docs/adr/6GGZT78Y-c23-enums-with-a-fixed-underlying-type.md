# ADR-6GGZT78Y: C23 enums with a fixed underlying type

**Context.** C23 lets an enum declaration name its underlying integer type:
`enum Flags : uint16_t { F_A = 1, F_B = 2 };`. The enumerators keep their int-constant
semantics, but every object of the enum has the declared type's storage. Without the
underlying type, dampf picks the narrowest signed or unsigned byte-sized width that holds
every enumerator (ADR-6FKZFDJ3) and gcc uses `int` (4 bytes), which is why a plain
`sizeof(enum E)` is rejected unless the two agree. The explicit-underlying-type form makes
dampf and clang-in-`-std=c23` agree on the size by construction.

Several game constructs want a fixed layout: hardware packets written to DMA registers, bit
masks that must stay one byte to fit in zero page, protocol-shaped structs that cross the
PC/SNES boundary during a replay comparison. The auto-sizing is fine when the enum is used
only inside the game, but anywhere the C type crosses a boundary the width has to be
guaranteed. Today those cases drop back to `uint8_t` plus `#define`s, losing the type.

**Decision.** `enum E : T { ... }` is accepted at the front end, with `T` any dampf integer
type (`int8_t` through `uint32_t`, or a `typedef` of one). The enum's storage is `T`, and
every enumerator must fit in `T` (an enumerator that does not is rejected with "the value
of 'X' does not fit in the enum's underlying type T"). The pre-C23 form
`enum E { ... }` keeps its auto-sizing (ADR-6FKZFDJ3 unchanged).

The size check in `sizeof` (`Type.pcSize`, `Type.pcAlign`) returns the declared size for an
enum with a fixed underlying type: gcc and clang in C23 return the same, so
`sizeof(enum E)` is no longer rejected for the fixed-underlying form.

The underlying-type rule follows the grammar's `enumTypeSpecifier`, which parses any
`specifierQualifierList`; the semantic check rejects anything that is not an unqualified
integer type (`void`, `char` as plain text, a pointer, another enum, a struct).

**Alternatives.**

- *Only auto-sizing (ADR-6FKZFDJ3) and nothing else.* Keeps the subset smaller but forces
  the game to use `uint8_t` and named constants wherever the layout must be fixed.
- *Accept the underlying type but make the enum carry it without the storage
  implication (clang's pre-C23 extension).* dampf already sizes enum objects, so the
  declared type must also pick the storage; otherwise the explicit type would do nothing
  and read-back from an existing enum wouldn't match clang anyway.
- *Allow anything for the underlying type (including `char` and `bool`).* Clang accepts
  this in C23, but it is rare in game code and the error messages are clearer if dampf
  restricts it.

**Consequences.**

- `sizeof(enum E)` works for an enum with a fixed underlying type; it stays rejected for
  the auto-sized form (where dampf and gcc disagree).
- The exec test `c23_enum_underlying.c` locks in the four width/signedness combinations
  (`uint8_t`, `int8_t`, `uint16_t`, `uint32_t`) and compares them against clang.
- No book pages change: this is a working-directory feature until the next release.
- A game that wants to pass an enum through DMA or compare its layout to the PC can now
  say so in the type: `enum Mode : uint8_t { ... }`.
