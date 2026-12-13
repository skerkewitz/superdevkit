#include <stdint.h>

/* A struct copy of 8 bytes and more right before byte code: the block move ends with A at $FFFF,
   and the high byte must not reach a 16-bit value made from a byte after it. */

struct s100 { uint8_t v[100]; };

struct s100 g[4] = { { { 197, 21, 156 } }, { { 156, 207, 54 } } };
uint8_t bytes[8] = { 1, 2, 3, 4, 5, 6, 7, 8 };
uint16_t sum, twice;

static uint16_t local_copy(uint8_t i)
{
    uint8_t q = i;
    struct s100 l;

    l = g[3];
    uint16_t acc = (uint16_t)(bytes[4] - 29);
    l.v[4] = (uint8_t)bytes[3];
    return (uint16_t)(acc + q);
}

void test_main(void)
{
    sum = (uint16_t)(sum + local_copy(1));
    twice = (uint16_t)(sum * 2u);
}
