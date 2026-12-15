/*
 * Structs copied out of constant data, which lies in ROM (a bank from $80), not in bank $7E with
 * the variables: sizes 7, 8 and 9 (dampf's copies change their form at 8 bytes) and 300, from a
 * single object, from an array at an index known at compile time and at one that is not, through
 * a pointer parameter, a struct in a struct in both directions, an array in a struct, and
 * automatic arrays and structs with an initialiser, whose values dampf keeps in ROM and copies.
 * The same copies from variable to variable are next to them, and one whose source is either.
 * Every variable a copy writes has a neighbour after it that must stay as it was.
 */
#include <stdint.h>

struct b7 { uint8_t v[7]; };
struct b8 { uint8_t v[8]; };
struct b9 { uint8_t v[9]; };
struct row { uint16_t v[4]; };
struct big { uint16_t v[150]; };
struct inner { uint16_t a; uint16_t b; uint16_t c[3]; };
struct outer { uint16_t before; struct inner in; uint16_t after; };

static const struct b7 rom7[3] = {{{1, 2, 3, 4, 5, 6, 7}}, {{11, 12, 13, 14, 15, 16, 17}}, {{21, 22, 23, 24, 25, 26, 27}}};
static const struct b8 rom8[3] = {{{1, 2, 3, 4, 5, 6, 7, 8}}, {{11, 12, 13, 14, 15, 16, 17, 18}},
                                  {{21, 22, 23, 24, 25, 26, 27, 28}}};
static const struct b9 rom9[3] = {{{1, 2, 3, 4, 5, 6, 7, 8, 9}}, {{11, 12, 13, 14, 15, 16, 17, 18, 19}},
                                  {{21, 22, 23, 24, 25, 26, 27, 28, 29}}};
static const struct row rows[2] = {{{1, 2, 3, 4}}, {{5, 6, 7, 8}}};
static const struct row single = {{901, 902, 903, 904}};
static const struct big bigs[2] = {{{1000, 1001, 1002}}, {{2000, 2001, 2002, 2003, 2004, 2005, 2006, 2007}}};
static const struct outer outers[2] = {{1, {2, 3, {4, 5, 6}}, 7}, {11, {12, 13, {14, 15, 16}}, 17}};

uint8_t two = 2;
uint8_t one = 1;

struct b7 known7, unknown7;
uint8_t after7 = 0xA7;
struct b8 known8, unknown8;
uint8_t after8 = 0xA8;
struct b9 known9, unknown9;
uint8_t after9 = 0xA9;
struct row known_row, unknown_row, whole, through, either_rom, either_ram;
struct big known_big, unknown_big;
uint16_t after_big = 0xABCD;
struct inner from_outer, from_outer_at;
struct outer into = {91, {92, 93, {94, 95, 96}}, 97};
struct outer into_at[3];

struct b7 ram7;
struct b8 ram8;
struct b9 ram9;
struct row ram_row[3];
struct big ram_big;
struct outer ram_outer;

uint16_t grid_sum, grid_at, bytes_at, row_at, changed_at;

static void set(struct row *to, const struct row *from)
{
    *to = *from;
}

/* a new copy of the initial values every call, though the call before changed them */
static uint16_t automatic(uint8_t i)
{
    uint16_t grid[3][2] = {{1, 2}, {3, 4}, {5}};
    uint8_t bytes[9] = {10, 20, 30, 40, 50, 60, 70, 80, 90};
    struct row r = {{100, 200, 300, 400}};
    uint16_t sum;

    sum = (uint16_t)(grid[i][0] + grid[i][1] + bytes[i + 6] + r.v[i + 1]);
    grid[i][0] = 5000;
    bytes[i + 6] = 250;
    r.v[i + 1] = 6000;
    changed_at = (uint16_t)(changed_at + grid[i][0] + bytes[i + 6] + r.v[i + 1]);
    return sum;
}

void test_main(void)
{
    /* out of ROM, the index known */
    known7 = rom7[1];
    known8 = rom8[1];
    known9 = rom9[1];
    known_row = rows[1];
    known_big = bigs[1];
    whole = single;

    /* and not known */
    unknown7 = rom7[two];
    unknown8 = rom8[two];
    unknown9 = rom9[two];
    unknown_row = rows[one];
    unknown_big = bigs[one];
    set(&through, &rows[one]);

    /* a struct in a struct */
    from_outer = outers[1].in;
    from_outer_at = outers[one].in;
    into.in = outers[0].in;
    into_at[two] = outers[one];
    into_at[one].in = outers[one].in;

    /* automatic objects with initial values */
    {
        uint16_t grid[3][2] = {{1, 2}, {3, 4}, {5}};
        uint8_t i;
        for (i = 0; i < 3; i++) {
            grid_sum = (uint16_t)(grid_sum * 10u + grid[i][0] + grid[i][1]);
        }
        grid_at = grid[two][0];
    }
    bytes_at = automatic(two);
    row_at = automatic(one);

    /* from variable to variable */
    ram7 = unknown7;
    ram8 = unknown8;
    ram9 = unknown9;
    ram_row[0] = known_row;
    ram_row[two] = whole;
    ram_row[one] = ram_row[two];
    ram_big = known_big;
    ram_outer = into;
    ram_outer.in = into_at[two].in;

    /* the source is one or the other, known only when it runs */
    either_rom = *(one ? &rows[0] : &ram_row[0]);
    either_ram = *(one == 2 ? &rows[0] : &ram_row[0]);
}
