/* The function has no loop, but calls one without a worst case. Both have a budget. */
#include <stdint.h>
#include <dampf.h>

uint16_t a[64], n;

DAMPF_BUDGET(5000) static void wait(void)
{
    while (n != a[n]) {
        n += a[0];
    }
    a[1] = n * n;
}

DAMPF_BUDGET(9000) void step(void)
{
    wait();
    a[2] = n;
}

void test_main(void)
{
    step();
    wait();
}
