/* Only a number is a budget. */
#include <stdint.h>
#include <dampf.h>

uint16_t a[64], n;

DAMPF_BUDGET(2 * 500) void clear(void)
{
    for (uint16_t i = 0; i < 64; i++) {
        a[i] = 0;
    }
}

void test_main(void)
{
    n = 64;
    clear();
}
