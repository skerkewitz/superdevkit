/* A loop without a bound has no worst case, which a budget needs. */
#include <stdint.h>
#include <dampf.h>

uint16_t a[64], n;

DAMPF_BUDGET(1000000) void clear(void)
{
    while (n != a[n]) {
        n += a[0];
    }
}

void test_main(void)
{
    n = 64;
    clear();
}
