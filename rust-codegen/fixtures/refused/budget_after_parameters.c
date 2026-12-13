/* The budget stands in front of the function. */
#include <stdint.h>
#include <dampf.h>

uint16_t a[64], n;

void clear(void) [[dampf::budget(1000)]]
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
