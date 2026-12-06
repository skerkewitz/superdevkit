# ADR-6GKA36KM: _Generic picks a function to call without a function pointer

**Context.** C11 `_Generic` picks an expression at compile time by the controlling
operand's type. A common idiom is to put function names in the branches and call the
one that matches:

```c
#define ABS(x) _Generic((x),         \
    int16_t: abs_i16,                \
    int32_t: abs_i32)(x)
```

ADR-6F0R64GD rejects function pointers in dampf: taking the address of a function is
a compile error, and the AST has no "call through a value" node. The call-position
form of `_Generic` seems to need both — in clang's view, each branch is a
function-to-pointer conversion and the trailing `(x)` is a call through that pointer.

**Decision.** dampf detects `_Generic(x, ...)(args)` in the postfix handler and
resolves the selection at compile time to a single function identifier, then builds a
direct call. No function pointer is ever formed in the AST, and ADR-6F0R64GD's rule
against function pointers is unchanged.

The chosen branch's expression must be a plain identifier that resolves to a
function (`static int16_t abs_i16(int16_t);` and friends). Any other shape — a
value, a parenthesised expression, an identifier that is not a function — is
rejected with `_Generic branch in a call position must be a plain function name`.

Plain `_Generic(...)` without a trailing call stays what ADR-6F0R64GD would allow:
the chosen branch's expression becomes the result. Value branches (`int16_t: 1`)
work the usual way; a function-name branch there would still trip the "function
pointers" error, because dampf never converts a function identifier to a value.

**Alternatives.**

- *Full function-pointer support.* Reopens ADR-6F0R64GD's rejection of function
  pointers and all the consequences (calling conventions, codegen, timing). A much
  bigger piece than the C23 follow-up this record sits in; rejected.
- *Reject the call-position form entirely.* Keeps the subset smaller but drops a
  pattern game code wants for type-dispatched helpers. The compile-time resolution
  costs no runtime and matches clang's visible behaviour exactly.

**Consequences.**

- `#define ABS(x) _Generic((x), int16_t: abs_i16, int32_t: abs_i32)(x)` works
  wherever both sides compile today.
- Non-function branches in a call position (`_Generic(x, T: 42)(x)`) are a clear
  error.
- The exec test `c23_generic_dispatch.c` locks in the ABS pattern.
