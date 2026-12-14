/* The entry function is no handler. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

DAMPF_INTERRUPT(irq) void test_main(void)
{
    g = 1;
}
