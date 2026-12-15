<!-- GENERATED from doc-specs/guide/writing-fast-c.spec.md by /docs-gen. Do not edit; change the spec or its sources. -->
# Writing fast C

Write the clear form first. A speed rule costs readability, so apply one only in code that is
hot: a function that the [timing report](/glossary#timing-report) (`<rom>.timing.txt`, written
by `dampf build`) or `dampf profile` shows to be expensive, or one with a `DAMPF_BUDGET`
[hint](/glossary#hint). Elsewhere the rule buys nothing.

Every speed rule on this page is a measurement, and a test checks it on every build. The
numbers are what today's dampf does; when dampf changes, the numbers and sometimes the rules
change with it. This page is made from `lib/C_STYLE.md`, the style guide that ships with the
kit, which is the place for the complete rules. What dampf rejects and what it allows is a
different matter, covered in [Writing C for dampf](/guide/writing-c) and
[The C subset](/reference/c-subset).

All figures below are the worst case of a function in
[master cycles](/glossary#master-clock) (a frame has 357,368), from its entry to its return
with calls included, as the timing report gives it for the
[code generator from MIR](/glossary#code-generator-from-mir). They were measured on
2026-11-28.

## Slow

These forms cost more than the alternative that computes the same result. Each pair shows the
two functions of the rule's test file.

**`slow-index-list`: walk all slots with a counter and skip the free ones.** Where a loop
visits only the slots of an array that are in use, walk every slot and skip the free ones
(`if (!used(&a[j])) continue;`) rather than a list of the used slots' indexes
(`&a[list[k]]`), unless most slots are free. dampf steps a counter's offset into the array by
the size of an element, while an index loaded from a list is multiplied by that size on every
element. The test file has 12 `Ball` structs of 10 bytes, 2 of them free, and `used(b)` tests
`b->state == 2`; the [`DAMPF_RANGE`](/reference/hints) on `n` tells dampf that the list holds
at most 12 indexes, so the worst case of the loops over it is that of 12 slots. Testing every
pair of used balls takes 113,412 master cycles with the list and 99,116 with the counter. The
same was measured in [Blubber Blasen](/glossary#blubber-blasen). If you need a list, let it hold
byte offsets in a `uint8_t`, which cost what the counter costs (`same-list-of-offsets`, under
[No difference](#no-difference)).

The measurement is a worst case, with every slot in use, which is what the timing report and a
`DAMPF_BUDGET` see. Where most slots are free most of the time, a list does less work on
average and more at worst: in Blubber Blasen, the loop over pairs of bubbles with a list of the
floating ones took 10 % less a call in play, but its worst case was 30 % larger. Choose by what
counts for the function, its budget or its average.

```c [compiler/dampf/src/test/resources/style/slow-index-list.c]
void pairs_by_counter(void)
{
    uint8_t i, j;
    for (i = 0; i < BALLS; i++) {
        Ball *a = &balls[i];
        if (!used(a)) {
            continue;
        }
        for (j = (uint8_t)(i + 1); j < BALLS; j++) {
            Ball *b = &balls[j];
            if (!used(b)) {
                continue;
            }
            if ((uint16_t)(a->x - b->x + 0x1000u) < 0x2000u && (uint16_t)(a->y - b->y + 0x1000u) < 0x2000u) {
                near_pairs++;
            }
        }
    }
}

void pairs_by_list(void)
{
    uint8_t list[BALLS], n = 0, li, lj, i;
    for (i = 0; i < BALLS; i++) {
        if (used(&balls[i])) {
            list[n++] = i;
        }
    }
    DAMPF_RANGE(n, 0, BALLS);
    for (li = 0; li < n; li++) {
        Ball *a = &balls[list[li]];
        for (lj = (uint8_t)(li + 1); lj < n; lj++) {
            Ball *b = &balls[list[lj]];
            if ((uint16_t)(a->x - b->x + 0x1000u) < 0x2000u && (uint16_t)(a->y - b->y + 0x1000u) < 0x2000u) {
                near_pairs++;
            }
        }
    }
}
```

**`slow-word-offsets`: keep a list of byte offsets in `uint8_t`.** As `uint16_t`, dampf
reaches each element through a 24-bit pointer instead of indexing the array with the X
register. The test file has the 12 balls of `slow-index-list`, with structs of 11 bytes; the
pair loop over the used ones takes 127,542 master cycles with `uint16_t` offsets and 100,972
with `uint8_t` ones. An array whose offsets do not fit a byte is better walked with a counter.

```c [compiler/dampf/src/test/resources/style/slow-word-offsets.c]
void pairs_by_byte_offsets(void)
{
    uint8_t list[BALLS], n = 0, li, lj, i;
    for (i = 0; i < BALLS; i++) {
        if (used(&balls[i])) {
            list[n++] = (uint8_t)((const uint8_t *)&balls[i] - (const uint8_t *)balls);
        }
    }
    DAMPF_RANGE(n, 0, BALLS);
    for (li = 0; li < n; li++) {
        Ball *a = (Ball *)((uint8_t *)balls + list[li]);
        for (lj = (uint8_t)(li + 1); lj < n; lj++) {
            Ball *b = (Ball *)((uint8_t *)balls + list[lj]);
            if ((uint16_t)(a->x - b->x + 0x1000u) < 0x2000u && (uint16_t)(a->y - b->y + 0x1000u) < 0x2000u) {
                near_pairs++;
            }
        }
    }
}

void pairs_by_word_offsets(void)
{
    uint16_t list[BALLS];
    uint8_t n = 0, li, lj, i;
    for (i = 0; i < BALLS; i++) {
        if (used(&balls[i])) {
            list[n++] = (uint16_t)((const uint8_t *)&balls[i] - (const uint8_t *)balls);
        }
    }
    DAMPF_RANGE(n, 0, BALLS);
    for (li = 0; li < n; li++) {
        Ball *a = (Ball *)((uint8_t *)balls + list[li]);
        for (lj = (uint8_t)(li + 1); lj < n; lj++) {
            Ball *b = (Ball *)((uint8_t *)balls + list[lj]);
            if ((uint16_t)(a->x - b->x + 0x1000u) < 0x2000u && (uint16_t)(a->y - b->y + 0x1000u) < 0x2000u) {
                near_pairs++;
            }
        }
    }
}
```

**`slow-field-array-offset`: put an array field that a loop indexes by a variable first in its
struct.** dampf indexes such a field with the X register only at offset 0 in the struct; at any
other offset it builds a 24-bit pointer to the element for every access. Put two such arrays
into one, the first field. In the test file, `Two` holds `int16_t x[5]` and `int16_t y[5]`, so
`y` lies at offset 10; `One` holds `int16_t xy[10]`, x at `xy[k]` and y at `xy[S + k]` with
`S` 5. Summing `x[k]` and `y[k]` over 32 structs takes 23,532 master cycles with two arrays
and 15,806 with one. In Blubber Blasen's [CPU partner](/glossary#cpu-partner), one array
instead of two took 14 % off the function.

```c [compiler/dampf/src/test/resources/style/slow-field-array-offset.c]
void sum_two_fields(uint8_t k)
{
    uint16_t s = 0;
    for (uint8_t i = 0; i < N; i++) {
        s = (uint16_t)(s + (uint16_t)two[i].x[k] + (uint16_t)two[i].y[k]);
    }
    acc = s;
}

void sum_one_field(uint8_t k)
{
    uint16_t s = 0;
    for (uint8_t i = 0; i < N; i++) {
        s = (uint16_t)(s + (uint16_t)one[i].xy[k] + (uint16_t)one[i].xy[S + k]);
    }
    acc = s;
}
```

**`slow-pointer-global`: keep which row of a table is current as an offset, not as a global
pointer.** A function that reads through a global pointer copies its 4 bytes into its frame at
every call and reads with a 24-bit address; an offset indexes the table with the X register. In
the test file, `frames` is a `const` table of 4 rows of 64 bytes, and `select_row` sets both
`frame_row`, a pointer to the current row, and `frame_off`, the same row as its offset into
`frames`. Reading through the pointer takes 438 master cycles, through the offset 388.

```c [compiler/dampf/src/test/resources/style/slow-pointer-global.c]
void show_by_pointer(uint8_t slot, uint8_t tile)
{
    shown[slot & 15] = frame_row[tile & (ROW - 1)];
}

void show_by_offset(uint8_t slot, uint8_t tile)
{
    shown[slot & 15] = (&frames[0][0])[frame_off + (tile & (ROW - 1))];
}
```

**`slow-multiply-variable`: multiply by a constant where the factor is one.** A product of two
variables calls a routine of the [runtime](/glossary#runtime); a product with a constant
becomes shifts and adds. `va * vb` takes 894 master cycles, `va * 40` takes 204.

```c [compiler/dampf/src/test/resources/style/slow-multiply-variable.c]
uint16_t multiply_variables(void)
{
    return (uint16_t)(va * vb);
}

uint16_t multiply_constant(void)
{
    return (uint16_t)(va * 40);
}
```

**`slow-divide-variable`: divide by a constant power of two where you can.** A division by a
variable calls the runtime too, while an unsigned division by a power of two is a shift.
`va / vb` takes 5,442 master cycles, `va / 8` takes 112.

```c [compiler/dampf/src/test/resources/style/slow-divide-variable.c]
uint16_t divide_variables(void)
{
    return (uint16_t)(va / vb);
}

uint16_t divide_constant(void)
{
    return (uint16_t)(va / 8);
}
```

**`slow-signed-divide`: divide a value that cannot be negative as unsigned.** C rounds a
signed division towards zero, so `v / 8` on an `int16_t` computes a correction for negative
values, unless dampf knows that `v` is not negative from a comparison before it or a
`DAMPF_RANGE`. Where it does not know, the cast to `uint16_t` removes the correction. The signed
form takes 624 master cycles, the unsigned one 112.

```c [compiler/dampf/src/test/resources/style/slow-signed-divide.c]
int16_t divide_signed(void)
{
    int16_t v = sv;
    return (int16_t)(v / 8);
}

int16_t divide_unsigned(void)
{
    int16_t v = sv;
    return (int16_t)((uint16_t)v / 8);
}
```

**`slow-hand-shifts`: write a multiplication by a constant as a multiplication.** dampf finds
the shifts itself, and better than by hand: `(va << 5) + (va << 3)` takes 264 master cycles,
`va * 40` takes 204.

```c [compiler/dampf/src/test/resources/style/slow-hand-shifts.c]
uint16_t times_40(void)
{
    return (uint16_t)(va * 40);
}

uint16_t times_40_by_shifts(void)
{
    return (uint16_t)((va << 5) + (va << 3));
}
```

**`slow-32-bit`: keep 32-bit arithmetic out of hot code.** An addition of two `uint32_t` goes
through memory and costs more than twice a 16-bit one: 594 master cycles against 212. Bit
operations are the exception (`same-32-bit-bits`, under [No difference](#no-difference)).

```c [compiler/dampf/src/test/resources/style/slow-32-bit.c]
void add_32(void)
{
    sum32 += step32;
}

void add_16(void)
{
    sum16 = (uint16_t)(sum16 + step16);
}
```

**`slow-compare-sum`: compare with `(int16_t)(y + 32)` where the sum fits.** C adds an
`int16_t` and a constant in `int`, which has 32 bits, and the sum may not fit 16 bits. dampf
then tests whether it fits before a 16-bit comparison. Where it does fit, a cast to `int16_t`
says so and saves that test: 588 master cycles without the casts, 480 with them. A known
range of `y` saves it too. Two `uint8_t` added stay 16-bit, because dampf sees that they
cannot overflow.

```c [compiler/dampf/src/test/resources/style/slow-compare-sum.c]
void compare_sum(void)
{
    if (ship_y > enemy_y + 32) {
        steer = 4;
    } else if (ship_y < enemy_y - 32) {
        steer = -4;
    }
}

void compare_sum_narrowed(void)
{
    if (ship_y > (int16_t)(enemy_y + 32)) {
        steer = 4;
    } else if (ship_y < (int16_t)(enemy_y - 32)) {
        steer = -4;
    }
}
```

## Fast

These forms are cheaper than the one you would write first. Use them in hot code.

**`fast-multiply-bytes`: multiply two values that fit a byte as bytes.** A product of two
`uint8_t` (`ua`, `ub`) goes straight to the SNES's 8 x 8 multiplier, without a call, and takes
398 master cycles. Two `uint16_t` (`va`, `vb`) call the runtime and take 894, unless dampf can
prove that both are below 256.

```c [compiler/dampf/src/test/resources/style/fast-multiply-bytes.c]
uint16_t multiply_bytes(void)
{
    return (uint16_t)(ua * ub);
}

uint16_t multiply_words(void)
{
    return (uint16_t)(va * vb);
}
```

**`fast-array-per-field`: one array per field.** In hot code, separate arrays such as `px[i]`
and `py[i]` are a little cheaper than an array of structs (`objs[i].x`), because the element
is reached without the struct's size in the index. Moving 32 objects takes 8,684 master cycles
with two arrays and 9,644 with an array of structs. The gain is small: keep the struct
elsewhere.

```c [compiler/dampf/src/test/resources/style/fast-array-per-field.c]
void move_array_of_structs(void)
{
    uint16_t i;
    for (i = 0; i < 32; i++) {
        objs[i].x = (int16_t)(objs[i].x + 2);
        objs[i].y = (int16_t)(objs[i].y - 1);
    }
}

void move_array_per_field(void)
{
    uint16_t i;
    for (i = 0; i < 32; i++) {
        px[i] = (int16_t)(px[i] + 2);
        py[i] = (int16_t)(py[i] - 1);
    }
}
```

**`fast-switch-table`: dispatch on many values with a `switch`, not an `if`/`else if`
chain.** Where the cases lie close together, dampf makes the switch a jump table, one indirect
jump through a table of the cases' addresses, so every case costs the same. A chain tests one
value after the other, and the last case and the values that match none pay for all the tests
before them. Over 12 cases the switch takes 212 master cycles at worst, the chain 554. dampf
makes the table from 6 cases that start at 0, from 4 where the value cannot leave the cases'
range (`k & 7`), and from 7 where the cases start far from 0 or are negative. With fewer cases,
with cases far apart, and in a loop whose counter dampf keeps in the X register, it compares
the cases one after the other in the order written, so put the common case first. A first
`case 0` is tested before the table too, so the empty slots of an array of objects stay cheap.

```c [compiler/dampf/src/test/resources/style/fast-switch-table.c]
void dispatch_switch(uint8_t k)
{
    switch (k) {
    case 0: r = 3; break;
    case 1: r = 5; break;
    case 2: r = 7; break;
    case 3: r = 11; break;
    case 4: r = 13; break;
    case 5: r = 17; break;
    case 6: r = 19; break;
    case 7: r = 23; break;
    case 8: r = 29; break;
    case 9: r = 31; break;
    case 10: r = 37; break;
    case 11: r = 41; break;
    default: r = 1; break;
    }
}

void dispatch_if_chain(uint8_t k)
{
    if (k == 0) {
        r = 3;
    } else if (k == 1) {
        r = 5;
    } else if (k == 2) {
        r = 7;
    } else if (k == 3) {
        r = 11;
    } else if (k == 4) {
        r = 13;
    } else if (k == 5) {
        r = 17;
    } else if (k == 6) {
        r = 19;
    } else if (k == 7) {
        r = 23;
    } else if (k == 8) {
        r = 29;
    } else if (k == 9) {
        r = 31;
    } else if (k == 10) {
        r = 37;
    } else if (k == 11) {
        r = 41;
    } else {
        r = 1;
    }
}
```

**`fast-const-table`: choose among constants by a small value with a `const` table.** Tests
that return constants one after the other cost a comparison each; a table is one indexed load
from ROM (`cls = classes[pal]`). In the test file, the two measured functions,
`classify_by_chain` and `classify_by_table`, pass `(attr >> 1) & 7` as `pal` to the two
functions below and store the result; with the tests they take 694 master cycles, with the
tables 304. The block below is cut from the file to those two functions and the tables.

```c [compiler/dampf/src/test/resources/style/fast-const-table.c]
static uint8_t class_by_chain(uint8_t kind, uint8_t pal)
{
    if (kind == 0) {
        if (pal == 3) {
            return 1;
        }
        if (pal == 7) {
            return 5;
        }
        if (pal == 4 || pal == 6) {
            return 6;
        }
        return 0;
    }
    if (kind == 4) {
        if (pal == 1) {
            return 3;
        }
        if (pal == 4 || pal == 7) {
            return 6;
        }
        return 2;
    }
    return kind;
}

static const uint8_t first_class[8] = { 0, 0, 0, 1, 6, 0, 6, 5 };
static const uint8_t second_class[8] = { 2, 3, 2, 2, 6, 2, 2, 6 };

static uint8_t class_by_table(uint8_t kind, uint8_t pal)
{
    if (kind == 0) {
        return first_class[pal];
    }
    if (kind == 4) {
        return second_class[pal];
    }
    return kind;
}
```

**`fast-pointer-walk-bound`: walk the first `n` elements of a global array with a pointer up to
`&items[n]` where the worst case matters.** The timing report bounds such a walk by the
array's length, because a pointer stays within its array, but a counter `i < n` only by its
type: 255 rounds for a `uint8_t`. In the test file, `items` has 32 elements and `item_count`
says how many are in use. The worst case of the counted loop is 86,618 master cycles, that of
the pointer walk 11,214. With a constant bound both forms cost the same (`same-pointer-walk`,
under [No difference](#no-difference)).

```c [compiler/dampf/src/test/resources/style/fast-pointer-walk-bound.c]
void nearest_by_index(int16_t px)
{
    int16_t best = 0x7FFF;
    for (uint8_t i = 0; i < item_count; i++) {
        int16_t d = (int16_t)(items[i].x - px);
        if (d < best) {
            best = d;
        }
    }
    nearest = best;
}

void nearest_by_pointer(int16_t px)
{
    int16_t best = 0x7FFF;
    const Item *end = &items[item_count];
    for (const Item *p = items; p != end; p++) {
        int16_t d = (int16_t)(p->x - px);
        if (d < best) {
            best = d;
        }
    }
    nearest = best;
}
```

A multiplication or an unsigned division by a constant is cheap as well, as
`slow-multiply-variable` and `slow-divide-variable` show: write it as such, in the clear form.

## No difference

Write whichever reads better; these pairs cost the same, within 5 %:

- **`same-declaration-place`**: a local declared at the top of the function or where it is
  first used, 32,564 and 32,564 master cycles.
- **`same-increment-form`**: `i++` or `++i`, 32,564 and 32,564 master cycles.
- **`same-index-form`**: `a[i]` or `*(a + i)`, 32,564 and 32,564 master cycles.
- **`same-loop-form`**: a `for` loop or the same loop as `while`, 32,564 and 32,564 master
  cycles.
- **`same-pointer-walk`**: an array walked with a pointer beside the loop's counter
  (`o->x`, `o++`) or indexed (`a[i].x`), 9,644 and 9,644 master cycles. The pointer's offset
  and the counter become one variable in the X register.
- **`same-list-of-offsets`**: a list of the used slots that holds their byte offsets
  (`(Ball *)((uint8_t *)balls + list[k])`) or a counter over all slots, 100,972 and 99,740
  master cycles, as long as the offsets fit a `uint8_t` (`slow-word-offsets`). Take an offset
  from a pointer difference, `(uint8_t)((const uint8_t *)&balls[i] - (const uint8_t *)balls)`,
  which is right on the SNES and on the PC. dampf rejects `i * sizeof(Ball)` for a struct whose
  size differs between them: the PC pads it, dampf does not.
- **`same-named-temporary`**: a named temporary or the expression written inline, 304 and 304
  master cycles. A value used once stays in the accumulator either way.
- **`same-enum-object`**: a state kept in a variable of an enum type or in a `uint8_t` with the
  enumerators as constants, 17,348 and 17,348 master cycles. An enum whose enumerators fit a
  byte takes one.
- **`same-32-bit-bits`**: a value only combined bit by bit (a hash, a mask tested with `!= 0` or
  `==`) as one `uint32_t` or as two `uint16_t` halves, 246 and 246 master cycles. dampf splits
  it into the halves itself.

## How the rules are checked

Each rule is one file in the repository's `compiler/dampf/src/test/resources/style/`, named
after the rule. The file holds a pair of functions that compute the same thing in two ways, and
a `test_main` that calls both. Its first comment names the rule and states the claim, the
relation of the two functions' worst cases, as `slower`, `faster` or `same`:

```c [compiler/dampf/src/test/resources/style/slow-hand-shifts.c]
/* rule: slow-hand-shifts
 * claim: times_40_by_shifts slower times_40
 * Writing a multiplication by a constant as shifts by hand costs more than writing * 40: dampf
 * makes the shifts itself. */
```

`StyleGuideTest` builds every file with dampf and checks four things. The claim must hold on
the worst cases of the timing report, where `same` means within 5 %. The program must give the
same results on the PC as in dampf's emulator of the SNES, so a fast form that changes what
the code computes cannot get in. The cycles measured in the emulator must lie
within the bounds of the timing report. And the guide must name every rule and contain exactly
the table of measurements the test computes.

When a change to dampf makes a claim false, for example because an optimization makes the slow
form as fast as the other, the build fails and names the rule. The rule then changes or goes in
the same commit as the change that broke it. When only the numbers move, the test fails too,
until the table is written again with

```sh
STYLE_GUIDE=update ./gradlew test --tests dampf.exec.StyleGuideTest
```

which also puts the new date in it.

To add a rule, write its file in `compiler/dampf/src/test/resources/style/` with the `rule:` and
`claim:` lines and a `test_main` that calls both functions, add the rule to its part of
`lib/C_STYLE.md` as an entry that starts with its name in bold, `` **`slow-hand-shifts`** ``,
and run the command above to add its row to the table.
