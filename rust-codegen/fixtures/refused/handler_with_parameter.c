/* A handler has no parameters. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

DAMPF_INTERRUPT(nmi) void on_nmi(uint16_t v)
{
    g = v;
}

void test_main(void)
{
    g = 1;
}
