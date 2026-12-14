/* C23 [[fallthrough]]: marks an intentional switch fallthrough so the implicit-fallthrough
 * error does not fire. Back-to-back case labels (no body between them) still fall through
 * silently, as C has always done; a case body followed by another case without a terminator
 * is the one shape that needs the marker. */
#include <stdint.h>

/* a counting switch where every case adds to acc; an intentional fallthrough between cases */
static uint16_t cumulative(uint8_t k)
{
    uint16_t acc = 0;
    switch (k) {
    case 1: acc += 1;
        [[fallthrough]];
    case 2: acc += 20;
        [[fallthrough]];
    case 3: acc += 300;
        break;
    case 4:
    case 5: acc += 4000;   /* back-to-back case labels without [[fallthrough]] */
        break;
    case 6:
        acc += 50000u;
        break;
    }
    return acc;
}

uint16_t r_1;
uint16_t r_2;
uint16_t r_3;
uint16_t r_4;
uint16_t r_5;
uint16_t r_6;

void test_main(void)
{
    r_1 = cumulative(1);   /* 1 + 20 + 300 = 321 */
    r_2 = cumulative(2);   /* 20 + 300 = 320 */
    r_3 = cumulative(3);   /* 300 */
    r_4 = cumulative(4);   /* 4000 */
    r_5 = cumulative(5);   /* 4000 */
    r_6 = cumulative(6);   /* 50000 (unsigned, truncated to u16) */
}
