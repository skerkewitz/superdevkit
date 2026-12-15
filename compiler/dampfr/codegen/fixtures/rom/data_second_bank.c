/* More variables than bank $7E holds, for dampfrRomDiff: the largest, which has initial contents, goes
 * to bank $7F (DATA7F), the next one is zero and goes there too (BSS7F), and variables and constant
 * data hold addresses of both. The code is small on purpose: what is compared is the data. */
#include <stdint.h>

uint8_t small = 1;
uint8_t filled[20000] = {1, 2, 3};
uint8_t second[19000];
uint8_t stays[18500];
uint8_t stays_too[18400];
uint8_t stays_three[18300];

uint8_t *into_filled = &filled[19999];
uint8_t *const rom_into_second = &second[256];
uint8_t *into_stays = &stays[1];

void test_main(void)
{
    small = 2;
}
