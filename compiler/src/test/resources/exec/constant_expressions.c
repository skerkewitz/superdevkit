/*
 * Constant expressions wherever C needs one: array sizes, initialisers, enumerators, case labels
 * and static_assert. All operators, in the types of C: an unsigned constant shifts in zeros, a
 * comparison converts both sides first, and what && || and ?: do not take is not computed.
 */
#include <stdint.h>

#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define SPRITE(x, flip) ((uint16_t)((x) | ((flip) ? 0x4000 : 0) | 0x2000))

enum { WIDTH = 5, HEIGHT = WIDTH > 4 ? 3 : 9, AREA = WIDTH * HEIGHT, LAST = (1 << 4) - 1, MINUS = -WIDTH / 2 };
constexpr uint8_t LIMIT = 200;
constexpr int16_t NARROW = -3;

uint8_t by_choice[HEIGHT == 3 ? 4 : 1];
uint8_t by_max[MAX(WIDTH, HEIGHT) + (WIDTH && HEIGHT) + !WIDTH];
uint8_t by_size[sizeof(uint32_t) * 2 - sizeof by_choice];
uint8_t by_constexpr[LIMIT / 50];

static const uint16_t sprites[] = { SPRITE(7, 0), SPRITE(8, 1), WIDTH < HEIGHT ? 1 : 2 };
static const uint32_t bits[] = {
    ~0u >> 4, 0x80000000 >> 28, (uint32_t)-1 >> 31, 0xFFFFFFFFu / 2, ~0u % 10, 1u << 31, 0xF0000000 | 1,
    3000000000u + 2000000000u, 70000 * 60000u
};
static const int32_t numbers[] = {
    -7 / 2, -7 % 2, -8 >> 1, -1 < 1u, -1 < 1, (uint8_t)300, (int8_t)200, (uint16_t)-1, !5, !0, 5 || 1 / 1,
    0 && 1 / 1, 2 > 1 == 1, 6 & 3 | 8 ^ 1, (int8_t)LIMIT, (uint8_t)NARROW, NARROW * 2, +5, - -5, ~5, 'A' + 1,
    '\n', LAST, AREA, MINUS
};
int16_t negative = NARROW < 0 ? -NARROW : NARROW;
uint8_t cut = (uint8_t)(LIMIT * 2);
uint16_t *nowhere = 0 ? (uint16_t *)1 : 0;

static_assert(WIDTH == 5 && HEIGHT == 3, "the enumerators");
static_assert(~0u >> 31 == 1 && -1 > 0u);

uint16_t sizes[4];
uint16_t words[3];
uint32_t longs[9];
int32_t ints[25];
uint8_t picked[6];

static uint8_t pick(uint8_t v)
{
    switch (v) {
        case WIDTH > 4 ? 1 : 2: return 10;
        case (LIMIT & 0x0F) - 4: return 20;
        case AREA: return 30;
        case 'a' - 'A': return 40;
        default: return 50;
    }
}

void test_main(void)
{
    uint8_t i;
    static const uint8_t local[WIDTH ? 2 : 1] = { LIMIT > 100 ? 3 : 4, !WIDTH };

    sizes[0] = sizeof by_choice;
    sizes[1] = sizeof by_max;
    sizes[2] = sizeof by_size;
    sizes[3] = (uint16_t)(sizeof by_constexpr + sizeof local);
    for (i = 0; i < 3; i++) {
        words[i] = sprites[i];
    }
    for (i = 0; i < 9; i++) {
        longs[i] = bits[i];
    }
    for (i = 0; i < 25; i++) {
        ints[i] = numbers[i];
    }
    picked[0] = pick(1);
    picked[1] = pick(4);
    picked[2] = pick(15);
    picked[3] = pick(32);
    picked[4] = pick(2);
    picked[5] = (uint8_t)(local[0] + local[1] + (nowhere == 0));
}
