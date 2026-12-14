/* An assembly function assumes the main code's frames, so a handler may not reach one, not even
 * through a function that the main code calls as well. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

static uint16_t twice(uint16_t x) DAMPF_ASM("asm/twice.s")
{
    return (uint16_t)(x + x);
}

static uint16_t next(uint16_t x)
{
    return (uint16_t)(twice(x) + 1);
}

DAMPF_INTERRUPT(irq) void on_irq(void)
{
    g = next(g);
}

void test_main(void)
{
    g = next(3);
}
