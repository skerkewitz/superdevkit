/* A handler returns nothing. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

DAMPF_INTERRUPT(irq) uint16_t on_irq(void)
{
    return g;
}

void test_main(void)
{
    g = 1;
}
