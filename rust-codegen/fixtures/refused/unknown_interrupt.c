/* Only nmi and irq exist: a handler of anything else must not become an ordinary function. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

DAMPF_INTERRUPT(brk) void on_brk(void)
{
    g++;
}

void test_main(void)
{
    g = 1;
}
