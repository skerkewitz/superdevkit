/* C23 constexpr objects: typed named compile-time constants, usable anywhere an integer
 * constant expression is (array sizes, initializers of static objects, case labels, other
 * constexpr initializers). dampf only has scalar integer constexpr today. */
#include <stdint.h>

/* --- file scope ------------------------------------------------------------------------------ */
constexpr uint8_t MAX_LIVES = 3;
constexpr uint16_t SCREEN_W = 256;
constexpr uint16_t SCREEN_H = (uint16_t)(SCREEN_W - 32);         /* another constexpr in the initializer */
constexpr int16_t  MIN_X = -8;
constexpr uint8_t  GREEN = 5;
constexpr uint16_t RED_IN_15 = (uint16_t)(31 | (0 << 5) | (0 << 10));

/* used as an array size */
constexpr uint8_t N_SLOTS = 4;
static uint8_t slots[N_SLOTS];

/* used as the initializer of a static const table */
static const uint16_t EDGES[2] = { RED_IN_15, (uint16_t)(MIN_X + SCREEN_W) };

/* observable results */
uint8_t  r_lives;
uint16_t r_screen_w;
uint16_t r_screen_h;
int16_t  r_min_x;
uint8_t  r_green;
uint16_t r_red;
uint8_t  r_slots_len;
uint16_t r_edge0;
uint16_t r_edge1;
uint8_t  r_case;
uint16_t r_block_scope;

static uint8_t pick(uint8_t v)
{
    switch (v) {
        case MAX_LIVES: return 11;    /* case label uses a file-scope constexpr */
        case GREEN:     return 22;
        default:        return 99;
    }
}

void test_main(void)
{
    constexpr uint16_t LOCAL_TILE = (uint16_t)(32 * 10 + 3);   /* block scope */
    constexpr uint8_t  LOCAL_MASK = 0x3F;
    uint8_t i;

    r_lives = MAX_LIVES;
    r_screen_w = SCREEN_W;
    r_screen_h = SCREEN_H;
    r_min_x = MIN_X;
    r_green = GREEN;
    r_red = RED_IN_15;

    for (i = 0; i < N_SLOTS; i++) {
        slots[i] = (uint8_t)(i + 1);
    }
    r_slots_len = (uint8_t)(sizeof slots / sizeof slots[0]);
    r_edge0 = EDGES[0];
    r_edge1 = EDGES[1];

    r_case = pick(5);
    /* a block-scope constexpr folded into an expression */
    r_block_scope = (uint16_t)(LOCAL_TILE & LOCAL_MASK);
}
