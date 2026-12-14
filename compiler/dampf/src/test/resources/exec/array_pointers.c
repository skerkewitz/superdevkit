/*
 * Pointers to arrays where pointer_to_array.c has none: at file scope with an initialiser, as the
 * elements of an array, with two dimensions and a size that is an expression, in a struct, static
 * in a function; arrays of pointers beside them; and the addresses of elements and fields in
 * initialisers.
 */
#include <stdint.h>

#define COLS 3

struct sprite { uint8_t kind; uint16_t tiles[4]; uint8_t flags; };
struct stage { uint8_t no; const uint8_t (*rows)[COLS + 1]; const uint8_t *first; };

static const uint8_t stage_a[2][COLS + 1] = { { 1, 2, 3, 4 }, { 5, 6, 7, 8 } };
static const uint8_t stage_b[3][COLS + 1] = { { 11, 12, 13, 14 }, { 15, 16, 17, 18 }, { 19, 20, 21, 22 } };
static const uint8_t maps[2][2][3] = { { { 1, 2, 3 }, { 4, 5, 6 } }, { { 7, 8, 9 }, { 10, 11, 12 } } };
static struct sprite sprites[2] = { { 1, { 10, 20, 30, 40 }, 2 }, { 3, { 50, 60, 70, 80 }, 4 } };

static const uint8_t (*map)[2][3] = maps;
static const uint8_t (*const second)[3] = maps[1];
const uint8_t (*stage)[COLS + 1];
static const uint8_t (*const stages[])[COLS + 1] = { stage_a, stage_b, &stage_b[1] };
static const struct stage all[2] = { { 1, stage_a, stage_a[1] }, { 2, stage_b, &stage_b[2][3] } };
static uint16_t *const tile = &sprites[1].tiles[2];
static uint8_t *const flag = &sprites[1].flags;
static const uint8_t *inside = maps[1][0] + 2;
static const uint8_t *back = &maps[1][1][2] - 4;
static const char *tail = "pointer" + 4;

uint16_t results[20];

static uint8_t corner(const uint8_t (*rows)[COLS + 1], uint8_t n)
{
    return rows[n - 1][COLS];
}

void test_main(void)
{
    static const uint8_t (*local)[COLS + 1] = stage_b;
    uint8_t i;

    results[0] = map[1][1][2];
    map++;
    results[1] = (*map)[0][1];
    results[2] = second[1][0];
    results[3] = sizeof *map;
    results[4] = sizeof *stage;
    stage = stage_a;
    results[5] = stage[1][COLS];
    stage = &stage_b[1];
    results[6] = (*stage)[2];
    for (i = 0; i < 3; i++) {
        results[7] = (uint16_t)(results[7] * 10 + stages[i][1][i]);
    }
    results[8] = corner(stages[1], 3);
    results[9] = (uint16_t)(all[0].rows[1][2] * 100 + *all[0].first);
    results[10] = (uint16_t)(all[1].rows[2][0] * 100 + *all[1].first);
    *tile = 7000;
    *flag = 99;
    results[11] = sprites[1].tiles[2];
    results[12] = sprites[1].flags;
    results[13] = sprites[1].tiles[3];
    results[14] = *inside;
    results[15] = *back;
    results[16] = tail[0] == 't' && tail[2] == 'r';
    local++;
    results[17] = local[0][0];
    results[18] = (uint16_t)(sizeof stages / sizeof stages[0]);
}
