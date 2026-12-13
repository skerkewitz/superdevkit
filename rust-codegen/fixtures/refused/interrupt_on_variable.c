/* The attribute belongs to a function: it must not pass to the next one. */
#include <stdint.h>
#include <dampf.h>

DAMPF_INTERRUPT(irq) uint16_t g;

void test_main(void)
{
    g = 1;
}
