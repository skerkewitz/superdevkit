/* A variable takes no time. */
#include <stdint.h>
#include <dampf.h>

DAMPF_BUDGET(1000) uint16_t x;

void test_main(void)
{
    x = 1;
}
