/* Over its budget, but by so little that the budget may be one in CPU cycles. */
#include <stdint.h>
#include <dampf.h>

uint16_t a[64], n;

DAMPF_BUDGET(1000) void clear(void)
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
