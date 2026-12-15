# Writing C for dampf

How to write the C of a superdevkit game: what dampf rejects, what it allows that is easy to
avoid without need, what is slow on the 65816 with dampf today, what is fast, and what makes no
difference. Written for whoever writes the code, an AI first: follow it as written.

**Two kinds of rule.** The rules in parts 1 and 2 are the language: they hold until the subset
changes ([docs/subset.md](../docs/subset.md)). The rules in parts 3 to 5 are measurements of
today's dampf. Each is a test (`StyleGuideTest`, the pairs in `compiler/dampf/src/test/resources/style/`, one
file per rule); the table at the end is written by it. When dampf changes and a claim no longer
holds, the build fails and the rule changes or goes in the same commit.

**Write the clear form.** Apply a speed rule (part 3) only in code that is hot: a function the
timing report (`<rom>.timing.txt`, written by `dampf build`) or `dampf profile` shows to be
expensive, or one with a `DAMPF_BUDGET`. Elsewhere it costs readability for nothing.

## 1. Rejected

`dampf check` rejects these, with the message shown. Use what follows the colon.

| Construct | Message |
| --- | --- |
| `int`, `short`, `unsigned` | `'int' is not allowed: use int32_t (plain C integer types differ between the PC and the SNES)` (and `int16_t`, `uint32_t`) |
| `long` | `'long' is not supported: use int32_t or uint32_t (long is 64 bit on the PC)` |
| `float`, `double` | `'float' is not supported: dampf has no floating point` |
| recursion | `recursion is not supported: f → f` |
| `malloc`, any heap | no `<stdlib.h>`; a declared `malloc` gives `function 'malloc' is called but never defined` |
| function pointers | `not supported yet: this kind of declarator (function pointers, bit fields)` |
| `goto` | `not supported yet: 'goto'` |
| unions, bit fields | `unions are not supported`, `bit fields are not supported` |
| a struct as parameter or result | `structs passed by value are not supported: pass a pointer`, `structs returned by value are not supported` |
| K&R parameter declarations | `not supported yet: old-style (K&R) parameter declarations` |
| variable-length arrays | `an array size must be a positive integer constant` |
| compound literals, designated initializers | `not supported yet: compound literals`, `not supported yet: designated initializers` |
| another value in an enum object (`mode = 1`, `mode++`, `(Mode)u`) | `an object of type Mode takes only its enumerators and values of Mode, not the constant 1 (...)`: store an enumerator, or keep the value in a `uint8_t` |
| arithmetic, `<`, `>`, shifts, an index on a plain `char` | `plain char is text, and whether it is signed differs between PCs, so a char may only be copied and compared with == or != against a char or a constant from 0 to 127: use uint8_t or int8_t for a number, or cast the char: (uint8_t)c` (write `(uint8_t)c - '0'`; `c == 'a'`, `while (*s)` and `switch (c)` are fine) |
| a `volatile` variable | `not supported yet: volatile variables (only pointers to volatile memory)` |
| inline assembly | `not supported yet: this statement` |

The library is `<stdint.h>`, `<string.h>` (`memset`, `memcpy`) and `<dampf.h>`; a game reaches
the console only through `sdevkit/snes.h` and `sdevkit/loop.h`.

## 2. Allowed, and easy to miss

All of these pass `dampf check` and cost nothing extra: declarations anywhere, also in the `for`
(`for (uint8_t i = 0; ...)`); struct assignment (`b = a;`, the way to copy a struct); `static`
locals; `const` tables, also multi-dimensional (they stay in ROM); `switch`; `?:`; enums, as
constants and as the type of an object that holds only their enumerators (1 byte for most,
[docs/memory-map.md](../docs/memory-map.md#enum-objects)); `memset` and `memcpy`; the hints `DAMPF_RANGE`, `DAMPF_BUDGET` and `DAMPF_ASM` (part 6);
pointers to arrays (`const uint8_t (*rows)[16]`); C23 `constexpr` on a scalar integer
declaration for a typed named constant (`constexpr uint8_t MAX_LIVES = 3;`), used wherever an
integer constant expression is (array size, `case`, another `constexpr` initializer, a static
initializer): replaces a `#define` with a type the compiler and debugger see.

One rule of C that the checks find the hard way: **the order in which a call's arguments are
evaluated is open**, and dampf need not choose gcc's. Two calls with side effects in one call's
arguments (`spawn(random16() & 31, random16() & 15)`) may run in another order on the SNES than
on the PC, and the game the checks compare (ADR-6F60Z67N) is no longer the same. Give each such
call its own statement.

## 2a. C23: the preferred forms

dampf accepts a growing set of C23 features and the kit prefers them where they say what the
code means more directly than the pre-C23 spelling. Use them in new code; replace the older
form when you touch the surrounding lines.

- **`bool`, `true`, `false`** (no `<stdbool.h>`, ADR-6GGQFFVD) for a value that is only "yes"
  or "no": `bool is_open;` and `return c > 0;` instead of `uint8_t is_open;` with the 0/1
  convention. Use `uint8_t` only when the slot also carries a count or a small code.
- **`nullptr`** (ADR-6GGQFFVD) for a null pointer: `p = nullptr;` and `p == nullptr` instead
  of `0`, `(T *)0` or a project-local `NULL`.
- **`static_assert(cond, "msg")`** (C11, C23 spelling) for every layout or size assumption:
  `static_assert(sizeof(uint8_t) == 1, "byte is one byte");`,
  `static_assert(N <= UINT8_MAX, "fits in a byte");`. Catches a drifting invariant at build.
- **`[[nodiscard]]`** on a function definition whose caller must use the result: a parser
  returning a parsed value, a validator returning "ok", a fallible helper returning the thing
  or null. Discarding is an error.
- **`[[fallthrough]];`** at the end of a case that intentionally runs into the next. Without
  it, implicit fallthrough from a non-empty case is a compile error; back-to-back `case`
  labels still fall through silently.
- **`[[maybe_unused]]`** on a parameter the body ignores (interrupt handlers, `event` args of
  a callback shape). Without it, an unused local or parameter is a compile error.
- **`unreachable()`** (`<dampf.h>`; ADR-6GHKSC00's sibling record ADR, for the builtin) after
  an exhaustive switch or an if-else that returns from every branch: it is a hint to the
  range analysis and to a reader.
- **`enum E : uint8_t { ... }`** (ADR-6GGZT78Y) when the storage width matters (a hardware
  packet, a struct field crossing a replay comparison). Otherwise the pre-C23 form keeps its
  auto-sizing; the two never both apply.
- **`typeof(expr)`** when a local has to mirror the type of another declaration; usually in
  a macro body. `typeof_unqual` strips `volatile` from a pointer target.
- **`_Generic((x), T1: e1, T2: e2, ...)`** where a macro has to dispatch by the operand's
  type. Rare in game code; frequent in a typed helpers library.
- **anonymous struct members** (`struct { ... };` inside another struct, ADR-6GHHW1GV) when
  grouping related fields reads better than inventing a sub-member's name.
- **`#embed "file"`** (ADR-6GHKSC00) for binary data that lives in ROM: the preprocessor
  inlines the file as a comma-separated list of integer constants. Replaces the generate-a-
  .h-then-check-it-in pattern for palettes, tiles, maps, music and fonts.
- **`f()`** instead of `f(void)` for a function that takes no arguments (C23 made the two
  mean the same thing). Readability only; both compile.
- **digit separators**: `1'000'000`, `0xFF'FF`, `0b1010'1010` for large constants where a
  group of 3 or 4 digits improves readability. Pure cosmetics; both parse to the same value.
- **binary literals** `0b...` for bit patterns the hardware manuals write in binary
  (register fields, mask bits). Mixed freely with hex.

The two forms you no longer write at all: `_Bool` is now `bool`, and `_Static_assert` is now
`static_assert`. Both are still accepted; dampf keeps them so legacy headers compile.

## 3. Slow

- **`slow-index-list`** Walk all slots with a counter and skip the free ones
  (`if (!used(&a[j])) continue;`) rather than a list of the used slots' indexes
  (`&a[list[k]]`), unless most slots are free: dampf steps a counter's element offset by the
  element's size, where an index loaded from a list is multiplied by the size on every element.
  Measured in Blubber Blasen's pair loop too, where the list cost three times as much a line. If
  you need a list, let it hold byte offsets (`same-list-of-offsets`). The measurement is a worst
  case, every slot in use, which is what the timing report and a `DAMPF_BUDGET` see. Where most
  slots are free most of the time, a list does less work on average and more at worst:
  Blubber Blasen's bubble pair loop with a list of the floating bubbles took 10 % less a call in
  play, a 30 % larger worst case and 23 % more where many bubbles touch. Choose by what counts
  for the function, its budget or its average.
- **`slow-word-offsets`** Keep a list of byte offsets (`same-list-of-offsets`) in `uint8_t`: as
  `uint16_t` dampf reaches each element through a 24-bit pointer instead of indexing the array
  with X. An array whose offsets do not fit a byte is better walked with a counter.
- **`slow-field-array-offset`** Put an array field that a loop indexes by a variable first in
  its struct, and two of them into one (`int16_t xy[10]`, x at `xy[k]`, y at `xy[5 + k]`), not
  `x[5]` and `y[5]`: dampf indexes such a field with X only at offset 0 in the struct, and
  builds a 24-bit pointer to the element for every access at any other offset. Measured in Blubber
  Blasen's CPU partner too, where one array instead of two took 14 % off the function.
- **`slow-pointer-global`** Keep which row of one table is current as an offset into the table
  (`frame_off`, read `(&frames[0][0])[frame_off + i]`), not as a global pointer (`frame_row[i]`):
  a function that reads through a global pointer copies its 4 bytes into its frame at every
  call and reads with a 24-bit address.
- **`slow-multiply-variable`** Multiply by a constant where the factor is one: `va * vb` calls
  the runtime, `va * 40` is shifts and adds.
- **`slow-divide-variable`** Divide by a constant power of two where you can: `va / vb` calls the
  runtime, `va / 8` of an unsigned value is a shift.
- **`slow-signed-divide`** Divide a value that cannot be negative as unsigned:
  `(uint16_t)v / 8`, not `v / 8` on an `int16_t`. The signed form computes a rounding correction
  for negative values, unless dampf knows that `v` is not negative (a comparison before it, or a
  `DAMPF_RANGE`).
- **`slow-hand-shifts`** Write a multiplication by a constant as a multiplication: `va * 40`, not
  `(va << 5) + (va << 3)`. dampf finds the shifts itself, and better.
- **`slow-32-bit`** Keep 32-bit arithmetic out of hot code: an addition of two `uint32_t` goes
  through memory, more than twice the cost of a 16-bit one. Bit operations are the exception
  (`same-32-bit-bits`).
- **`slow-compare-sum`** Compare with `(int16_t)(y + 32)`, not `y + 32`, where the sum fits: C adds
  an `int16_t` and a constant in `int`, which has 32 bits and may not fit 16. dampf then tests
  whether the sum fits before a 16-bit comparison. The cast says it does and saves that test; so
  does a known range of `y`. (Two `uint8_t` added stay 16-bit: dampf sees that
  they cannot overflow.)

## 4. Fast

- **`fast-multiply-bytes`** Multiply two values that fit a byte as bytes: `(uint16_t)(ua * ub)` on
  two `uint8_t` goes straight to the SNES's 8 x 8 multiplier, without a call. Two `uint16_t` call
  the runtime, unless dampf can prove that both are below 256.
- **`fast-array-per-field`** In hot code, one array per field (`px[i]`, `py[i]`) is a little
  cheaper than an array of structs (`objs[i].x`). The gain is small: keep the struct elsewhere.
- **`fast-switch-table`** Dispatch on many values with a `switch`, not an `if`/`else if` chain:
  where the cases lie close together, dampf makes the switch a jump table, and every case costs the
  same (the worst of 12 cases 212 master cycles, the chain 554). That takes 6 cases from 0, 4 where the
  value cannot leave the cases' range (`k & 7`), 7 where they start far from 0 or are negative
  (ADR-6FM7MWGX). Fewer cases, cases far apart and a switch in a loop whose counter dampf keeps in
  X are compared one after the other in the order written: put the common case first. A first
  `case 0` is tested before the table too, so the empty slots of an object array stay cheap.
- **`fast-const-table`** Choose among constants by a small value with a `const` table
  (`cls = classes[pal]`), not with tests that return constants one after the other: the table is
  one indexed load from ROM.
- **`fast-pointer-walk-bound`** Walk the first `n` elements of a global array with a pointer up to
  `&items[n]` where the worst case matters: the timing report bounds the walk by the array's
  length, a counter `i < n` only by its type (255 rounds for a `uint8_t`). With a constant bound
  both are the same (`same-pointer-walk`).
- A multiplication or an unsigned division by a constant is cheap (`slow-multiply-variable`,
  `slow-divide-variable`): write it as such, in the clear form.

## 5. No difference

Write whichever reads better; these cost the same:

- **`same-declaration-place`** a local declared at the top or where it is first used;
- **`same-increment-form`** `i++` or `++i`;
- **`same-index-form`** `a[i]` or `*(a + i)`;
- **`same-loop-form`** `for` or the same loop as `while`;
- **`same-pointer-walk`** an array walked with a pointer beside the loop's counter (`o->x; o++`)
  or indexed (`a[i].x`);
- **`same-list-of-offsets`** a counter over all slots, or a list of the used slots that holds their
  byte offsets (`(Ball *)((uint8_t *)balls + list[k])`), as long as the offsets fit a `uint8_t`
  (`slow-word-offsets`). Take an offset from a pointer difference,
  `(uint8_t)((const uint8_t *)&balls[i] - (const uint8_t *)balls)`, which is right on the SNES
  and on the PC; `i * sizeof(Ball)` is rejected for a struct whose size differs between them
  (the PC pads it, dampf does not);
- **`same-named-temporary`** a named temporary or the expression written inline: a value used
  once stays in the accumulator either way;
- **`same-enum-object`** a state kept in an enum object or in a `uint8_t` with the enumerators as
  constants: an enum whose enumerators fit a byte takes one;
- **`same-32-bit-bits`** a value only combined bit by bit (a hash, a mask tested with `!= 0` or
  `==`) as one `uint32_t` or as two `uint16_t` halves: dampf splits it into the halves itself.

## 6. The hints

`<dampf.h>` has three (the book's page "Hints" and [docs/hints.md](../docs/hints.md) have the details):

- **`DAMPF_BUDGET(n)`** in front of every function called each frame whose time matters, at
  least `game_tick` and `game_vblank` with their callees: a worst case above `n` master cycles
  (a frame has 357,368) is a build error, above 90 % a warning, so a slower change is found when it is made.
- **`DAMPF_RANGE(v, lo, hi)`** only where a measurement shows it changes the code. Today that is
  a loop the timing report calls unbounded (a hint on its counter gives it a bound) and a value
  whose range saves work: a signed division, a comparison with a sum, a multiplication of two
  `uint16_t` below 256. An index into an array needs none since 2026-11-20 (an access outside the array is undefined in C, and
  dampf relies on that, ADR-6F8NBESR). A hint states a fact: a wrong one makes wrong code on the SNES and stops the
  program on the PC.
- **`DAMPF_ASM("file.s")`** after a function's parameter list, for a hot leaf function written by
  hand in assembly, where a measurement shows dampf's code is far from it. Keep the C body: the PC
  compiles it, and every build runs the assembly against it. dampf's code is often as good: Er-Tüp's
  `random16` takes 68 cycles by hand and by dampf, and dampf inlines it, which a hand-written
  function prevents ([reference/README.md](../reference/README.md)).

## Measurements

The worst case of each function in master cycles, from the timing report; "is" is the claim the
test checks ("same": within 5 %).

<!-- measurements: written by StyleGuideTest -->
Measured 2026-11-28 (worst case of the timing report, code generator from MIR).

| Rule | This | master cycles | is | than this | master cycles |
| --- | --- | ---: | --- | --- | ---: |
| `fast-array-per-field` | `move_array_per_field` | 8,684 | faster | `move_array_of_structs` | 9,644 |
| `fast-const-table` | `classify_by_table` | 304 | faster | `classify_by_chain` | 694 |
| `fast-multiply-bytes` | `multiply_bytes` | 398 | faster | `multiply_words` | 894 |
| `fast-pointer-walk-bound` | `nearest_by_pointer` | 11,214 | faster | `nearest_by_index` | 86,618 |
| `fast-switch-table` | `dispatch_switch` | 212 | faster | `dispatch_if_chain` | 554 |
| `same-32-bit-bits` | `xor_32` | 246 | same | `xor_16_halves` | 246 |
| `same-declaration-place` | `declared_at_top` | 32,564 | same | `declared_where_used` | 32,564 |
| `same-enum-object` | `step_enum` | 17,348 | same | `step_uint8` | 17,348 |
| `same-increment-form` | `count_postfix` | 32,564 | same | `count_prefix` | 32,564 |
| `same-index-form` | `read_indexed` | 32,564 | same | `read_pointer_arithmetic` | 32,564 |
| `same-list-of-offsets` | `pairs_by_offsets` | 100,972 | same | `pairs_by_counter` | 99,740 |
| `same-loop-form` | `loop_for` | 32,564 | same | `loop_while` | 32,564 |
| `same-named-temporary` | `with_temporary` | 304 | same | `inline_expression` | 304 |
| `same-pointer-walk` | `move_by_pointer` | 9,644 | same | `move_by_index` | 9,644 |
| `slow-32-bit` | `add_32` | 594 | slower | `add_16` | 212 |
| `slow-compare-sum` | `compare_sum` | 588 | slower | `compare_sum_narrowed` | 480 |
| `slow-divide-variable` | `divide_variables` | 5,442 | slower | `divide_constant` | 112 |
| `slow-field-array-offset` | `sum_two_fields` | 23,532 | slower | `sum_one_field` | 15,806 |
| `slow-hand-shifts` | `times_40_by_shifts` | 264 | slower | `times_40` | 204 |
| `slow-index-list` | `pairs_by_list` | 113,412 | slower | `pairs_by_counter` | 99,116 |
| `slow-multiply-variable` | `multiply_variables` | 894 | slower | `multiply_constant` | 204 |
| `slow-pointer-global` | `show_by_pointer` | 438 | slower | `show_by_offset` | 388 |
| `slow-signed-divide` | `divide_signed` | 624 | slower | `divide_unsigned` | 112 |
| `slow-word-offsets` | `pairs_by_word_offsets` | 127,542 | slower | `pairs_by_byte_offsets` | 100,972 |
<!-- end of measurements -->
