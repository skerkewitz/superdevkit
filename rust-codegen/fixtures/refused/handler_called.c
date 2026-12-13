/* Only the hardware calls a handler. */
#include <stdint.h>
#include <dampf.h>

uint16_t g;

DAMPF_INTERRUPT(irq) void on_irq(void)
{
    g++;
}

static uint16_t twice(uint16_t v)
{
    on_irq();
    return (uint16_t)(v * 2u);
}

void test_main(void)
{
    g = twice(g);
}
