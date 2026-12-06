# ADR-6GHHW1GV: Anonymous struct members in dampf

**Context.** C11 added anonymous struct and union members: a nested `struct { ... };`
with no tag and no field name, whose members are accessed on the outer struct as if they
were declared directly in it.

```c
struct Record {
    uint8_t  tag;
    struct {
        uint16_t x;
        uint16_t y;
    };
    uint8_t  flags;
};

struct Record r;
r.x = 10;       /* reaches through the anonymous struct */
```

The dampf subset (ADR-6F0R64GD and `docs/subset.md`) listed anonymous struct members
among the rejected constructs, because the kit's first users never needed them. With
hardware packets ("header + payload" shapes) and read-write-split registers now in
game code, the pattern turns up as a way to group related fields without inventing a
nested name, and to keep layout-critical structs readable.

Anonymous unions are a separate feature; dampf still rejects unions (ADR-6F0R64GD,
`unions are not supported`), so an anonymous union would be caught by that rule.

**Decision.** `struct { ... };` with no tag and no member declarator is accepted inside
another struct. The anonymous struct's fields are flattened into the outer struct at the
offset the struct would have occupied: field names become direct members of the outer,
their offsets are the inner offset plus the outer's running offset, and their types are
unchanged. Duplicates across the flattened set (outer name equal to a flattened inner
name, or two flattened names equal) are a compile error with the same message as any
other duplicate field.

The rule applies recursively: an anonymous struct inside an anonymous struct flattens
all the way out. A **named** nested struct (`struct { ... } member;`) is not an anonymous
member; it has a field name and is accessed with `outer.member.x`, unchanged by this
record. A nested struct with a tag but no field name (`struct Tag { ... };` inside
another struct) is not an anonymous member either and stays rejected; the C11 form is
"no tag, no name".

Anonymous unions are rejected before this rule is reached, by the existing "unions are
not supported" error.

**Alternatives.**

- *Leave anonymous struct members rejected.* Keeps the subset minimal, but the game
  code that wants this pattern ends up with "`.inner.x`" everywhere or a flat but
  unnamed group of fields. The run of fields grows; comprehension does not.
- *Represent the anonymous struct as a real nested struct with a generated member
  name.* Would keep the AST shape closer to C's abstract spec, but every call site that
  reads a field would have to translate the access through the generated name; dampf's
  layout and code generator already treat each field independently by offset, so
  flattening at the front end costs nothing downstream and matches gcc's PC layout
  (the access `r.x` is at the same offset on both sides).
- *Also accept anonymous unions.* Rejected: this record does not relax the "no unions"
  rule of ADR-6F0R64GD.

**Consequences.**

- Game code may now group fields in an anonymous struct where that reads better. The
  compiled layout is bit-for-bit the same as the non-anonymous form (dampf does not
  pad, clang's C23 does not pad an anonymous struct beyond its tightest alignment, and
  the outer struct would already have been rejected at `sizeof` if the two layouts
  disagreed — anonymous members do not change that).
- The subset doc drops "anonymous struct members" from the rejected list.
- The exec test `c23_anon_struct.c` locks in the layout and the field-access semantics
  against clang.
